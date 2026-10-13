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
    model::{MAX_FILE, Material, MaterialKind, Metadata},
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
pub(crate) fn source_token(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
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
pub(crate) fn directory(root: &Path, relative: &str) -> Result<PathBuf> {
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
        self.read_with_token(id).map(|(material, _)| material)
    }
    fn read_with_token(&self, id: Id) -> Result<(Material, String)> {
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
        let mut bytes = Vec::new();
        file.take(DOCUMENT_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| DomainError::Corrupt)?;
        if bytes.len() as u64 > DOCUMENT_LIMIT {
            return Err(DomainError::Corrupt);
        }
        let source_token = source_token(&bytes);
        let text = String::from_utf8(bytes).map_err(|_| DomainError::Corrupt)?;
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
        Ok((material, source_token))
    }
    fn write(&self, m: &Material) -> Result<()> {
        directory(&self.root, &format!("materials/{}", m.id))?;
        let doc = document(m)?;
        if doc.len() as u64 > DOCUMENT_LIMIT {
            return Err(DomainError::Invalid("Документ слишком велик".into()));
        }
        atomic_write(&self.source(m.id)?, doc.as_bytes())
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
        let mut snapshots = vec![];
        let mut normalize_sources = vec![];
        // A missing directory is never a tombstone. Preserve every last-known row.
        let known: std::collections::HashMap<String, String> = {
            let conn = self.db.lock();
            let mut stmt = conn
                .prepare("SELECT id,snapshot FROM materials")
                .map_err(sql_error)?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(sql_error)?
                .collect::<std::result::Result<_, _>>()
                .map_err(sql_error)?
        };
        let mut seen = std::collections::HashSet::new();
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
            if name != id.to_string() || seen.contains(&name) {
                return Err(DomainError::Corrupt);
            }
            // Ignore incomplete capture directory only if it has no source document.
            if !self.source(id)?.try_exists().map_err(io_error)? {
                let known: bool = self
                    .db
                    .lock()
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM materials WHERE id=?1)",
                        [id.to_string()],
                        |r| r.get(0),
                    )
                    .map_err(sql_error)?;
                if known {
                    return Err(DomainError::Corrupt);
                }
                continue;
            }
            let mut m = self.read(id)?;
            fault("parse")?;
            seen.insert(id.to_string());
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
            if let Some(old) = known.get(&name) {
                let previous: Material =
                    serde_json::from_str(old).map_err(|_| DomainError::Corrupt)?;
                let mut without_pdf_derivative = m.clone();
                without_pdf_derivative.extracted_text = previous.extracted_text.clone();
                without_pdf_derivative.pdf_text_status = previous.pdf_text_status;
                derived_only = without_pdf_derivative == previous;
                if m != previous && m.revision <= previous.revision {
                    m.revision = previous.revision;
                    if derived_only {
                        m.updated_at = previous.updated_at;
                    } else {
                        m.bump(Utc::now())?;
                    }
                }
            }
            if m != parsed || (m != source && !derived_only) {
                normalize_sources.push(m.clone());
            }
            snapshots.push(m);
        }
        if known.keys().any(|id| !seen.contains(id)) {
            return Err(DomainError::Corrupt);
        }
        // No source writes until the complete scan and all parses succeeded.
        fault("scan_apply")?;
        for m in &normalize_sources {
            self.write(m)?;
        }
        let mut changed = Vec::new();
        for m in &snapshots {
            let current = serde_json::to_string(m).map_err(|_| DomainError::Corrupt)?;
            if known.get(&m.id.to_string()) != Some(&current) {
                changed.push(m);
            }
        }
        self.db.transaction(&mut || {
            if fts_version.is_none() {
                // Old indexes contain unnormalized ё. Rebuild from validated sources atomically.
                self.db
                    .lock()
                    .execute("DELETE FROM material_fts", [])
                    .map_err(sql_error)?;
                Self::index_many(&self.db.lock(), snapshots.iter())?;
                self.db
                    .lock()
                    .execute(
                        "INSERT INTO settings(key,value) VALUES ('fts_content_version',?1)",
                        [FTS_CONTENT_VERSION],
                    )
                    .map_err(sql_error)?;
            } else {
                Self::index_many(&self.db.lock(), changed.iter().copied())?;
            }
            fault("scan_commit")?;
            Ok(())
        })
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
    pub fn editor_document(&self, id: Id) -> Result<vemi_core::ports::EditorDocument> {
        let inner = self.inner.lock();
        inner.refresh()?;
        let (material, source_token) = inner.read_with_token(id)?;
        if material.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        if !matches!(material.kind, MaterialKind::Text | MaterialKind::Url) {
            return Err(DomainError::NotSupported);
        }
        Ok(vemi_core::ports::EditorDocument {
            material,
            source_token,
        })
    }
    pub fn edit_body(
        &self,
        id: Id,
        expected_revision: u32,
        expected_source_token: &str,
        body: String,
    ) -> Result<vemi_core::ports::EditorDocument> {
        if expected_source_token.len() != 64
            || !expected_source_token
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Err(DomainError::Invalid("Неверный source token".into()));
        }
        let inner = self.inner.lock();
        inner.refresh()?;
        let (mut material, current_token) = inner.read_with_token(id)?;
        if material.revision != expected_revision || current_token != expected_source_token {
            return Err(DomainError::Conflict);
        }
        if material.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        if !matches!(material.kind, MaterialKind::Text | MaterialKind::Url) {
            return Err(DomainError::NotSupported);
        }
        material.body = body;
        material.bump(Utc::now())?;
        material.validate()?;
        let new_document = document(&material)?;
        if new_document.len() as u64 > DOCUMENT_LIMIT {
            return Err(DomainError::Invalid("Документ слишком велик".into()));
        }
        let new_token = source_token(new_document.as_bytes());
        if let Err(error) = inner.save(&material, "edit_body") {
            // Source is canonical and may have been replaced before SQLite failed.
            // Refresh repairs the rebuildable snapshot/FTS; clients must reread before retrying.
            match inner.read_with_token(id) {
                Ok((_, token)) if token == new_token => {
                    let _ = inner.refresh();
                    return Err(DomainError::RecoveryRequired);
                }
                Ok((_, token)) if token == current_token => return Err(error),
                _ => return Err(DomainError::RecoveryRequired),
            }
        }
        Ok(vemi_core::ports::EditorDocument {
            material,
            source_token: new_token,
        })
    }
    pub fn save_editor_recovery_draft(
        &self,
        id: Id,
        base_revision: u32,
        base_source_token: &str,
        edit_sequence: u32,
        body: String,
    ) -> Result<vemi_core::ports::EditorRecoveryDraft> {
        let inner = self.inner.lock();
        inner.refresh()?;
        let material = inner.read(id)?;
        if material.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        if !matches!(material.kind, MaterialKind::Text | MaterialKind::Url) {
            return Err(DomainError::NotSupported);
        }
        crate::editor_recovery::save(
            &inner.root,
            id,
            base_revision,
            base_source_token,
            edit_sequence,
            &body,
        )
    }
    pub fn editor_recovery_draft(
        &self,
        id: Id,
    ) -> Result<Option<vemi_core::ports::EditorRecoveryDraft>> {
        let inner = self.inner.lock();
        inner.refresh()?;
        let material = inner.read(id)?;
        if material.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        if !matches!(material.kind, MaterialKind::Text | MaterialKind::Url) {
            return Err(DomainError::NotSupported);
        }
        crate::editor_recovery::get(&inner.root, id)
    }
    pub fn delete_editor_recovery_draft(
        &self,
        id: Id,
        expected_edit_sequence: u32,
        expected_draft_token: &str,
    ) -> Result<bool> {
        let inner = self.inner.lock();
        inner.refresh()?;
        let material = inner.read(id)?;
        if material.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        if !matches!(material.kind, MaterialKind::Text | MaterialKind::Url) {
            return Err(DomainError::NotSupported);
        }
        crate::editor_recovery::delete(
            &inner.root,
            id,
            expected_edit_sequence,
            expected_draft_token,
        )
    }
    pub fn list(&self, offset: u32, limit: u32, memory_only: bool) -> Result<Vec<Material>> {
        self.list_filtered(offset, limit, memory_only, false)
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
    use vemi_core::model::{ActionDraft, ActionKind, Memory, SyncState};
    // Keep the process-crash lifecycle test separate from repeated fault-boundary lock cycles.
    static STORAGE_PROCESS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn editor_body_save_preserves_material_state_and_rebuilds_search_after_reopen() {
        let d = tempfile::tempdir().unwrap();
        let vault = Vault::open(d.path()).unwrap();
        let captured = vault
            .capture_text(
                Metadata {
                    title: "editor title".into(),
                    ..Default::default()
                },
                "oldbodyneedle".into(),
            )
            .unwrap();
        let manifest_path = d.path().join("vault.json");
        let manifest_before = fs::read(&manifest_path).unwrap();
        assert!(String::from_utf8_lossy(&manifest_before).contains("\"materialFormatVersion\":1"));
        let before = vault
            .mutate(
                captured.id,
                captured.revision,
                "prepare_editor_fixture",
                |m| {
                    m.metadata.category = "Reference".into();
                    m.metadata.project = "Notes".into();
                    m.metadata.tags = vec!["preserve-me".into()];
                    m.analysis.provider = "rules:test".into();
                    m.confirmed = Some(Memory {
                        text: "confirmed text remains separate".into(),
                        metadata: m.metadata.clone(),
                        confirmed_at: Utc::now(),
                    });
                    m.actions = vec![
                        ActionDraft::new(ActionKind::Task, "preserved action")
                            .into_action(Id::new(), m.id),
                    ];
                    m.policy.sync_allowed = true;
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(before.sync_state, SyncState::Dirty);
        let opened = vault.editor_document(before.id).unwrap();
        assert_eq!(opened.material, before);

        let saved = vault
            .edit_body(
                before.id,
                opened.material.revision,
                &opened.source_token,
                "updatedbodyneedle".into(),
            )
            .unwrap();
        let mut expected = before.clone();
        expected.body = "updatedbodyneedle".into();
        expected.bump(saved.material.updated_at).unwrap();
        assert_eq!(saved.material, expected);
        assert_eq!(saved.material.sync_state, SyncState::Dirty);
        assert_eq!(fs::read(&manifest_path).unwrap(), manifest_before);
        assert_eq!(
            vault.search("updatedbodyneedle", 10).unwrap()[0].body,
            "updatedbodyneedle"
        );
        let source = fs::read(vault.inner.lock().source(before.id).unwrap()).unwrap();
        assert!(source.starts_with(b"---vemi-json\n"));
        assert_eq!(saved.source_token, source_token(&source));

        drop(vault);
        let reopened = Vault::open(d.path()).unwrap();
        assert_eq!(reopened.get(before.id).unwrap(), saved.material);
        assert_eq!(
            reopened.editor_document(before.id).unwrap().source_token,
            saved.source_token
        );
        assert_eq!(
            reopened.search("updatedbodyneedle", 10).unwrap()[0].id,
            before.id
        );
    }

    #[test]
    fn editor_body_save_rejects_stale_revision_and_source_hash_without_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let vault = Vault::open(d.path()).unwrap();
        let material = vault
            .capture_text(
                Metadata {
                    title: "editor conflict fixture".into(),
                    ..Default::default()
                },
                "base body".into(),
            )
            .unwrap();
        let stale = vault.editor_document(material.id).unwrap();
        let first = vault
            .edit_body(
                material.id,
                stale.material.revision,
                &stale.source_token,
                "first committed body".into(),
            )
            .unwrap();
        assert!(matches!(
            vault.edit_body(
                material.id,
                stale.material.revision,
                &stale.source_token,
                "stale body must not win".into()
            ),
            Err(DomainError::Conflict)
        ));
        assert_eq!(vault.get(material.id).unwrap().body, "first committed body");

        // Change only JSON whitespace: same Material revision, different canonical bytes/token.
        let path = vault.inner.lock().source(material.id).unwrap();
        let source = fs::read_to_string(&path).unwrap();
        let reformatted = source.replacen("{\n", "{ \n", 1);
        assert_ne!(source, reformatted);
        fs::write(&path, reformatted.as_bytes()).unwrap();
        let current = vault.editor_document(material.id).unwrap();
        assert_eq!(current.material.revision, first.material.revision);
        assert_ne!(current.source_token, first.source_token);
        assert!(matches!(
            vault.edit_body(
                material.id,
                current.material.revision,
                &first.source_token,
                "stale hash must not win".into()
            ),
            Err(DomainError::Conflict)
        ));
        assert_eq!(fs::read_to_string(path).unwrap(), reformatted);
        assert_eq!(vault.get(material.id).unwrap().body, "first committed body");
    }

    #[test]
    fn concurrent_editor_body_saves_allow_only_one_revision_winner() {
        let d = tempfile::tempdir().unwrap();
        let vault = std::sync::Arc::new(Vault::open(d.path()).unwrap());
        let material = vault
            .capture_text(
                Metadata {
                    title: "concurrent editor fixture".into(),
                    ..Default::default()
                },
                "starting body".into(),
            )
            .unwrap();
        let opened = vault.editor_document(material.id).unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let mut workers = Vec::new();
        for body in ["first concurrent body", "second concurrent body"] {
            let vault = vault.clone();
            let barrier = barrier.clone();
            let token = opened.source_token.clone();
            workers.push(std::thread::spawn(move || {
                barrier.wait();
                vault.edit_body(material.id, opened.material.revision, &token, body.into())
            }));
        }
        barrier.wait();
        let results: Vec<_> = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, Err(DomainError::Conflict)))
                .count(),
            1
        );
        let current = vault.editor_document(material.id).unwrap();
        assert!(matches!(
            current.material.body.as_str(),
            "first concurrent body" | "second concurrent body"
        ));
        assert_eq!(current.material.revision, material.revision + 1);
    }

    #[test]
    fn editor_body_save_can_be_retried_after_recovery_required() {
        let d = tempfile::tempdir().unwrap();
        let vault = Vault::open(d.path()).unwrap();
        let material = vault
            .capture_text(
                Metadata {
                    title: "editor retry fixture".into(),
                    ..Default::default()
                },
                "before retry".into(),
            )
            .unwrap();
        let opened = vault.editor_document(material.id).unwrap();
        FAILURE.with(|failure| *failure.borrow_mut() = Some("index_commit".into()));
        let interrupted = vault.edit_body(
            material.id,
            opened.material.revision,
            &opened.source_token,
            "committed source before recovery".into(),
        );
        FAILURE.with(|failure| *failure.borrow_mut() = None);
        assert!(matches!(interrupted, Err(DomainError::RecoveryRequired)));

        // A retry with the lost acknowledgement must conflict; rereading obtains the
        // recovered revision/token required for the next explicit save.
        assert!(matches!(
            vault.edit_body(
                material.id,
                opened.material.revision,
                &opened.source_token,
                "stale retry must not win".into()
            ),
            Err(DomainError::Conflict)
        ));
        let recovered = vault.editor_document(material.id).unwrap();
        assert_eq!(recovered.material.body, "committed source before recovery");
        let retried = vault
            .edit_body(
                material.id,
                recovered.material.revision,
                &recovered.source_token,
                "saved after recovery".into(),
            )
            .unwrap();
        assert_eq!(retried.material.body, "saved after recovery");
        assert_eq!(
            vault.search("saved after recovery", 10).unwrap()[0].id,
            material.id
        );
        drop(vault);
        let reopened = Vault::open(d.path()).unwrap();
        assert_eq!(reopened.get(material.id).unwrap(), retried.material);
    }

    #[test]
    fn editor_body_save_reports_and_repairs_file_first_failures() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        for (point, committed) in [
            ("edit_body_before_source", false),
            ("write_temp", false),
            ("write_rename", true),
            ("edit_body_after_source", true),
            ("index_commit", true),
            ("after_commit", true),
        ] {
            let d = tempfile::tempdir().unwrap();
            let vault = Vault::open(d.path()).unwrap();
            let material = vault
                .capture_text(
                    Metadata {
                        title: "editor recovery fixture".into(),
                        ..Default::default()
                    },
                    "beforefault".into(),
                )
                .unwrap();
            let opened = vault.editor_document(material.id).unwrap();
            FAILURE.with(|f| *f.borrow_mut() = Some(point.into()));
            let result = vault.edit_body(
                material.id,
                opened.material.revision,
                &opened.source_token,
                "afterfault".into(),
            );
            FAILURE.with(|f| *f.borrow_mut() = None);
            let error = result.unwrap_err();
            if committed {
                assert!(
                    matches!(error, DomainError::RecoveryRequired),
                    "{point}: {error:?}"
                );
            } else {
                assert!(matches!(error, DomainError::Storage), "{point}: {error:?}");
            }
            // Every later read refreshes the rebuildable SQLite/FTS index from source.md.
            let actual = vault.editor_document(material.id).unwrap();
            assert_eq!(
                actual.material.body,
                if committed {
                    "afterfault"
                } else {
                    "beforefault"
                }
            );
            assert_eq!(
                vault
                    .search(
                        if committed {
                            "afterfault"
                        } else {
                            "beforefault"
                        },
                        10
                    )
                    .unwrap()[0]
                    .body,
                actual.material.body,
                "{point}"
            );
            drop(vault);
            let reopened = Vault::open(d.path()).unwrap();
            assert_eq!(
                reopened.get(material.id).unwrap().body,
                actual.material.body,
                "{point}"
            );
        }
    }

    #[test]
    fn editor_recovery_keeps_previous_generation_when_new_pair_is_interrupted() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        let d = tempfile::tempdir().unwrap();
        let vault = Vault::open(d.path()).unwrap();
        let material = vault
            .capture_text(
                Metadata {
                    title: "recovery generation fixture".into(),
                    ..Default::default()
                },
                "canonical body stays separate".into(),
            )
            .unwrap();
        let opened = vault.editor_document(material.id).unwrap();
        let first = vault
            .save_editor_recovery_draft(
                material.id,
                opened.material.revision,
                &opened.source_token,
                1,
                "first complete draft".into(),
            )
            .unwrap();

        // atomic_write reports the injected failure after the sidecar rename. The
        // new body is not published, so readers must continue to expose generation 1.
        FAILURE.with(|failure| *failure.borrow_mut() = Some("write_rename".into()));
        let interrupted = vault.save_editor_recovery_draft(
            material.id,
            opened.material.revision,
            &opened.source_token,
            2,
            "second incomplete draft".into(),
        );
        FAILURE.with(|failure| *failure.borrow_mut() = None);
        assert!(matches!(interrupted, Err(DomainError::Storage)));
        let retained = vault.editor_recovery_draft(material.id).unwrap().unwrap();
        assert_eq!(retained.body, first.body);
        assert_eq!(retained.draft_token, first.draft_token);
        assert_eq!(
            vault.get(material.id).unwrap().body,
            "canonical body stays separate"
        );
        assert!(vault.search("first complete draft", 10).unwrap().is_empty());

        drop(vault);
        let reopened = Vault::open(d.path()).unwrap();
        let retained = reopened
            .editor_recovery_draft(material.id)
            .unwrap()
            .unwrap();
        assert_eq!(retained.body, first.body);
        assert_eq!(retained.draft_token, first.draft_token);
        assert_eq!(
            reopened.get(material.id).unwrap().body,
            "canonical body stays separate"
        );
    }

    #[test]
    fn deleting_latest_editor_recovery_removes_all_superseded_pairs() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        let d = tempfile::tempdir().unwrap();
        let vault = Vault::open(d.path()).unwrap();
        let material = vault
            .capture_text(
                Metadata {
                    title: "recovery cleanup fixture".into(),
                    ..Default::default()
                },
                "canonical body remains authoritative".into(),
            )
            .unwrap();
        let opened = vault.editor_document(material.id).unwrap();
        vault
            .save_editor_recovery_draft(
                material.id,
                opened.material.revision,
                &opened.source_token,
                1,
                "first draft".into(),
            )
            .unwrap();
        let latest = vault
            .save_editor_recovery_draft(
                material.id,
                opened.material.revision,
                &opened.source_token,
                2,
                "latest draft".into(),
            )
            .unwrap();

        // Recreate an older complete pair to model a process stopping before the
        // best-effort pruning after generation 2 had become durable.
        let directory = d
            .path()
            .join(".vemi")
            .join("recovery")
            .join(material.id.to_string());
        let latest_sidecar = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
            .unwrap();
        let latest_body = latest_sidecar.with_extension("md");
        let mut old_sidecar: serde_json::Value =
            serde_json::from_slice(&fs::read(&latest_sidecar).unwrap()).unwrap();
        old_sidecar["editSequence"] = serde_json::Value::from(1);
        fs::write(
            directory.join("1-interrupted-prune.json"),
            serde_json::to_vec(&old_sidecar).unwrap(),
        )
        .unwrap();
        fs::copy(latest_body, directory.join("1-interrupted-prune.md")).unwrap();

        let visible = vault.editor_recovery_draft(material.id).unwrap().unwrap();
        assert_eq!(visible.edit_sequence, 2);
        assert!(
            !vault
                .delete_editor_recovery_draft(material.id, 2, &"0".repeat(64))
                .unwrap()
        );
        assert_eq!(
            vault
                .editor_recovery_draft(material.id)
                .unwrap()
                .unwrap()
                .draft_token,
            latest.draft_token
        );

        assert!(
            vault
                .delete_editor_recovery_draft(
                    material.id,
                    latest.edit_sequence,
                    &latest.draft_token
                )
                .unwrap()
        );
        assert!(vault.editor_recovery_draft(material.id).unwrap().is_none());
        let leftovers = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(
            leftovers.is_empty(),
            "unexpected recovery files: {leftovers:?}"
        );
        assert_eq!(
            vault.get(material.id).unwrap().body,
            "canonical body remains authoritative"
        );
        drop(vault);

        let reopened = Vault::open(d.path()).unwrap();
        assert!(
            reopened
                .editor_recovery_draft(material.id)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            reopened.get(material.id).unwrap().body,
            "canonical body remains authoritative"
        );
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
        if std::env::var("VEMI_CRASH_TEST_ACTION").as_deref() == Ok("edit_body") {
            let id: Id = std::env::var("VEMI_CRASH_TEST_MATERIAL_ID")
                .unwrap()
                .parse()
                .unwrap();
            let opened = vault.editor_document(id).unwrap();
            let _ = vault.edit_body(
                id,
                opened.material.revision,
                &opened.source_token,
                "body after interrupted editor save".into(),
            );
            panic!("injection point was not reached");
        }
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
    fn editor_body_save_recovers_after_process_termination_at_replace_boundaries() {
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
        for (point, committed) in [
            ("edit_body_before_source", false),
            ("write_temp", false),
            ("write_rename", true),
            ("edit_body_after_source", true),
            ("index_commit", true),
            ("after_commit", true),
        ] {
            let d = tempfile::tempdir().unwrap();
            let vault = Vault::open(d.path()).unwrap();
            let material = vault
                .capture_text(
                    Metadata {
                        title: "editor process recovery fixture".into(),
                        ..Default::default()
                    },
                    "body before interrupted save".into(),
                )
                .unwrap();
            drop(vault);

            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "vault::tests::storage_recovery_crash_subprocess_child",
                ])
                .env("VEMI_CRASH_TEST_VAULT", d.path())
                .env("VEMI_CRASH_TEST_POINT", point)
                .env("VEMI_CRASH_TEST_ACTION", "edit_body")
                .env("VEMI_CRASH_TEST_MATERIAL_ID", material.id.to_string())
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(91), "{point}");

            let reopened = Vault::open(d.path()).unwrap();
            let actual = reopened.get(material.id).unwrap();
            assert_eq!(
                actual.body,
                if committed {
                    "body after interrupted editor save"
                } else {
                    "body before interrupted save"
                },
                "{point}"
            );
            assert_eq!(
                actual.revision,
                material.revision + u32::from(committed),
                "{point}"
            );
            assert_eq!(
                reopened
                    .search(
                        if committed {
                            "body after interrupted editor save"
                        } else {
                            "body before interrupted save"
                        },
                        10
                    )
                    .unwrap()[0]
                    .id,
                material.id,
                "{point}"
            );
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
        let _process_guard = STORAGE_PROCESS_TEST_LOCK.lock().unwrap();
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
