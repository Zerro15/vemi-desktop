//! Canonical directory backup. Complete manifest is published only after verified copies.
use crate::{
    Vault, format,
    recovery::hash_file,
    vault::{atomic_write, managed, reject_link, writer_lock},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io::Read, path::Path};
use vemi_core::{
    error::{DomainError, Result},
    model::MAX_FILE,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub backup_format: u32,
    pub vault_format: u32,
    pub entries: Vec<Entry>,
}
fn io(_: std::io::Error) -> DomainError {
    DomainError::Storage
}
fn files(root: &Path, relative: &str, output: &mut Vec<String>) -> Result<()> {
    if relative.split('/').count() > 32 || output.len() > 1_000_000 {
        return Err(DomainError::Corrupt);
    }
    let path = managed(root, relative)?;
    let info = fs::symlink_metadata(&path).map_err(io)?;
    reject_link(&path)?;
    if info.is_file() {
        if info.len() > MAX_FILE {
            return Err(DomainError::Invalid("Backup file превышает 32 MiB".into()));
        }
        output.push(relative.into());
    } else if info.is_dir() {
        let mut entries = Vec::new();
        for entry in fs::read_dir(&path).map_err(io)? {
            if output.len() + entries.len() >= 1_000_000 {
                return Err(DomainError::Corrupt);
            }
            entries.push(entry.map_err(io)?);
        }
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e
                .file_name()
                .into_string()
                .map_err(|_| DomainError::Corrupt)?;
            files(root, &format!("{relative}/{name}"), output)?;
        }
    } else {
        return Err(DomainError::Corrupt);
    }
    Ok(())
}
fn new_destination(destination: &Path, source: &Path) -> Result<std::path::PathBuf> {
    reject_link(destination)?;
    let parent_path = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent_path.canonicalize().map_err(io)?;
    let name = destination.file_name().ok_or(DomainError::Storage)?;
    let dest = parent.join(name);
    if dest.starts_with(source) || source.starts_with(&dest) {
        return Err(DomainError::Invalid(
            "Backup/restore destination должен быть отдельной новой папкой".into(),
        ));
    }
    // Atomic reservation. Never overwrite an existing backup/vault, including empty dirs.
    fs::create_dir(&dest).map_err(|_| {
        DomainError::Invalid(
            "Destination уже существует или недоступен. Ничего не заменено.".into(),
        )
    })?;
    Ok(dest)
}
fn copy_verified(source: &Path, destination: &Path) -> Result<Entry> {
    reject_link(source)?;
    let before = hash_file(source)?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(io)?;
    }
    let mut input = fs::File::open(source).map_err(io)?;
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)
        .map_err(io)?;
    let bytes = std::io::copy(
        &mut Read::by_ref(&mut input).take(MAX_FILE + 1),
        &mut output,
    )
    .map_err(io)?;
    if bytes > MAX_FILE {
        return Err(DomainError::Corrupt);
    }
    output.sync_all().map_err(io)?;
    if hash_file(destination)? != before || hash_file(source)? != before {
        return Err(DomainError::Conflict);
    }
    Ok(Entry {
        path: String::new(),
        bytes,
        sha256: before,
    })
}
pub fn backup(root: &Path, destination: &Path) -> Result<Manifest> {
    reject_link(root)?;
    let root = root.canonicalize().map_err(io)?;
    let _lock = writer_lock(&root)?;
    format::check(&root)?;
    backup_locked(&root, destination, None)
}

pub(crate) fn backup_locked(
    root: &Path,
    destination: &Path,
    live_index: Option<&rusqlite::Connection>,
) -> Result<Manifest> {
    format::check(root)?;
    let report = live_index.map_or_else(
        || crate::diagnostics::doctor(root),
        |connection| crate::diagnostics::doctor_live(root, connection),
    );
    if !report.backupable() {
        return Err(DomainError::Corrupt);
    }
    let dest = new_destination(destination, root)?;
    let mut paths = vec![];
    files(root, "materials", &mut paths)?;
    files(root, "originals", &mut paths)?;
    let mut manifest = Manifest {
        backup_format: 1,
        vault_format: 1,
        entries: vec![],
    };
    if root.join("vault.json").exists() {
        paths.push("vault.json".into());
    }
    for path in paths {
        let mut entry = copy_verified(&managed(root, &path)?, &managed(&dest, &path)?)?;
        entry.path = path;
        manifest.entries.push(entry);
    }
    // Empty canonical trees still need to exist on restore.
    for dir in ["materials", "originals"] {
        fs::create_dir_all(managed(&dest, dir)?).map_err(io)?;
    }
    if !dest.join("vault.json").exists() {
        format::initialize(&dest)?;
        manifest.entries.push(Entry {
            path: "vault.json".into(),
            bytes: fs::metadata(dest.join("vault.json")).map_err(io)?.len(),
            sha256: hash_file(&dest.join("vault.json"))?,
        });
    }
    if report
        .findings
        .iter()
        .any(|finding| finding.code == "task_format_mismatch")
    {
        format::mark_task_state_v2(&dest)?;
        let marker = manifest
            .entries
            .iter_mut()
            .find(|entry| entry.path == "vault.json")
            .ok_or(DomainError::Corrupt)?;
        marker.bytes = fs::metadata(dest.join("vault.json")).map_err(io)?.len();
        marker.sha256 = hash_file(&dest.join("vault.json"))?;
    }
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(|_| DomainError::Corrupt)?;
    atomic_write(&managed(&dest, "backup-manifest.json")?, &bytes)?;
    #[cfg(unix)]
    fs::File::open(&dest)
        .and_then(|f| f.sync_all())
        .map_err(io)?;
    Ok(manifest)
}
pub fn restore(backup: &Path, destination: &Path) -> Result<()> {
    reject_link(backup)?;
    let backup = backup.canonicalize().map_err(io)?;
    let file = fs::File::open(managed(&backup, "backup-manifest.json")?).map_err(io)?;
    let mut bytes = vec![];
    file.take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() > 128 * 1024 * 1024 {
        return Err(DomainError::Corrupt);
    }
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|_| DomainError::Corrupt)?;
    if manifest.backup_format != 1
        || manifest.vault_format != 1
        || manifest.entries.len() > 1_000_000
    {
        return Err(DomainError::Corrupt);
    }
    let mut seen = HashSet::new();
    for entry in &manifest.entries {
        if !(entry.path == "vault.json"
            || entry.path.starts_with("materials/")
            || entry.path.starts_with("originals/"))
            || !seen.insert(entry.path.clone())
            || entry.bytes > MAX_FILE
        {
            return Err(DomainError::Corrupt);
        }
        let p = managed(&backup, &entry.path)?;
        if !p.is_file()
            || fs::metadata(&p).map_err(io)?.len() != entry.bytes
            || hash_file(&p)? != entry.sha256
        {
            return Err(DomainError::Corrupt);
        }
    }
    if !seen.contains("vault.json") || format::check(&backup)?.is_none() {
        return Err(DomainError::Corrupt);
    }
    for item in fs::read_dir(&backup).map_err(io)? {
        let item = item.map_err(io)?;
        reject_link(&item.path())?;
        let name = item.file_name();
        if ![
            "materials",
            "originals",
            "vault.json",
            "backup-manifest.json",
        ]
        .iter()
        .any(|allowed| name == *allowed)
        {
            return Err(DomainError::Corrupt);
        }
    }
    // Validate declared completeness: missing/extra backup files are never accepted.
    let mut actual = vec![];
    files(&backup, "materials", &mut actual)?;
    files(&backup, "originals", &mut actual)?;
    actual.push("vault.json".into());
    if actual.into_iter().collect::<HashSet<_>>() != seen {
        return Err(DomainError::Corrupt);
    }
    let dest = new_destination(destination, &backup)?;
    // A partial restore is identifiable and never opened as a normal vault.
    fs::write(dest.join(".restore-incomplete"), b"restore in progress").map_err(io)?;
    for entry in &manifest.entries {
        let copied = copy_verified(
            &managed(&backup, &entry.path)?,
            &managed(&dest, &entry.path)?,
        )?;
        if copied.sha256 != entry.sha256 {
            return Err(DomainError::Corrupt);
        }
    }
    for dir in ["materials", "originals"] {
        fs::create_dir_all(managed(&dest, dir)?).map_err(io)?;
    }
    fs::remove_file(dest.join(".restore-incomplete")).map_err(io)?;
    let vault = Vault::open(&dest)?;
    vault.reindex()?;
    drop(vault);
    Ok(())
}
pub fn migrate_legacy(root: &Path, backup_path: &Path) -> Result<()> {
    reject_link(root)?;
    let root = root.canonicalize().map_err(io)?;
    let _lock = writer_lock(&root)?;
    format::check(&root)?;
    // Keep one writer lock across the verified backup and marker change.
    backup_locked(&root, backup_path, None)?;
    let needs_v2 = crate::diagnostics::doctor(&root)
        .findings
        .iter()
        .any(|finding| finding.code == "task_format_mismatch");
    format::initialize(&root)?;
    if needs_v2 {
        format::mark_task_state_v2(&root)?;
    }
    Ok(())
}
