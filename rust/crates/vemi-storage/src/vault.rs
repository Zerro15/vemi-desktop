use crate::db::Db;
use chrono::Utc;
use parking_lot::Mutex;
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;
use unicode_normalization::UnicodeNormalization;
use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};
use vemi_core::{
    error::{DomainError, Result},
    id::Id,
    model::{
        ActionKind, DerivedAction, MAX_FILE, Material, MaterialKind, Memory, Metadata,
        TaskMaterialSummary, TaskStatus,
    },
    ports::{AuditEntry, AuditLog},
};

const DOCUMENT_LIMIT: u64 = 4 * 1024 * 1024;
const FTS_CONTENT_VERSION: &str = "1";

pub(crate) fn normalize_search_text(text: &str) -> String {
    text.nfc()
        .map(|ch| match ch {
            'ё' => 'е',
            'Ё' => 'Е',
            _ => ch,
        })
        .collect()
}

fn prefix_query(query: &str) -> Option<String> {
    let normalized = normalize_search_text(query);
    // unicode61 uses L*/N*/Co plus these diacritics inside a token. The latter
    // fold away, so they must not count toward the minimum prefix length.
    let mut last_token_len = 0;
    for ch in normalized.chars().rev() {
        if matches!(
            ch.general_category_group(),
            GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
        ) || ch.general_category() == GeneralCategory::PrivateUse
        {
            last_token_len += 1;
        } else if unicode61_diacritic(ch) {
            continue;
        } else if last_token_len > 0 {
            break;
        }
    }
    if last_token_len == 0 {
        return None;
    }
    let literal = format!("\"{}\"", normalized.replace('"', "\"\""));
    // Short terms keep exact-token search; broad one/two-character prefixes are expensive.
    Some(if last_token_len >= 3 {
        format!("{literal}*")
    } else {
        literal
    })
}

// The unicode61 diacritic bitset in SQLite's bundled FTS5 tokenizer.
fn unicode61_diacritic(ch: char) -> bool {
    match ch as u32 {
        768..=799 => 0x0802_9FDFu32 & (1 << (ch as u32 - 768)) != 0,
        800..=817 => 0x0003_61F8u32 & (1 << (ch as u32 - 800)) != 0,
        _ => false,
    }
}
pub struct Vault {
    inner: Mutex<Inner>,
}
struct Inner {
    root: PathBuf,
    db: Db,
    _lock: File,
}

fn io_error(_: std::io::Error) -> DomainError {
    DomainError::Storage
}
fn sql_error(_: rusqlite::Error) -> DomainError {
    DomainError::Storage
}
pub(crate) fn forbidden(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
pub(crate) fn reject_link(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if forbidden(&m) => Err(DomainError::Invalid(
            "Ссылки/reparse points в vault запрещены".into(),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_error(e)),
    }
}
pub(crate) fn managed(root: &Path, relative: &str) -> Result<PathBuf> {
    if relative.contains(['\\', ':']) || Path::new(relative).is_absolute() {
        return Err(DomainError::Invalid("Небезопасный local reference".into()));
    }
    let mut result = root.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(name) => result.push(name),
            _ => return Err(DomainError::Invalid("Небезопасный local reference".into())),
        }
        reject_link(&result)?;
    }
    if !result.starts_with(root) {
        return Err(DomainError::Invalid("Reference вне vault".into()));
    }
    Ok(result)
}
fn directory(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = managed(root, relative)?;
    fs::create_dir_all(&path).map_err(io_error)?;
    reject_link(&path)?;
    Ok(path)
}
pub(crate) fn writer_lock(root: &Path) -> Result<File> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(managed(root, ".vemi.lock")?)
        .map_err(io_error)?;
    fs2::FileExt::try_lock_exclusive(&lock)
        .map_err(|_| DomainError::Invalid("Vault уже открыт другим процессом".into()))?;
    Ok(lock)
}
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    reject_link(path)?;
    let parent = path.parent().ok_or(DomainError::Storage)?;
    let mut file = NamedTempFile::new_in(parent).map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    fault("write_temp")?;
    file.persist(path).map_err(|_| DomainError::Storage)?;
    fault("write_rename")?;
    #[cfg(unix)]
    File::open(parent)
        .and_then(|d| d.sync_all())
        .map_err(io_error)?;
    Ok(())
}
pub(crate) fn document(material: &Material) -> Result<String> {
    material.validate()?;
    let mut header = serde_json::to_value(material).map_err(|_| DomainError::Corrupt)?;
    header
        .as_object_mut()
        .ok_or(DomainError::Corrupt)?
        .remove("body");
    Ok(format!(
        "---vemi-json\n{}\n---\n{}",
        serde_json::to_string_pretty(&header).map_err(|_| DomainError::Corrupt)?,
        material.body
    ))
}
pub(crate) fn parse_document(text: &str) -> Result<Material> {
    let text = text
        .strip_prefix("---vemi-json\n")
        .ok_or(DomainError::Corrupt)?;
    let (header, body) = text.split_once("\n---\n").ok_or(DomainError::Corrupt)?;
    let mut material: Material = serde_json::from_str(header).map_err(|_| DomainError::Corrupt)?;
    if material.kind == MaterialKind::Pdf
        && material.pdf_text_status == vemi_core::model::PdfTextStatus::NotApplicable
    {
        material.pdf_text_status = vemi_core::model::PdfTextStatus::Pending;
    }
    material.body = body.into();
    material.validate().map_err(|_| DomainError::Corrupt)?;
    Ok(material)
}
impl Inner {
    fn source(&self, id: Id) -> Result<PathBuf> {
        managed(&self.root, &format!("materials/{id}/source.md"))
    }
    fn read(&self, id: Id) -> Result<Material> {
        self.read_document(id, false).map(|(material, _)| material)
    }
    fn read_with_hash(&self, id: Id) -> Result<(Material, [u8; 32])> {
        self.read_document(id, true)
            .and_then(|(material, hash)| Ok((material, hash.ok_or(DomainError::Corrupt)?)))
    }
    fn read_document(&self, id: Id, calculate_hash: bool) -> Result<(Material, Option<[u8; 32]>)> {
        let path = self.source(id)?;
        let file = File::open(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                DomainError::NotFound
            } else {
                io_error(e)
            }
        })?;
        if !file.metadata().map_err(io_error)?.is_file() {
            return Err(DomainError::Corrupt);
        }
        let mut text = String::new();
        file.take(DOCUMENT_LIMIT + 1)
            .read_to_string(&mut text)
            .map_err(|_| DomainError::Corrupt)?;
        if text.len() as u64 > DOCUMENT_LIMIT {
            return Err(DomainError::Corrupt);
        }
        let hash = calculate_hash.then(|| Sha256::digest(text.as_bytes()).into());
        let material = parse_document(&text)?;
        if material.id != id {
            return Err(DomainError::Corrupt);
        }
        if let Some(reference) = &material.original_ref {
            let original = managed(&self.root, reference)?;
            match fs::metadata(original) {
                Ok(m) if m.is_file() && m.len() <= MAX_FILE => {}
                _ => return Err(DomainError::MissingOriginal),
            }
        }
        Ok((material, hash))
    }
    fn write(&self, m: &Material) -> Result<()> {
        self.write_with_hash(m).map(|_| ())
    }
    fn write_with_hash(&self, m: &Material) -> Result<[u8; 32]> {
        directory(&self.root, &format!("materials/{}", m.id))?;
        let doc = document(m)?;
        if doc.len() as u64 > DOCUMENT_LIMIT {
            return Err(DomainError::Invalid("Документ слишком велик".into()));
        }
        let hash = Sha256::digest(doc.as_bytes()).into();
        atomic_write(&self.source(m.id)?, doc.as_bytes())?;
        Ok(hash)
    }
    fn index(&self, m: &Material) -> Result<()> {
        let conn = self.db.lock();
        Self::index_many(&conn, std::iter::once(m))
    }
    fn index_many<'a>(
        conn: &rusqlite::Connection,
        materials: impl IntoIterator<Item = &'a Material>,
    ) -> Result<()> {
        let mut upsert = conn
            .prepare_cached("INSERT INTO materials(id,revision,title,deleted_at,confirmed,snapshot) VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,title=excluded.title,deleted_at=excluded.deleted_at,confirmed=excluded.confirmed,snapshot=excluded.snapshot")
            .map_err(sql_error)?;
        let mut delete_fts = conn
            .prepare_cached("DELETE FROM material_fts WHERE material_id=?1")
            .map_err(sql_error)?;
        let mut insert_fts = conn
            .prepare_cached(
                "INSERT INTO material_fts(material_id,title,body,metadata) VALUES (?1,?2,?3,?4)",
            )
            .map_err(sql_error)?;
        for m in materials {
            let id = m.id.to_string();
            let snapshot = serde_json::to_string(m).map_err(|_| DomainError::Corrupt)?;
            upsert
                .execute(params![
                    id,
                    m.revision,
                    m.metadata.title,
                    m.deleted_at.map(|t| t.to_rfc3339()),
                    m.confirmed.is_some(),
                    snapshot
                ])
                .map_err(sql_error)?;
            delete_fts.execute([&id]).map_err(sql_error)?;
            if m.deleted_at.is_none() {
                let memory = m.confirmed.as_ref().map(|v| v.text.as_str()).unwrap_or("");
                let meta = format!(
                    "{} {} {}",
                    m.metadata.category,
                    m.metadata.project,
                    m.metadata.tags.join(" ")
                );
                insert_fts
                    .execute(params![
                        id,
                        normalize_search_text(&m.metadata.title),
                        normalize_search_text(&format!(
                            "{}\n{memory}\n{}",
                            m.body, m.extracted_text
                        )),
                        normalize_search_text(&meta)
                    ])
                    .map_err(sql_error)?;
            }
        }
        Ok(())
    }
    fn task_summaries(&self) -> Result<Vec<TaskMaterialSummary>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT m.id, m.revision, m.title,
                        json_extract(m.snapshot, '$.metadata.project'),
                        json_extract(m.snapshot, '$.metadata.tags'),
                        task.value
                 FROM materials m
                 JOIN json_each(m.snapshot, '$.actions') AS task
                 WHERE m.deleted_at IS NULL AND m.confirmed=1
                   AND json_extract(task.value, '$.kind')='task'
                 ORDER BY m.id DESC, CAST(task.key AS INTEGER)",
            )
            .map_err(sql_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, u32>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })
            .map_err(sql_error)?;
        let mut summaries: Vec<TaskMaterialSummary> = Vec::new();
        for row in rows {
            let (id, revision, title, project, tags, task) = row.map_err(sql_error)?;
            let id: Id = id.parse().map_err(|_| DomainError::Corrupt)?;
            let task: DerivedAction =
                serde_json::from_str(&task).map_err(|_| DomainError::Corrupt)?;
            if task.material_id != id || task.kind != ActionKind::Task {
                return Err(DomainError::Corrupt);
            }
            if let Some(summary) = summaries.last_mut().filter(|summary| summary.id == id) {
                summary.tasks.push(task);
            } else {
                summaries.push(TaskMaterialSummary {
                    id,
                    revision,
                    title,
                    project,
                    tags: serde_json::from_str(&tags).map_err(|_| DomainError::Corrupt)?,
                    tasks: vec![task],
                });
            }
        }
        Ok(summaries)
    }
    fn refresh(&self) -> Result<()> {
        let fts_version: Option<String> = self
            .db
            .lock()
            .query_row(
                "SELECT value FROM settings WHERE key='fts_content_version'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_error)?;
        if fts_version
            .as_deref()
            .is_some_and(|v| v != FTS_CONTENT_VERSION)
        {
            return Err(DomainError::Invalid(
                "Неизвестная версия FTS индекса".into(),
            ));
        }
        let base = managed(&self.root, "materials")?;
        // Keep only identifiers while scanning; snapshots may each contain multi-megabyte
        // bodies and extracted text. A missing directory is never a tombstone.
        let mut known_ids: std::collections::HashSet<Id> = {
            let conn = self.db.lock();
            let mut stmt = conn
                .prepare("SELECT id FROM materials")
                .map_err(sql_error)?;
            stmt.query_map([], |r| r.get::<_, String>(0))
                .map_err(sql_error)?
                .map(|row| {
                    row.map_err(sql_error)?
                        .parse()
                        .map_err(|_| DomainError::Corrupt)
                })
                .collect::<Result<_>>()?
        };
        let mut ids = Vec::new();
        for entry in fs::read_dir(base).map_err(io_error)? {
            fault("scan")?;
            let entry = entry.map_err(io_error)?;
            reject_link(&entry.path())?;
            if !entry.file_type().map_err(io_error)?.is_dir() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| DomainError::Corrupt)?;
            let id: Id = name.parse().map_err(|_| DomainError::Corrupt)?;
            if name != id.to_string() {
                return Err(DomainError::Corrupt);
            }
            // Ignore incomplete capture directory only if it has no source document.
            if !self.source(id)?.try_exists().map_err(io_error)? {
                if known_ids.contains(&id) {
                    return Err(DomainError::Corrupt);
                }
                continue;
            }
            ids.push(id);
        }
        ids.sort_unstable();

        // Pass one validates every canonical document before any index update. It
        // retains only changed IDs and source-content hashes, never full Materials.
        let mut changed = Vec::new();
        let mut all_hashes = fts_version.is_none().then(|| Vec::with_capacity(ids.len()));
        let mut needs_task_state_v2 = false;
        for id in &ids {
            fault("parse")?;
            let (parsed, source_hash) = self.read_with_hash(*id)?;
            let previous = self.snapshot(*id)?;
            let (material, normalize_source) =
                self.prepare_refresh_material(parsed, previous.as_ref())?;
            known_ids.remove(id);
            needs_task_state_v2 |= crate::format::needs_task_state_v2(&material);
            let current = serde_json::to_string(&material).map_err(|_| DomainError::Corrupt)?;
            let previous_json = previous
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|_| DomainError::Corrupt)?;
            if previous_json.as_deref() != Some(current.as_str()) || normalize_source {
                changed.push((*id, source_hash));
            }
            if let Some(all_hashes) = &mut all_hashes {
                all_hashes.push((*id, source_hash));
            }
        }
        if !known_ids.is_empty() {
            return Err(DomainError::Corrupt);
        }

        // No source writes or index updates until the complete scan and all parses
        // succeeded. The apply pass is sorted and processes one full Material at a time.
        fault("scan_apply")?;
        if needs_task_state_v2 {
            crate::format::mark_task_state_v2(&self.root)?;
        }
        let apply_ids: Vec<(Id, [u8; 32])> = if let Some(all_hashes) = all_hashes {
            // Rebuild needs every current source. Hashes make the apply pass detect
            // external edits between validation and application without relying on mtime.
            all_hashes
        } else {
            changed.into_iter().collect()
        };
        // Complete canonical source normalization before acquiring SQLite's write
        // transaction, and retain only the post-write content hashes for verification.
        let mut prepared_hashes = Vec::with_capacity(apply_ids.len());
        for (id, expected_hash) in &apply_ids {
            fault("parse")?;
            let (parsed, actual_hash) = self.read_with_hash(*id)?;
            if *expected_hash != actual_hash {
                return Err(DomainError::Conflict);
            }
            let previous = self.snapshot(*id)?;
            let (material, normalize_source) =
                self.prepare_refresh_material(parsed, previous.as_ref())?;
            let prepared_hash = if normalize_source {
                self.write_with_hash(&material)?
            } else {
                actual_hash
            };
            prepared_hashes.push((*id, prepared_hash));
        }
        self.db.transaction(&mut || {
            if fts_version.is_none() {
                self.db
                    .lock()
                    .execute("DELETE FROM material_fts", [])
                    .map_err(sql_error)?;
            }
            for (id, expected_hash) in &prepared_hashes {
                fault("parse")?;
                let (material, actual_hash) = self.read_with_hash(*id)?;
                if *expected_hash != actual_hash {
                    return Err(DomainError::Conflict);
                }
                self.index(&material)?;
            }
            if fts_version.is_none() {
                self.db
                    .lock()
                    .execute(
                        "INSERT INTO settings(key,value) VALUES ('fts_content_version',?1)
                         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        [FTS_CONTENT_VERSION],
                    )
                    .map_err(sql_error)?;
            }
            fault("scan_commit")?;
            Ok(())
        })
    }
    fn snapshot(&self, id: Id) -> Result<Option<Material>> {
        let snapshot: Option<String> = self
            .db
            .lock()
            .query_row(
                "SELECT snapshot FROM materials WHERE id=?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_error)?;
        snapshot
            .map(|json| serde_json::from_str(&json).map_err(|_| DomainError::Corrupt))
            .transpose()
    }
    fn prepare_refresh_material(
        &self,
        mut m: Material,
        previous: Option<&Material>,
    ) -> Result<(Material, bool)> {
        let parsed = m.clone();
        if m.kind == MaterialKind::Pdf
            && m.pdf_text_status == vemi_core::model::PdfTextStatus::Pending
        {
            let original = managed(
                &self.root,
                m.original_ref
                    .as_deref()
                    .ok_or(DomainError::MissingOriginal)?,
            )?;
            crate::pdf::extract_file(&mut m, &original);
        }
        let source = m.clone();
        let mut derived_only = false;
        if let Some(previous) = previous {
            let mut without_pdf_derivative = m.clone();
            without_pdf_derivative.extracted_text = previous.extracted_text.clone();
            without_pdf_derivative.pdf_text_status = previous.pdf_text_status;
            derived_only = without_pdf_derivative == *previous;
            if m != *previous && m.revision <= previous.revision {
                m.revision = previous.revision;
                if derived_only {
                    m.updated_at = previous.updated_at;
                } else {
                    m.bump(Utc::now())?;
                }
            }
        }
        let normalize_source = m != parsed || (m != source && !derived_only);
        Ok((m, normalize_source))
    }
    fn save(&self, m: &Material, action: &str) -> Result<()> {
        fault(&format!("{action}_before_source"))?;
        self.write(m)?;
        fault(&format!("{action}_after_source"))?;
        self.db.transaction(&mut || {
            fault("index_commit")?;
            self.index(m)?;
            self.record(&AuditEntry {
                material_id: m.id,
                action: action.into(),
                at: Utc::now(),
            })
        })?;
        fault("after_commit")
    }
}
impl AuditLog for Inner {
    fn record(&self, e: &AuditEntry) -> Result<()> {
        self.db
            .lock()
            .execute(
                "INSERT INTO audit_log(material_id,action,at) VALUES (?1,?2,?3)",
                params![e.material_id.to_string(), e.action, e.at.to_rfc3339()],
            )
            .map_err(sql_error)?;
        Ok(())
    }
}
impl Vault {
    /// Read-only health check on the open DB connection; never repairs/checkpoints.
    pub fn diagnose(&self) -> crate::diagnostics::Report {
        let inner = self.inner.lock();
        let connection = inner.db.lock();
        crate::diagnostics::doctor_live(&inner.root, &connection)
    }

    /// Create a canonical backup while this Vault's exclusive writer lock remains held.
    pub fn backup(&self, destination: &Path) -> Result<crate::backup::Manifest> {
        let inner = self.inner.lock();
        let connection = inner.db.lock();
        crate::backup::backup_locked(&inner.root, destination, Some(&connection))
    }

    /// Explicit safe cache rebuild; old DB/sidecars remain in a recovery directory.
    pub fn repair_index(root: &Path) -> Result<()> {
        reject_link(root)?;
        let root = root.canonicalize().map_err(io_error)?;
        crate::format::check(&root)?;
        let lock = writer_lock(&root)?;
        let mut report = crate::diagnostics::doctor(&root);
        if report.findings.iter().any(|f| f.code == "index_busy") {
            let existing = Db::open(&managed(&root, "index.sqlite3")?)?;
            existing
                .lock()
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
                .map_err(sql_error)?;
            drop(existing);
            report = crate::diagnostics::doctor(&root);
        }
        if !report.repairable() {
            return Err(DomainError::Corrupt);
        }
        let staging = format!(".repair-{}.sqlite3", Id::new());
        let db = Db::open(&managed(&root, &staging)?)?;
        let inner = Inner {
            root: root.clone(),
            db,
            _lock: lock,
        };
        inner.refresh()?;
        inner
            .db
            .lock()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .map_err(sql_error)?;
        // Close staging DB before Windows moves. Keep writer lock through install.
        let Inner {
            db, _lock: lock, ..
        } = inner;
        drop(db);
        let recovery = format!(".recovery/{}", Id::new());
        directory(&root, &recovery)?;
        for name in ["index.sqlite3", "index.sqlite3-wal", "index.sqlite3-shm"] {
            let old = managed(&root, name)?;
            if old.try_exists().map_err(io_error)? {
                fs::rename(old, managed(&root, &format!("{recovery}/{name}"))?)
                    .map_err(io_error)?;
            }
        }
        fs::rename(managed(&root, &staging)?, managed(&root, "index.sqlite3")?)
            .map_err(io_error)?;
        #[cfg(unix)]
        File::open(&root)
            .and_then(|f| f.sync_all())
            .map_err(io_error)?;
        drop(lock);
        Ok(())
    }
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        reject_link(root)?;
        fs::create_dir_all(root).map_err(io_error)?;
        let root = root.canonicalize().map_err(io_error)?;
        if root
            .join(".restore-incomplete")
            .try_exists()
            .map_err(io_error)?
        {
            return Err(DomainError::Corrupt);
        }
        crate::format::check(&root)?;
        let fresh = fs::read_dir(&root).map_err(io_error)?.next().is_none();
        let lock = writer_lock(&root)?;
        if fresh {
            crate::format::initialize(&root)?;
        }
        // Never recreate a missing materials directory in an existing indexed vault.
        if root.join("index.sqlite3").exists()
            && !root.join("materials").try_exists().map_err(io_error)?
        {
            return Err(DomainError::Corrupt);
        }
        directory(&root, "materials")?;
        directory(&root, "originals")?;
        // Sidecars must not point outside the vault either.
        for name in ["index.sqlite3", "index.sqlite3-wal", "index.sqlite3-shm"] {
            managed(&root, name)?;
        }
        let db = Db::open(&managed(&root, "index.sqlite3")?)?;
        let inner = Inner {
            root,
            db,
            _lock: lock,
        };
        inner.refresh()?;
        Ok(Self {
            inner: Mutex::new(inner),
        })
    }
    pub fn capture_text(&self, metadata: Metadata, body: String) -> Result<Material> {
        let inner = self.inner.lock();
        let mut m = Material::new(MaterialKind::Text, metadata, Utc::now());
        m.body = body;
        m.validate()?;
        inner.save(&m, "capture_text")?;
        Ok(m)
    }
    pub fn create_task(&self, title: String, due: Option<chrono::NaiveDate>) -> Result<Material> {
        let inner = self.inner.lock();
        let metadata = Metadata {
            title: title.clone(),
            ..Default::default()
        };
        let mut material = Material::new(MaterialKind::Text, metadata.clone(), Utc::now());
        material.body = title.clone();
        material.confirmed = Some(Memory {
            text: title.clone(),
            metadata,
            confirmed_at: Utc::now(),
        });
        material.actions.push(DerivedAction {
            id: Id::new(),
            material_id: material.id,
            kind: ActionKind::Task,
            title,
            status: TaskStatus::Open,
            due,
            start: None,
            end: None,
            confidence: 0,
            evidence: String::new(),
        });
        material.validate()?;
        inner.save(&material, "create_task")?;
        Ok(material)
    }
    pub fn capture_url(&self, metadata: Metadata, url: String, body: String) -> Result<Material> {
        let inner = self.inner.lock();
        let mut m = Material::new(MaterialKind::Url, metadata, Utc::now());
        m.url = Some(url);
        m.body = body;
        m.validate()?;
        inner.save(&m, "capture_url")?;
        Ok(m)
    }
    pub fn capture_file(&self, metadata: Metadata, path: &Path) -> Result<Material> {
        metadata.validate()?;
        reject_link(path)?;
        let mut file = File::open(path).map_err(|_| DomainError::MissingOriginal)?;
        let info = file.metadata().map_err(io_error)?;
        if !info.is_file() || forbidden(&info) || info.len() > MAX_FILE {
            return Err(DomainError::Invalid("Нужен обычный файл до 32 MiB".into()));
        }
        let inner = self.inner.lock();
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| {
                !e.is_empty() && e.len() <= 12 && e.chars().all(|c| c.is_ascii_alphanumeric())
            })
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let mut m = Material::new(MaterialKind::File, metadata, Utc::now());
        let dir = directory(&inner.root, &format!("originals/{}", m.id))?;
        let reference = format!("originals/{}/source.{extension}", m.id);
        let target = managed(&inner.root, &reference)?;
        let mut staged = NamedTempFile::new_in(dir).map_err(io_error)?;
        let count = std::io::copy(&mut Read::by_ref(&mut file).take(MAX_FILE + 1), &mut staged)
            .map_err(io_error)?;
        if count > MAX_FILE || count != info.len() {
            return Err(DomainError::Invalid("Файл превышает 32 MiB".into()));
        }
        staged.as_file().sync_all().map_err(io_error)?;
        fault("import_copy")?;
        let digest = crate::recovery::hash_file(staged.path())?;
        if crate::recovery::hash_file(path)? != digest {
            return Err(DomainError::Storage);
        }
        fault("import_hash")?;
        let mut magic = [0u8; 8];
        let n = File::open(staged.path())
            .and_then(|mut f| f.read(&mut magic))
            .map_err(io_error)?;
        m.kind = if extension == "pdf" && magic[..n].starts_with(b"%PDF-") {
            MaterialKind::Pdf
        } else if magic[..n].starts_with(b"\x89PNG\r\n\x1a\n")
            || magic[..n].starts_with(b"\xff\xd8\xff")
            || magic[..n].starts_with(b"GIF8")
        {
            MaterialKind::Image
        } else {
            MaterialKind::File
        };
        if m.kind == MaterialKind::Pdf {
            m.pdf_text_status = vemi_core::model::PdfTextStatus::Pending;
        }
        staged
            .persist_noclobber(target.clone())
            .map_err(|_| DomainError::Storage)?;
        fault("import_move")?;
        atomic_write(
            &managed(&inner.root, &format!("originals/{}/original.sha256", m.id))?,
            digest.as_bytes(),
        )?;
        m.original_ref = Some(reference);
        m.original_name = Some(
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .chars()
                .take(60)
                .map(|c| {
                    if c.is_control() || ['/', '\\', ':'].contains(&c) {
                        '_'
                    } else {
                        c
                    }
                })
                .collect(),
        );
        if m.kind == MaterialKind::Pdf {
            crate::pdf::extract_file(&mut m, &target);
        }
        m.validate()?;
        inner.save(&m, "capture_file")?;
        Ok(m)
    }
    pub fn get(&self, id: Id) -> Result<Material> {
        let inner = self.inner.lock();
        inner.refresh()?;
        inner.read(id)
    }
    pub fn list(&self, offset: u32, limit: u32, memory_only: bool) -> Result<Vec<Material>> {
        self.list_filtered(offset, limit, memory_only, false)
    }
    pub fn list_tasks(&self) -> Result<Vec<TaskMaterialSummary>> {
        let inner = self.inner.lock();
        inner.refresh()?;
        inner.task_summaries()
    }
    pub(crate) fn list_filtered(
        &self,
        offset: u32,
        limit: u32,
        memory_only: bool,
        inbox_only: bool,
    ) -> Result<Vec<Material>> {
        if limit == 0 || limit > 100 {
            return Err(DomainError::Invalid("Page limit 1–100".into()));
        }
        let inner = self.inner.lock();
        inner.refresh()?;
        let conn = inner.db.lock();
        let mut stmt=conn.prepare("SELECT snapshot FROM materials WHERE deleted_at IS NULL AND (?1=0 OR confirmed=1) AND (?4=0 OR confirmed=0) ORDER BY id DESC LIMIT ?2 OFFSET ?3").map_err(sql_error)?;
        let rows = stmt
            .query_map(params![memory_only, limit, offset, inbox_only], |r| {
                r.get::<_, String>(0)
            })
            .map_err(sql_error)?;
        rows.map(|r| serde_json::from_str(&r.map_err(sql_error)?).map_err(|_| DomainError::Corrupt))
            .collect()
    }
    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<Material>> {
        if query.len() > 500 || limit == 0 || limit > 100 {
            return Err(DomainError::Invalid(
                "Query до 500 bytes; limit 1–100".into(),
            ));
        }
        let Some(literal) = prefix_query(query) else {
            return Ok(vec![]);
        };
        let inner = self.inner.lock();
        inner.refresh()?;
        let conn = inner.db.lock();
        let mut stmt=conn.prepare("SELECT m.snapshot FROM material_fts f JOIN materials m ON m.id=f.material_id WHERE material_fts MATCH ?1 AND m.deleted_at IS NULL ORDER BY rank LIMIT ?2").map_err(sql_error)?;
        let rows = stmt
            .query_map(params![literal, limit], |r| r.get::<_, String>(0))
            .map_err(sql_error)?;
        rows.map(|r| serde_json::from_str(&r.map_err(sql_error)?).map_err(|_| DomainError::Corrupt))
            .collect()
    }
    pub fn mutate(
        &self,
        id: Id,
        expected: u32,
        action: &str,
        change: impl FnOnce(&mut Material) -> Result<()>,
    ) -> Result<Material> {
        let inner = self.inner.lock();
        inner.refresh()?;
        let mut m = inner.read(id)?;
        if m.revision != expected {
            return Err(DomainError::Conflict);
        }
        if m.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        let identity = (
            m.id,
            m.kind,
            m.created_at,
            m.original_ref.clone(),
            m.url.clone(),
        );
        change(&mut m)?;
        if identity
            != (
                m.id,
                m.kind,
                m.created_at,
                m.original_ref.clone(),
                m.url.clone(),
            )
        {
            return Err(DomainError::Invalid(
                "Нельзя менять identity/source через update".into(),
            ));
        }
        m.bump(Utc::now())?;
        m.validate()?;
        if crate::format::needs_task_state_v2(&m) {
            crate::format::mark_task_state_v2(&inner.root)?;
        }
        inner.save(&m, action)?;
        Ok(m)
    }
    pub fn update_metadata(&self, id: Id, expected: u32, metadata: Metadata) -> Result<Material> {
        self.mutate(id, expected, "update_metadata", |m| {
            metadata.validate()?;
            m.metadata = metadata.clone();
            if let Some(memory) = &mut m.confirmed {
                memory.metadata = metadata;
            }
            Ok(())
        })
    }
    pub fn soft_delete(&self, id: Id, expected: u32) -> Result<Material> {
        self.mutate(id, expected, "soft_delete", |m| {
            m.deleted_at = Some(Utc::now());
            Ok(())
        })
    }
    pub fn read_original(&self, id: Id) -> Result<Vec<u8>> {
        let inner = self.inner.lock();
        let m = inner.read(id)?;
        let reference = m.original_ref.ok_or(DomainError::MissingOriginal)?;
        let path = managed(&inner.root, &reference)?;
        let digest_path = managed(&inner.root, &format!("originals/{id}/original.sha256"))?;
        if digest_path.try_exists().map_err(io_error)? {
            let expected = fs::read_to_string(digest_path).map_err(io_error)?;
            if crate::recovery::hash_file(&path)? != expected {
                return Err(DomainError::Corrupt);
            }
        }
        let mut bytes = vec![];
        File::open(path)
            .map_err(|_| DomainError::MissingOriginal)?
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(DomainError::Corrupt);
        }
        Ok(bytes)
    }
    pub fn reindex(&self) -> Result<()> {
        let inner = self.inner.lock();
        inner.refresh()?;
        inner.db.transaction(&mut || {
            inner
                .db
                .lock()
                .execute("DELETE FROM material_fts", [])
                .map_err(sql_error)?;
            let snapshots: Vec<Material> = {
                let conn = inner.db.lock();
                let mut stmt = conn
                    .prepare("SELECT snapshot FROM materials")
                    .map_err(sql_error)?;
                stmt.query_map([], |r| r.get(0))
                    .map_err(sql_error)?
                    .collect::<std::result::Result<Vec<String>, _>>()
                    .map_err(sql_error)?
                    .into_iter()
                    .map(|s| serde_json::from_str(&s).map_err(|_| DomainError::Corrupt))
                    .collect::<Result<Vec<_>>>()?
            };
            Inner::index_many(&inner.db.lock(), snapshots.iter())?;
            inner
                .db
                .lock()
                .execute(
                    "INSERT INTO settings(key,value) VALUES ('fts_content_version',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    [FTS_CONTENT_VERSION],
                )
                .map_err(sql_error)?;
            Ok(())
        })
    }
}

// Fault hooks cannot be enabled in production builds. Per-thread avoids test races.
#[cfg(test)]
thread_local! { static FAILURE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
thread_local! { static CRASH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
fn fault(point: &str) -> Result<()> {
    #[cfg(test)]
    if FAILURE.with(|p| p.borrow().as_deref() == Some(point)) {
        if CRASH.with(std::cell::Cell::get) {
            std::process::exit(91);
        }
        return Err(DomainError::Storage);
    }
    let _ = point;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vemi_core::ports::{Change, MaterialRepository};

    #[test]
    fn task_list_projection_excludes_large_pdf_source_and_extracted_text() {
        let root = tempfile::tempdir().unwrap();
        let vault = Vault::open(root.path()).unwrap();
        let expected_due = chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        {
            let inner = vault.inner.lock();
            for index in 0..66 {
                let metadata = Metadata {
                    title: format!("Task source {index}"),
                    project: "Long term".into(),
                    tags: vec!["important".into(), "projected".into()],
                    ..Default::default()
                };
                let mut material = Material::new(MaterialKind::Pdf, metadata.clone(), Utc::now());
                material.body = "b".repeat(128 * 1024);
                material.extracted_text = "e".repeat(128 * 1024);
                material.pdf_text_status = vemi_core::model::PdfTextStatus::Extracted;
                material.original_ref = Some(format!("originals/{}/source.pdf", material.id));
                if index != 64 {
                    material.confirmed = Some(Memory {
                        text: "Confirmed source".into(),
                        metadata,
                        confirmed_at: Utc::now(),
                    });
                }
                if index == 65 {
                    material.deleted_at = Some(Utc::now());
                }
                material.actions.push(DerivedAction {
                    id: Id::new(),
                    material_id: material.id,
                    kind: ActionKind::Task,
                    title: format!("Task {index}"),
                    status: TaskStatus::Open,
                    due: Some(expected_due),
                    start: None,
                    end: None,
                    confidence: 0,
                    evidence: String::new(),
                });
                material.validate().unwrap();
                let original_dir =
                    directory(&inner.root, &format!("originals/{}", material.id)).unwrap();
                fs::write(original_dir.join("source.pdf"), b"PDF fixture").unwrap();
                inner.save(&material, "capture_file").unwrap();
            }
        }

        let summaries = vault.list_tasks().unwrap();
        assert_eq!(summaries.len(), 64);
        assert!(summaries.iter().all(|summary| {
            summary.tasks.len() == 1
                && summary.tasks[0].due == Some(expected_due)
                && summary.title.starts_with("Task source ")
                && summary.project == "Long term"
                && summary.tags == ["important", "projected"]
        }));
        let projected_bytes: usize = summaries
            .iter()
            .map(|summary| {
                summary.title.len()
                    + summary.project.len()
                    + summary.tags.iter().map(String::len).sum::<usize>()
                    + summary
                        .tasks
                        .iter()
                        .map(|task| task.title.len() + task.evidence.len())
                        .sum::<usize>()
            })
            .sum();
        assert!(projected_bytes < 64 * 1024);
    }

    // Keep the process-crash lifecycle test separate from repeated fault-boundary lock cycles.
    static STORAGE_PROCESS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn task_status_faults_recover_without_losing_markdown_state() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        for point in [
            "write_temp",
            "write_rename",
            "task_update_after_source",
            "index_commit",
        ] {
            let d = tempfile::tempdir().unwrap();
            let v = Vault::open(d.path()).unwrap();
            let base = v.create_task("Отчётность".into(), None).unwrap();
            let due = chrono::NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
            FAILURE.with(|hook| *hook.borrow_mut() = Some(point.into()));
            let result = v.change(
                base.id,
                base.revision,
                Change::TaskUpdate {
                    action_id: base.actions[0].id,
                    status: Some(TaskStatus::Done),
                    due: Some(Some(due)),
                },
            );
            FAILURE.with(|hook| *hook.borrow_mut() = None);
            assert!(result.is_err(), "{point}");
            drop(v);

            let reopened = Vault::open(d.path()).unwrap();
            let actual = reopened.get(base.id).unwrap();
            assert_eq!(actual.body, base.body, "{point}");
            assert!(
                actual == base
                    || (actual.revision == base.revision + 1
                        && actual.actions[0].status == TaskStatus::Done
                        && actual.actions[0].due == Some(due)),
                "{point}"
            );
            assert!(reopened.diagnose().healthy(), "{point}");
            assert_eq!(reopened.search("отчет", 10).unwrap()[0].id, base.id);
        }
    }

    #[test]
    fn interrupted_marker_upgrade_retries_without_changing_task_source() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        for point in ["write_temp", "write_rename"] {
            let d = tempfile::tempdir().unwrap();
            let v = Vault::open(d.path()).unwrap();
            let task = v.create_task("Отчётность".into(), None).unwrap();
            let done = v
                .change(
                    task.id,
                    task.revision,
                    Change::TaskUpdate {
                        action_id: task.actions[0].id,
                        status: Some(TaskStatus::Done),
                        due: None,
                    },
                )
                .unwrap();
            let source = d.path().join(format!("materials/{}/source.md", task.id));
            let original = fs::read(&source).unwrap();
            drop(v);
            let marker = d.path().join("vault.json");
            let v1 = b"{\"formatVersion\":1,\"materialFormatVersion\":1}\n";
            fs::write(&marker, v1).unwrap();

            FAILURE.with(|hook| *hook.borrow_mut() = Some(point.into()));
            let failed = Vault::open(d.path());
            FAILURE.with(|hook| *hook.borrow_mut() = None);
            assert!(failed.is_err(), "{point}");
            let version = crate::format::check(d.path()).unwrap().unwrap();
            assert_eq!(
                version.material_format_version,
                if point == "write_temp" { 1 } else { 2 },
                "{point}"
            );
            assert_eq!(fs::read(&source).unwrap(), original, "{point}");

            let reopened = Vault::open(d.path()).unwrap();
            assert_eq!(reopened.get(task.id).unwrap(), done);
            assert!(reopened.diagnose().healthy());
            assert_eq!(fs::read(&source).unwrap(), original);
        }
    }

    #[test]
    fn storage_recovery_fault_boundaries_restart_without_silent_loss() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        for action in ["capture_text", "update_metadata", "confirm", "soft_delete"] {
            for point in [
                format!("{action}_before_source"),
                "write_temp".into(),
                "write_rename".into(),
                format!("{action}_after_source"),
                "index_commit".into(),
                "after_commit".into(),
            ] {
                let d = tempfile::tempdir().unwrap();
                let v = Vault::open(d.path()).unwrap();
                let base = v
                    .capture_text(
                        Metadata {
                            title: "keep".into(),
                            ..Default::default()
                        },
                        "original body".into(),
                    )
                    .unwrap();
                let mut next = base.clone();
                next.metadata.title = "changed".into();
                next.bump(Utc::now()).unwrap();
                FAILURE.with(|p| *p.borrow_mut() = Some(point.clone()));
                let result = {
                    let inner = v.inner.lock();
                    inner.save(&next, action)
                };
                FAILURE.with(|p| *p.borrow_mut() = None);
                assert!(result.is_err(), "{action}/{point}");
                drop(v);
                let reopened = Vault::open(d.path()).unwrap_or_else(|error| {
                    panic!("reopen failed after {action}/{point}: {error:?}")
                });
                let actual = reopened.get(base.id).unwrap();
                assert!(actual == base || actual == next, "{action}/{point}");
                assert_eq!(actual.body, "original body");
            }
        }
    }
    #[test]
    fn storage_recovery_crash_subprocess_child() {
        let Ok(root) = std::env::var("VEMI_CRASH_TEST_VAULT") else {
            return;
        };
        let point = std::env::var("VEMI_CRASH_TEST_POINT").unwrap();
        let vault = Vault::open(root).unwrap();
        FAILURE.with(|f| *f.borrow_mut() = Some(point));
        CRASH.with(|c| c.set(true));
        let _ = vault.capture_text(
            Metadata {
                title: "after crash".into(),
                ..Default::default()
            },
            "body survives interrupted create".into(),
        );
        panic!("injection point was not reached");
    }
    #[test]
    fn storage_recovery_real_process_termination_at_create_boundaries() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        for (point, committed) in [
            ("capture_text_before_source", false),
            ("write_temp", false),
            ("write_rename", true),
            ("capture_text_after_source", true),
            ("index_commit", true),
            ("after_commit", true),
        ] {
            let d = tempfile::tempdir().unwrap();
            let v = Vault::open(d.path()).unwrap();
            drop(v);
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "vault::tests::storage_recovery_crash_subprocess_child",
                ])
                .env("VEMI_CRASH_TEST_VAULT", d.path())
                .env("VEMI_CRASH_TEST_POINT", point)
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(91), "{point}");
            let reopened = Vault::open(d.path()).unwrap();
            let items = reopened.list(0, 100, false).unwrap();
            assert_eq!(items.len(), usize::from(committed), "{point}");
            if committed {
                assert_eq!(items[0].body, "body survives interrupted create");
            }
        }
    }
    #[test]
    fn storage_recovery_import_faults_keep_original_and_never_publish_partial_material() {
        for point in [
            "import_copy",
            "import_hash",
            "import_move",
            "capture_file_before_source",
            "write_temp",
            "write_rename",
            "capture_file_after_source",
            "index_commit",
            "after_commit",
        ] {
            let d = tempfile::tempdir().unwrap();
            let input = tempfile::tempdir().unwrap();
            let p = input.path().join("original.pdf");
            fs::write(&p, b"%PDF-1.7\nfixture").unwrap();
            let v = Vault::open(d.path()).unwrap();
            FAILURE.with(|f| *f.borrow_mut() = Some(point.into()));
            assert!(
                v.capture_file(
                    Metadata {
                        title: "file".into(),
                        ..Default::default()
                    },
                    &p
                )
                .is_err()
            );
            FAILURE.with(|f| *f.borrow_mut() = None);
            drop(v);
            assert_eq!(fs::read(&p).unwrap(), b"%PDF-1.7\nfixture");
            let v = Vault::open(d.path()).unwrap();
            for material in v.list(0, 100, false).unwrap() {
                assert_eq!(v.read_original(material.id).unwrap(), b"%PDF-1.7\nfixture");
            }
        }
    }
    #[test]
    fn storage_recovery_failed_scan_never_applies_partial_index() {
        for point in ["scan", "parse", "scan_apply", "scan_commit"] {
            let d = tempfile::tempdir().unwrap();
            let v = Vault::open(d.path()).unwrap();
            let m = v
                .capture_text(
                    Metadata {
                        title: "keep".into(),
                        ..Default::default()
                    },
                    "old body".into(),
                )
                .unwrap();
            let p = v.inner.lock().source(m.id).unwrap();
            fs::write(
                &p,
                fs::read_to_string(&p)
                    .unwrap()
                    .replace("old body", "new body"),
            )
            .unwrap();
            FAILURE.with(|f| *f.borrow_mut() = Some(point.into()));
            assert!(v.reindex().is_err());
            FAILURE.with(|f| *f.borrow_mut() = None);
            let snapshot: String = v
                .inner
                .lock()
                .db
                .lock()
                .query_row(
                    "SELECT snapshot FROM materials WHERE id=?1",
                    [m.id.to_string()],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(serde_json::from_str::<Material>(&snapshot).unwrap(), m);
            drop(v);
            assert_eq!(
                Vault::open(d.path()).unwrap().get(m.id).unwrap().body,
                "new body"
            );
        }
    }
    #[test]
    fn failed_db_commit_recovers_from_committed_file() {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let m = v
            .capture_text(
                Metadata {
                    title: "before".into(),
                    ..Default::default()
                },
                "truth".into(),
            )
            .unwrap();
        v.inner.lock().db.lock().execute_batch("CREATE TRIGGER fail_index BEFORE INSERT ON materials BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
        // Fault is installed after refresh; directly exercise file-first save boundary.
        let mut changed = m.clone();
        changed.metadata.title = "after".into();
        changed.bump(Utc::now()).unwrap();
        assert!(v.inner.lock().save(&changed, "update").is_err());
        v.inner
            .lock()
            .db
            .lock()
            .execute_batch("DROP TRIGGER fail_index;")
            .unwrap();
        v.reindex().unwrap();
        assert_eq!(v.get(m.id).unwrap(), changed);
    }
    #[test]
    fn atomic_replace_does_not_leave_temp_documents() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("source.md");
        atomic_write(&path, b"before").unwrap();
        atomic_write(&path, b"after").unwrap();
        assert_eq!(fs::read(path).unwrap(), b"after");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }
    #[test]
    fn managed_path_rejects_windows_and_unix_traversal() {
        let d = tempfile::tempdir().unwrap();
        for path in [
            "../x",
            "/etc/passwd",
            "C:/secret",
            "\\\\server\\secret",
            "x/../../y",
            "x:stream",
        ] {
            assert!(managed(d.path(), path).is_err(), "{path}");
        }
    }
}
