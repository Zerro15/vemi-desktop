//! Read-only diagnostics. Never opens Vault or runs migrations/automatic repair.
use crate::{
    recovery::hash_file,
    vault::{managed, normalize_search_text, parse_document, reject_link},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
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
    pub(crate) fn backupable(&self) -> bool {
        self.findings.iter().all(|f| {
            f.level != "ERROR"
                || matches!(
                    f.code,
                    "index_corrupt"
                        | "index_missing"
                        | "index_mismatch"
                        | "fts_mismatch"
                        | "task_format_mismatch"
                )
        })
    }
}

enum SourceFailure {
    Missing,
    Inaccessible,
    Corrupt,
}
fn read_source(root: &Path, id: Id) -> std::result::Result<Material, SourceFailure> {
    use std::io::Read;
    let p =
        managed(root, &format!("materials/{id}/source.md")).map_err(|_| SourceFailure::Corrupt)?;
    let f = fs::File::open(p).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => SourceFailure::Missing,
        _ => SourceFailure::Inaccessible,
    })?;
    if !f
        .metadata()
        .map_err(|_| SourceFailure::Inaccessible)?
        .is_file()
    {
        return Err(SourceFailure::Corrupt);
    }
    let mut text = String::new();
    f.take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidData {
                SourceFailure::Corrupt
            } else {
                SourceFailure::Inaccessible
            }
        })?;
    if text.len() > 4 * 1024 * 1024 {
        return Err(SourceFailure::Corrupt);
    }
    let m = parse_document(&text).map_err(|_| SourceFailure::Corrupt)?;
    if m.id != id {
        return Err(SourceFailure::Corrupt);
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
    doctor_using(root, None)
}

/// Verify a live Vault using its already-open SQLite handle. No migration,
/// checkpoint, repair, new connection, or metadata write is performed.
pub(crate) fn doctor_live(root: &Path, connection: &Connection) -> Report {
    doctor_using(root, Some(connection))
}

fn doctor_using(root: &Path, live: Option<&Connection>) -> Report {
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
    let vault_format = match crate::format::check(&root) {
        Ok(version) => version,
        Err(_) => {
            report.add(
                "ERROR",
                "vault_format",
                None,
                "Vault format повреждён/не поддерживается; repair запрещён.",
            );
            return report;
        }
    };
    if root.join(".restore-incomplete").exists() {
        report.add(
            "ERROR",
            "restore_incomplete",
            None,
            "Restore не завершён; не открывать как обычный Vault.",
        );
    }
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
    let known_ids: HashSet<String> = if let Some(conn) = live {
        conn.prepare("SELECT id FROM materials")
            .ok()
            .and_then(|mut q| {
                q.query_map([], |r| r.get::<_, String>(0))
                    .ok()
                    .and_then(|rows| rows.collect::<rusqlite::Result<HashSet<_>>>().ok())
            })
            .unwrap_or_default()
    } else {
        managed(&root, "index.sqlite3")
            .ok()
            .and_then(|path| read_index(&path).ok())
            .and_then(|conn| {
                conn.prepare("SELECT id FROM materials")
                    .ok()
                    .and_then(|mut q| {
                        q.query_map([], |r| r.get::<_, String>(0))
                            .ok()
                            .and_then(|rows| rows.collect::<rusqlite::Result<HashSet<_>>>().ok())
                    })
            })
            .unwrap_or_default()
    };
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
        let is_directory = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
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
                if is_directory {
                    report.add(
                        "ERROR",
                        "unknown_material_directory",
                        None,
                        "Неизвестный каталог в materials сохранён; repair/backup приостановлены.",
                    );
                    continue;
                }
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
            Err(problem) => {
                if matches!(problem, SourceFailure::Missing) && !known_ids.contains(&id.to_string())
                {
                    report.states.push((name.clone(), "Quarantined"));
                    report.add("WARNING","incomplete_capture",Some(name),"Незавершённая запись без source сохранена. Восстановление/удаление не выполняется.");
                    continue;
                }
                let state = match problem {
                    SourceFailure::Missing => "Missing",
                    SourceFailure::Inaccessible => "Inaccessible",
                    SourceFailure::Corrupt => "Corrupt",
                };
                report.states.push((name.clone(), state));
                report.add(
                    "ERROR",
                    match problem {
                        SourceFailure::Missing => "source_missing",
                        SourceFailure::Inaccessible => "source_inaccessible",
                        SourceFailure::Corrupt => "source_corrupt",
                    },
                    Some(name),
                    match problem {
                        SourceFailure::Missing => {
                            "Source отсутствует. Last-known snapshot сохранён."
                        }
                        SourceFailure::Inaccessible => {
                            "Нет доступа к source или ошибка файловой системы. Scan остановлен."
                        }
                        SourceFailure::Corrupt => {
                            "Markdown/UUID source повреждён. Файл сохранён на месте."
                        }
                    },
                );
                continue;
            }
        };
        if crate::format::needs_task_state_v2(&m)
            && vault_format
                .as_ref()
                .is_none_or(|version| version.material_format_version < 2)
        {
            report.add(
                "ERROR",
                "task_format_mismatch",
                Some(id.to_string()),
                "Task status требует формат v2. Создайте backup и выполните migrate-format.",
            );
        }
        if !entry.file_type().map_err(|_| ()).is_ok_and(|t| t.is_dir()) {
            report.add(
                "ERROR",
                "invalid_material_entry",
                Some(id.to_string()),
                "Путь Material должен быть каталогом; файл сохранён.",
            );
            continue;
        }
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
                Ok(p)
                    if p.metadata()
                        .is_ok_and(|m| m.is_file() && m.len() <= vemi_core::model::MAX_FILE) =>
                {
                    let digest = managed(&root, &format!("originals/{id}/original.sha256"));
                    match digest.and_then(|p| {
                        let f=fs::File::open(p).map_err(|_|vemi_core::error::DomainError::Storage)?;
                        let mut expected=String::new();
                        f.take(65).read_to_string(&mut expected).map_err(|_|vemi_core::error::DomainError::Storage)?;
                        if expected.len()!=64 { return Err(vemi_core::error::DomainError::Corrupt); }
                        Ok(expected)
                    }) {
                        Ok(expected) if hash_file(&p).is_ok_and(|actual| actual == expected) => {},
                        Ok(_) => report.add("ERROR", "original_changed", Some(id.to_string()), "Checksum оригинала не совпадает или файл недоступен. Ничего не удалено."),
                        Err(_) => report.add("WARNING", "original_unverified", Some(id.to_string()), "Оригинал не имеет доступного checksum; legacy import не проверен по hash."),
                    }
                }
                Ok(p) if p.is_file() => report.add(
                    "ERROR",
                    "original_oversized",
                    Some(id.to_string()),
                    "Оригинал превышает лимит; данные оставлены без изменений.",
                ),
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
    if live.is_none()
        && root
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
        let owned;
        let conn = if let Some(connection) = live {
            connection
        } else {
            owned = read_index(&index)?;
            &owned
        };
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
        let fts_version: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key='fts_content_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if fts_version.as_deref().is_some_and(|v| v != "1") {
            report.add(
                "ERROR",
                "index_future_version",
                None,
                "Будущая версия FTS индекса; этой программой repair запрещён.",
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
        let fts_rows: Vec<(String, String, String, String)> = conn
            .prepare("SELECT material_id,title,body,metadata FROM material_fts")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let fts: HashSet<String> = fts_rows.iter().map(|r| r.0.clone()).collect();
        let expected: HashSet<String> = canonical
            .iter()
            .filter(|(_, m)| m.deleted_at.is_none())
            .map(|(id, _)| id.clone())
            .collect();
        if fts != expected || fts.len() != fts_rows.len() {
            report.add(
                "ERROR",
                "fts_mismatch",
                None,
                "FTS membership отличается от sources; нужен rebuild.",
            );
        } else {
            for (id, title, body, metadata) in fts_rows {
                if let Some(m) = canonical.get(&id) {
                    let expected_body = format!(
                        "{}\n{}\n{}",
                        m.body,
                        m.confirmed.as_ref().map(|v| v.text.as_str()).unwrap_or(""),
                        m.extracted_text
                    );
                    let expected_metadata = format!(
                        "{} {} {}",
                        m.metadata.category,
                        m.metadata.project,
                        m.metadata.tags.join(" ")
                    );
                    let (expected_title, expected_body, expected_metadata) =
                        if fts_version.is_some() {
                            (
                                normalize_search_text(&m.metadata.title),
                                normalize_search_text(&expected_body),
                                normalize_search_text(&expected_metadata),
                            )
                        } else {
                            (m.metadata.title.clone(), expected_body, expected_metadata)
                        };
                    if title != expected_title
                        || body != expected_body
                        || metadata != expected_metadata
                    {
                        report.add(
                            "ERROR",
                            "fts_mismatch",
                            Some(id),
                            "FTS содержимое отличается от canonical source.",
                        );
                    }
                }
            }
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
