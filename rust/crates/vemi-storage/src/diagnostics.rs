//! Read-only diagnostics. Never opens Vault or runs migrations/automatic repair.
use crate::{
    recovery::hash_file,
    vault::{managed, parse_document, reject_link},
};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};
use vemi_core::{id::Id, model::Material};

#[derive(Debug, Serialize)]
pub struct Finding {
    pub level: &'static str,
    pub code: &'static str,
    pub material_id: Option<String>,
    pub message: &'static str,
}
#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub materials: usize,
    pub states: Vec<(String, &'static str)>,
}
impl Report {
    fn add(
        &mut self,
        level: &'static str,
        code: &'static str,
        id: Option<String>,
        message: &'static str,
    ) {
        self.findings.push(Finding {
            level,
            code,
            material_id: id,
            message,
        });
    }
    pub fn healthy(&self) -> bool {
        !self.findings.iter().any(|f| f.level == "ERROR")
    }
    pub fn repairable(&self) -> bool {
        self.findings.iter().all(|f| {
            f.level != "ERROR"
                || matches!(
                    f.code,
                    "index_corrupt" | "index_missing" | "index_mismatch" | "fts_mismatch"
                )
        })
    }
}

pub(crate) fn read_source(root: &Path, id: Id) -> std::result::Result<Material, ()> {
    use std::io::Read;
    let p = managed(root, &format!("materials/{id}/source.md")).map_err(|_| ())?;
    let f = fs::File::open(p).map_err(|_| ())?;
    if !f.metadata().map_err(|_| ())?.is_file() {
        return Err(());
    }
    let mut text = String::new();
    f.take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| ())?;
    if text.len() > 4 * 1024 * 1024 {
        return Err(());
    }
    let m = parse_document(&text).map_err(|_| ())?;
    if m.id != id {
        return Err(());
    }
    Ok(m)
}

// immutable URI prevents SQLite creating WAL/SHM or changing recovery state.
fn read_index(path: &Path) -> rusqlite::Result<Connection> {
    let raw = path.to_string_lossy();
    let raw = raw.strip_prefix("\\\\?\\").unwrap_or(&raw);
    let text = raw.replace('\\', "/");
    let text = if text.as_bytes().get(1) == Some(&b':') {
        format!("/{text}")
    } else {
        text
    };
    let encoded: String = text
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/:_- .".contains(&b) && b != b' ' {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    Connection::open_with_flags(
        format!("file:{encoded}?immutable=1"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
}

pub fn doctor(root: &Path) -> Report {
    let mut report = Report::default();
    if reject_link(root).is_err() || !root.is_dir() {
        report.add(
            "ERROR",
            "vault_unavailable",
            None,
            "Vault недоступен или является ссылкой. Ничего не изменено.",
        );
        return report;
    }
    let root = match root.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            report.add(
                "ERROR",
                "vault_unavailable",
                None,
                "Не удалось открыть Vault.",
            );
            return report;
        }
    };
    if !root.join("vault.json").exists() {
        report.add(
            "WARNING",
            "legacy_format",
            None,
            "Legacy Vault: явная версия ещё не записана.",
        );
    }
    let mut canonical = HashMap::new();
    let mut refs = HashSet::new();
    let base = match managed(&root, "materials")
        .and_then(|p| fs::read_dir(p).map_err(|_| vemi_core::error::DomainError::Storage))
    {
        Ok(entries) => entries,
        Err(_) => {
            report.add(
                "ERROR",
                "materials_unavailable",
                None,
                "Каталог материалов недоступен; это не удаление.",
            );
            return report;
        }
    };
    for entry in base {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => {
                report.add(
                    "ERROR",
                    "partial_scan",
                    None,
                    "Неполный scan: ошибка файловой системы.",
                );
                continue;
            }
        };
        if reject_link(&entry.path()).is_err() {
            report.add(
                "ERROR",
                "unsafe_path",
                None,
                "Ссылка/reparse point в materials запрещены.",
            );
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let id = match name.parse::<Id>() {
            Ok(id) if id.to_string() == name => id,
            Ok(_) => {
                report.add(
                    "ERROR",
                    "uuid_alias",
                    None,
                    "Неоднозначное написание UUID; автоматический выбор запрещён.",
                );
                continue;
            }
            Err(_) => {
                report.add(
                    "WARNING",
                    "unknown_file",
                    None,
                    "Неизвестный файл/каталог сохранён; автоматически не удаляется.",
                );
                continue;
            }
        };
        let m = match read_source(&root, id) {
            Ok(m) => m,
            Err(_) => {
                let missing = managed(&root, &format!("materials/{id}/source.md"))
                    .is_ok_and(|p| matches!(p.try_exists(), Ok(false)));
                report
                    .states
                    .push((name.clone(), if missing { "Missing" } else { "Corrupt" }));
                report.add(
                    "ERROR",
                    "source_missing_or_corrupt",
                    Some(name),
                    "Source отсутствует, недоступен или повреждён. Сохранён на месте.",
                );
                continue;
            }
        };
        report.states.push((
            id.to_string(),
            if m.deleted_at.is_some() {
                "Deleted"
            } else {
                "Healthy"
            },
        ));
        if canonical.insert(id.to_string(), m.clone()).is_some() {
            report.add(
                "ERROR",
                "duplicate_uuid",
                Some(id.to_string()),
                "Повторяющийся UUID; автоматический выбор запрещён.",
            );
        }
        if let Some(reference) = &m.original_ref {
            refs.insert(reference.clone());
            match managed(&root, reference) {
                Ok(p) if p.is_file() => {
                    let digest = managed(&root, &format!("originals/{id}/original.sha256"));
                    match digest.and_then(|p| fs::read_to_string(p).map_err(|_| vemi_core::error::DomainError::Storage)) {
                        Ok(expected) if hash_file(&p).is_ok_and(|actual| actual == expected) => {},
                        Ok(_) => report.add("ERROR", "original_changed", Some(id.to_string()), "Checksum оригинала не совпадает или файл недоступен. Ничего не удалено."),
                        Err(_) => report.add("WARNING", "original_unverified", Some(id.to_string()), "Оригинал не имеет доступного checksum; legacy import не проверен по hash."),
                    }
                }
                _ => report.add(
                    "ERROR",
                    "original_missing",
                    Some(id.to_string()),
                    "Оригинальный файл не найден/небезопасен. Запись сохранена.",
                ),
            }
        }
        if let Ok(entries) = fs::read_dir(entry.path()) {
            for extra in entries.flatten() {
                if extra.file_name() != "source.md" {
                    report.add(
                        "WARNING",
                        "extra_source_file",
                        Some(id.to_string()),
                        "Дополнительный/временный файл сохранён; doctor его не удаляет.",
                    );
                }
            }
        } else {
            report.add(
                "ERROR",
                "partial_scan",
                Some(id.to_string()),
                "Невозможно проверить дополнительные файлы.",
            );
        }
    }
    report.materials = canonical.len();
    match managed(&root, "originals")
        .and_then(|p| fs::read_dir(p).map_err(|_| vemi_core::error::DomainError::Storage))
    {
        Ok(entries) => {
            for e in entries {
                let e = match e {
                    Ok(e) => e,
                    Err(_) => {
                        report.add(
                            "ERROR",
                            "partial_original_scan",
                            None,
                            "Неполный scan originals.",
                        );
                        continue;
                    }
                };
                if reject_link(&e.path()).is_err() {
                    report.add(
                        "ERROR",
                        "unsafe_original",
                        None,
                        "Ссылка/reparse point в originals.",
                    );
                    continue;
                }
                if let Ok(files) = fs::read_dir(e.path()) {
                    for f in files {
                        let f = match f {
                            Ok(f) => f,
                            Err(_) => {
                                report.add(
                                    "ERROR",
                                    "partial_original_scan",
                                    None,
                                    "Неполный scan original directory.",
                                );
                                continue;
                            }
                        };
                        let relative = format!(
                            "originals/{}/{}",
                            e.file_name().to_string_lossy(),
                            f.file_name().to_string_lossy()
                        );
                        if managed(&root, &relative).is_err() {
                            report.add(
                                "ERROR",
                                "unsafe_original",
                                None,
                                "Небезопасный original path.",
                            );
                        } else if f.file_name() != "original.sha256" && !refs.contains(&relative) {
                            report.add("WARNING", "orphan_original", None, "Orphan/неизвестный оригинал сохранён; удаление требует отдельного решения.");
                        }
                    }
                } else {
                    report.add(
                        "WARNING",
                        "unknown_original",
                        None,
                        "Неизвестный файл originals сохранён.",
                    );
                }
            }
        }
        Err(_) => report.add(
            "ERROR",
            "originals_unavailable",
            None,
            "Каталог originals недоступен.",
        ),
    }
    for sidecar in ["index.sqlite3-wal", "index.sqlite3-shm"] {
        if managed(&root, sidecar).is_err() {
            report.add(
                "ERROR",
                "unsafe_index",
                None,
                "Небезопасный SQLite sidecar.",
            );
            return report;
        }
    }
    if root
        .join("index.sqlite3-wal")
        .metadata()
        .is_ok_and(|m| m.len() > 0)
    {
        report.add("WARNING", "index_busy", None, "WAL содержит изменения: readonly doctor не выполняет checkpoint. Повторите после закрытия writer.");
        return report;
    }
    let index = match managed(&root, "index.sqlite3") {
        Ok(p) => p,
        Err(_) => {
            report.add("ERROR", "unsafe_index", None, "Небезопасный index path.");
            return report;
        }
    };
    if !index.exists() {
        report.add(
            "ERROR",
            "index_missing",
            None,
            "Индекс отсутствует. Canonical sources не удалены; можно rebuild.",
        );
        return report;
    }
    let checked = (|| -> rusqlite::Result<()> {
        let conn = read_index(&index)?;
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > 1 {
            report.add(
                "ERROR",
                "index_future_version",
                None,
                "Будущая версия индекса; этой программой repair запрещён.",
            );
            return Ok(());
        }
        if version != 1 {
            report.add(
                "ERROR",
                "index_corrupt",
                None,
                "Schema/migration state индекса не соответствует V1.",
            );
            return Ok(());
        }
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            report.add(
                "ERROR",
                "index_corrupt",
                None,
                "Integrity check не пройден; исходники сохранены.",
            );
            return Ok(());
        }
        let mut rows = conn.prepare("SELECT id,snapshot FROM materials")?;
        let mut found = HashSet::new();
        for row in rows.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (id, snapshot) = row?;
            found.insert(id.clone());
            if !canonical.contains_key(&id) {
                report.add("ERROR", "missing_known_source", Some(id), "Source ранее известного Material пропал. Last-known snapshot сохранён; repair запрещён.");
            } else if serde_json::from_str::<Material>(&snapshot).ok().as_ref()
                != canonical.get(&id)
            {
                report.add(
                    "ERROR",
                    "index_mismatch",
                    Some(id),
                    "Cache отличается от canonical source; нужен reconcile.",
                );
            }
        }
        if canonical.keys().any(|id| !found.contains(id)) {
            report.add(
                "ERROR",
                "index_mismatch",
                None,
                "Не все canonical Materials присутствуют в индексе.",
            );
        }
        let fts: HashSet<String> = conn
            .prepare("SELECT material_id FROM material_fts")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let expected: HashSet<String> = canonical
            .iter()
            .filter(|(_, m)| m.deleted_at.is_none())
            .map(|(id, _)| id.clone())
            .collect();
        if fts != expected {
            report.add(
                "ERROR",
                "fts_mismatch",
                None,
                "FTS membership отличается от sources; нужен rebuild.",
            );
        }
        // Read-only query forces the FTS index to be read too.
        conn.query_row(
            "SELECT count(*) FROM material_fts WHERE material_fts MATCH 'vemi'",
            [],
            |r| r.get::<_, i64>(0),
        )?;
        Ok(())
    })();
    if checked.is_err() {
        report.add(
            "ERROR",
            "index_corrupt",
            None,
            "Не удалось прочитать локальный индекс. Исходные материалы не удалены.",
        );
    }
    if report.findings.is_empty() {
        report.add("OK", "healthy", None, "Vault и индекс согласованы.");
    }
    report
}
