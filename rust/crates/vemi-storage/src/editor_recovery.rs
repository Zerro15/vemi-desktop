//! Atomic, non-canonical editor drafts kept outside SQLite and FTS.
use crate::vault::{atomic_write, managed, reject_link, source_token};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use vemi_core::{
    error::{DomainError, Result},
    id::Id,
    ports::EditorRecoveryDraft,
};

const DRAFT_LIMIT: u64 = 4 * 1024 * 1024;
const SIDECAR_LIMIT: u64 = 16 * 1024;

fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| DomainError::Storage)?;
    #[cfg(not(unix))]
    let _ = path;
    #[cfg(all(test, unix))]
    tests::record_directory_sync();
    Ok(())
}

fn recovery_directory(root: &Path, id: Id) -> Result<PathBuf> {
    let relative = format!(".vemi/recovery/{id}");
    let mut current = root.to_path_buf();
    for component in Path::new(&relative).components() {
        let std::path::Component::Normal(name) = component else {
            return Err(DomainError::Storage);
        };
        let parent = current.clone();
        current.push(name);
        reject_link(&current)?;
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if !metadata.file_type().is_dir() {
                    return Err(DomainError::Storage);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match fs::create_dir(&current) {
                    Ok(()) => sync_directory(&parent)?,
                    // An external creator may win the race after the existence
                    // check. Sync the parent anyway before acknowledging a save.
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        reject_link(&current)?;
                        if !fs::symlink_metadata(&current)
                            .map_err(|_| DomainError::Storage)?
                            .file_type()
                            .is_dir()
                        {
                            return Err(DomainError::Storage);
                        }
                        sync_directory(&parent)?;
                    }
                    Err(_) => return Err(DomainError::Storage),
                }
            }
            Err(_) => return Err(DomainError::Storage),
        }
        reject_link(&current)?;
    }
    Ok(current)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sidecar {
    format_version: u32,
    material_id: String,
    base_revision: u32,
    base_source_token: String,
    edit_sequence: u32,
    modified_at: DateTime<Utc>,
    body_sha256: String,
}

struct StoredDraft {
    draft: EditorRecoveryDraft,
    body_path: PathBuf,
    sidecar_path: PathBuf,
}

fn valid_token(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn token(sidecar_bytes: &[u8], body: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(sidecar_bytes);
    hasher.update([0]);
    hasher.update(body);
    format!("{:x}", hasher.finalize())
}

fn read_pair(id: Id, sidecar_path: PathBuf) -> Result<Option<StoredDraft>> {
    reject_link(&sidecar_path)?;
    let sidecar_meta = match fs::metadata(&sidecar_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(DomainError::Storage),
    };
    if !sidecar_meta.is_file() || sidecar_meta.len() > SIDECAR_LIMIT {
        return Err(DomainError::Corrupt);
    }
    let sidecar_bytes = fs::read(&sidecar_path).map_err(|_| DomainError::Storage)?;
    let sidecar: Sidecar =
        serde_json::from_slice(&sidecar_bytes).map_err(|_| DomainError::Corrupt)?;
    let body_path = sidecar_path.with_extension("md");
    reject_link(&body_path)?;
    let body_meta = match fs::metadata(&body_path) {
        Ok(meta) => meta,
        // A crash after writing the sidecar but before publishing the body leaves an
        // incomplete generation. The previous complete generation remains available.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(DomainError::Storage),
    };
    if !body_meta.is_file() || body_meta.len() > DRAFT_LIMIT {
        return Err(DomainError::Corrupt);
    }
    let body = fs::read(&body_path).map_err(|_| DomainError::Storage)?;
    if sidecar.format_version != 1
        || sidecar.material_id != id.to_string()
        || sidecar.base_revision == 0
        || !valid_token(&sidecar.base_source_token)
        || sidecar.edit_sequence == 0
        || source_token(&body) != sidecar.body_sha256
    {
        return Err(DomainError::Corrupt);
    }
    let draft_token = token(&sidecar_bytes, &body);
    Ok(Some(StoredDraft {
        draft: EditorRecoveryDraft {
            material_id: id,
            body: String::from_utf8(body).map_err(|_| DomainError::Corrupt)?,
            base_revision: sidecar.base_revision,
            base_source_token: sidecar.base_source_token,
            edit_sequence: sidecar.edit_sequence,
            modified_at: sidecar.modified_at,
            draft_token,
        },
        body_path,
        sidecar_path,
    }))
}

fn read_all(root: &std::path::Path, id: Id) -> Result<Vec<StoredDraft>> {
    let path = managed(root, &format!(".vemi/recovery/{id}"))?;
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(DomainError::Storage),
    };
    let mut drafts = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|_| DomainError::Storage)?;
        reject_link(&entry.path())?;
        if entry.path().extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        if let Some(stored) = read_pair(id, entry.path())? {
            drafts.push(stored);
        }
    }
    drafts.sort_by_key(|stored| stored.draft.edit_sequence);
    Ok(drafts)
}

pub(crate) fn get(root: &std::path::Path, id: Id) -> Result<Option<EditorRecoveryDraft>> {
    Ok(read_all(root, id)?.pop().map(|stored| stored.draft))
}

pub(crate) fn save(
    root: &std::path::Path,
    id: Id,
    base_revision: u32,
    base_source_token: &str,
    edit_sequence: u32,
    body: &str,
) -> Result<EditorRecoveryDraft> {
    if base_revision == 0 || edit_sequence == 0 || !valid_token(base_source_token) {
        return Err(DomainError::Invalid(
            "Неверные данные recovery draft".into(),
        ));
    }
    if body.len() as u64 > DRAFT_LIMIT {
        return Err(DomainError::Invalid("Черновик слишком велик".into()));
    }
    let previous = read_all(root, id)?.pop();
    if let Some(previous) = &previous {
        if edit_sequence < previous.draft.edit_sequence {
            return Err(DomainError::Conflict);
        }
        if edit_sequence == previous.draft.edit_sequence {
            if previous.draft.body == body
                && previous.draft.base_revision == base_revision
                && previous.draft.base_source_token == base_source_token
            {
                return Ok(previous.draft.clone());
            }
            return Err(DomainError::Conflict);
        }
    }

    let directory = recovery_directory(root, id)?;
    let nonce = Id::new();
    let stem = format!("{edit_sequence}-{nonce}");
    let body_path = managed(&directory, &format!("{stem}.md"))?;
    let sidecar_path = managed(&directory, &format!("{stem}.json"))?;
    let body_bytes = body.as_bytes();
    let sidecar = Sidecar {
        format_version: 1,
        material_id: id.to_string(),
        base_revision,
        base_source_token: base_source_token.to_owned(),
        edit_sequence,
        modified_at: Utc::now(),
        body_sha256: source_token(body_bytes),
    };
    let sidecar_bytes = serde_json::to_vec(&sidecar).map_err(|_| DomainError::Storage)?;

    // Publish the identity/checksum first and the immutable Markdown last. A crash
    // between them leaves the previous complete pair readable; a complete body
    // always has a matching sidecar before it can become visible.
    atomic_write(&sidecar_path, &sidecar_bytes)?;
    atomic_write(&body_path, body_bytes)?;
    let stored = read_pair(id, sidecar_path.clone())?.ok_or(DomainError::Corrupt)?;

    // The new full-buffer generation is durable before older snapshots are pruned.
    // A failed cleanup is harmless and leaves recoverable extra files.
    if let Ok(old) = read_all(root, id) {
        for candidate in old {
            if candidate.draft.edit_sequence < edit_sequence {
                let _ = fs::remove_file(candidate.sidecar_path);
                let _ = fs::remove_file(candidate.body_path);
            }
        }
    }
    Ok(stored.draft)
}

pub(crate) fn delete(
    root: &std::path::Path,
    id: Id,
    expected_edit_sequence: u32,
    expected_draft_token: &str,
) -> Result<bool> {
    if !valid_token(expected_draft_token) {
        return Err(DomainError::Invalid("Неверный recovery token".into()));
    }
    let mut generations = read_all(root, id)?;
    let Some(current) = generations.pop() else {
        return Ok(false);
    };
    if current.draft.edit_sequence != expected_edit_sequence
        || current.draft.draft_token != expected_draft_token
    {
        return Ok(false);
    }
    // A successful save can leave older complete pairs if best-effort pruning
    // was interrupted. Remove every superseded pair before the token-matched
    // latest pair; until the latest body is removed, readers still select it.
    for obsolete in generations {
        fs::remove_file(&obsolete.body_path).map_err(|_| DomainError::Storage)?;
        fs::remove_file(&obsolete.sidecar_path).map_err(|_| DomainError::Storage)?;
    }
    fs::remove_file(&current.body_path).map_err(|_| DomainError::Storage)?;
    fs::remove_file(&current.sidecar_path).map_err(|_| DomainError::Storage)?;
    sync_directory(current.sidecar_path.parent().ok_or(DomainError::Storage)?)?;
    Ok(true)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! { static DIRECTORY_SYNCS: Cell<usize> = const { Cell::new(0) }; }

    pub(super) fn record_directory_sync() {
        DIRECTORY_SYNCS.with(|count| count.set(count.get() + 1));
    }

    #[test]
    fn first_recovery_save_syncs_each_new_parent_entry_before_returning() {
        let root = tempfile::tempdir().unwrap();
        DIRECTORY_SYNCS.with(|count| count.set(0));
        let id = Id::new();
        let source = b"canonical source";
        let base_token = source_token(source);

        save(root.path(), id, 1, &base_token, 1, "draft body").unwrap();

        let recovery = root.path().join(".vemi").join("recovery");
        assert!(recovery.join(id.to_string()).is_dir());
        assert_eq!(
            DIRECTORY_SYNCS.with(Cell::get),
            3,
            "root, .vemi, and recovery parent entries must be synced"
        );
        assert_eq!(get(root.path(), id).unwrap().unwrap().body, "draft body");

        // Existing directories need no extra parent sync on later autosaves.
        save(root.path(), id, 1, &base_token, 2, "second draft").unwrap();
        assert_eq!(DIRECTORY_SYNCS.with(Cell::get), 3);
    }
}
