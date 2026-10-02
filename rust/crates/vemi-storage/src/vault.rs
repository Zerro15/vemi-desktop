use crate::db::Db;
use chrono::Utc;
use parking_lot::Mutex;
use rusqlite::{OptionalExtension, params};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;
use vemi_core::{
    error::{DomainError, Result},
    id::Id,
    model::{MAX_FILE, Material, MaterialKind, Metadata},
    ports::{AuditEntry, AuditLog},
};

const DOCUMENT_LIMIT: u64 = 4 * 1024 * 1024;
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
fn forbidden(meta: &fs::Metadata) -> bool {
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
fn reject_link(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if forbidden(&m) => Err(DomainError::Invalid(
            "Ссылки/reparse points в vault запрещены".into(),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_error(e)),
    }
}
fn managed(root: &Path, relative: &str) -> Result<PathBuf> {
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
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    reject_link(path)?;
    let parent = path.parent().ok_or(DomainError::Storage)?;
    let mut file = NamedTempFile::new_in(parent).map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    file.persist(path).map_err(|_| DomainError::Storage)?;
    #[cfg(unix)]
    File::open(parent)
        .and_then(|d| d.sync_all())
        .map_err(io_error)?;
    Ok(())
}
fn document(material: &Material) -> Result<String> {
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
fn parse_document(text: &str) -> Result<Material> {
    let text = text
        .strip_prefix("---vemi-json\n")
        .ok_or(DomainError::Corrupt)?;
    let (header, body) = text.split_once("\n---\n").ok_or(DomainError::Corrupt)?;
    let mut material: Material = serde_json::from_str(header).map_err(|_| DomainError::Corrupt)?;
    material.body = body.into();
    material.validate().map_err(|_| DomainError::Corrupt)?;
    Ok(material)
}
impl Inner {
    fn source(&self, id: Id) -> Result<PathBuf> {
        managed(&self.root, &format!("materials/{id}/source.md"))
    }
    fn read(&self, id: Id) -> Result<Material> {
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
        Ok(material)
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
        let snapshot = serde_json::to_string(m).map_err(|_| DomainError::Corrupt)?;
        conn.execute("INSERT INTO materials(id,revision,title,deleted_at,confirmed,snapshot) VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,title=excluded.title,deleted_at=excluded.deleted_at,confirmed=excluded.confirmed,snapshot=excluded.snapshot",
            params![m.id.to_string(),m.revision,m.metadata.title,m.deleted_at.map(|t|t.to_rfc3339()),m.confirmed.is_some(),snapshot]).map_err(sql_error)?;
        conn.execute(
            "DELETE FROM material_fts WHERE material_id=?1",
            [m.id.to_string()],
        )
        .map_err(sql_error)?;
        if m.deleted_at.is_none() {
            let memory = m.confirmed.as_ref().map(|v| v.text.as_str()).unwrap_or("");
            let meta = format!(
                "{} {} {}",
                m.metadata.category,
                m.metadata.project,
                m.metadata.tags.join(" ")
            );
            conn.execute(
                "INSERT INTO material_fts(material_id,title,body,metadata) VALUES (?1,?2,?3,?4)",
                params![
                    m.id.to_string(),
                    m.metadata.title,
                    format!("{}\n{memory}", m.body),
                    meta
                ],
            )
            .map_err(sql_error)?;
        }
        Ok(())
    }
    fn refresh(&self) -> Result<()> {
        let base = managed(&self.root, "materials")?;
        let mut snapshots = vec![];
        for entry in fs::read_dir(base).map_err(io_error)? {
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
            // Ignore incomplete capture directory only if it has no source document.
            if !self.source(id)?.exists() {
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
            let old: Option<String> = self
                .db
                .lock()
                .query_row(
                    "SELECT snapshot FROM materials WHERE id=?1",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()
                .map_err(sql_error)?;
            if let Some(old) = old {
                let previous: Material =
                    serde_json::from_str(&old).map_err(|_| DomainError::Corrupt)?;
                if m != previous && m.revision <= previous.revision {
                    m.revision = previous.revision;
                    m.bump(Utc::now())?;
                    self.write(&m)?;
                }
            }
            snapshots.push(m);
        }
        self.db.transaction(&mut || {
            self.db
                .lock()
                .execute("DELETE FROM materials", [])
                .map_err(sql_error)?;
            self.db
                .lock()
                .execute("DELETE FROM material_fts", [])
                .map_err(sql_error)?;
            for m in &snapshots {
                self.index(m)?;
            }
            Ok(())
        })
    }
    fn save(&self, m: &Material, action: &str) -> Result<()> {
        self.write(m)?;
        self.db.transaction(&mut || {
            self.index(m)?;
            self.record(&AuditEntry {
                material_id: m.id,
                action: action.into(),
                at: Utc::now(),
            })
        })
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
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        reject_link(root)?;
        fs::create_dir_all(root).map_err(io_error)?;
        let root = root.canonicalize().map_err(io_error)?;
        let lock_path = managed(&root, ".vemi.lock")?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)
            .map_err(io_error)?;
        fs2::FileExt::try_lock_exclusive(&lock)
            .map_err(|_| DomainError::Invalid("Vault уже открыт другим процессом".into()))?;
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
        if count > MAX_FILE {
            return Err(DomainError::Invalid("Файл превышает 32 MiB".into()));
        }
        staged.as_file().sync_all().map_err(io_error)?;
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
        staged
            .persist_noclobber(target)
            .map_err(|_| DomainError::Storage)?;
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
        if limit == 0 || limit > 100 {
            return Err(DomainError::Invalid("Page limit 1–100".into()));
        }
        let inner = self.inner.lock();
        inner.refresh()?;
        let conn = inner.db.lock();
        let mut stmt=conn.prepare("SELECT snapshot FROM materials WHERE deleted_at IS NULL AND (?1=0 OR confirmed=1) ORDER BY id DESC LIMIT ?2 OFFSET ?3").map_err(sql_error)?;
        let rows = stmt
            .query_map(params![memory_only, limit, offset], |r| {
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
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        let inner = self.inner.lock();
        inner.refresh()?;
        let conn = inner.db.lock();
        let literal = format!("\"{}\"", query.replace('"', "\"\""));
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
        self.inner.lock().refresh()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
