use std::fs;
use vemi_core::model::Metadata;
use vemi_storage::Vault;

fn meta() -> Metadata {
    Metadata {
        title: "Recovery fixture".into(),
        ..Default::default()
    }
}

#[test]
fn missing_entire_material_directory_preserves_last_snapshot() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v.capture_text(meta(), "last known body".into()).unwrap();
    fs::remove_dir_all(d.path().join(format!("materials/{}", m.id))).unwrap();
    assert!(
        v.reindex().is_err(),
        "missing source must not imply deletion"
    );
    let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
    let snapshot: String = conn
        .query_row(
            "SELECT snapshot FROM materials WHERE id=?1",
            [m.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<vemi_core::model::Material>(&snapshot).unwrap(),
        m
    );
}

#[test]
fn damaged_source_matrix_preserves_bytes_and_database() {
    for damage in [
        vec![],
        b"---vemi-json\n{}\n---\ntext".to_vec(),
        vec![0xff, 0xfe],
        vec![b'x'; 4 * 1024 * 1024 + 1],
    ] {
        let d = tempfile::tempdir().unwrap();
        let v = Vault::open(d.path()).unwrap();
        let m = v.capture_text(meta(), "keep".into()).unwrap();
        let p = d.path().join(format!("materials/{}/source.md", m.id));
        fs::write(&p, &damage).unwrap();
        assert!(v.reindex().is_err());
        assert_eq!(fs::read(&p).unwrap(), damage);
        let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM materials", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }
}

#[test]
fn missing_materials_root_does_not_get_recreated_or_erase_index() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    v.capture_text(meta(), "keep".into()).unwrap();
    drop(v);
    fs::rename(d.path().join("materials"), d.path().join("saved-materials")).unwrap();
    assert!(Vault::open(d.path()).is_err());
    assert!(!d.path().join("materials").exists());
}

#[test]
fn duplicate_uuid_directory_never_overwrites_canonical_source() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v.capture_text(meta(), "keep".into()).unwrap();
    let p = d.path().join(format!("materials/{}/source.md", m.id));
    let other = d
        .path()
        .join(format!("materials/{}", vemi_core::id::Id::new()));
    fs::create_dir(&other).unwrap();
    fs::copy(&p, other.join("source.md")).unwrap();
    assert!(v.reindex().is_err());
    assert!(fs::read_to_string(p).unwrap().ends_with("keep"));
}

#[test]
fn stale_temp_and_extra_files_are_preserved() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v.capture_text(meta(), "keep".into()).unwrap();
    let dir = d.path().join(format!("materials/{}", m.id));
    fs::write(dir.join(".tmp-residue"), "partial write").unwrap();
    fs::write(dir.join("unknown-user-file.txt"), "unknown").unwrap();
    v.reindex().unwrap();
    assert_eq!(v.get(m.id).unwrap(), m);
    assert_eq!(
        fs::read_to_string(dir.join("unknown-user-file.txt")).unwrap(),
        "unknown"
    );
}

#[test]
fn modified_original_hash_is_detected_without_deleting_either_file() {
    let d = tempfile::tempdir().unwrap();
    let input = tempfile::tempdir().unwrap();
    let p = input.path().join("original.bin");
    fs::write(&p, b"before").unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v.capture_file(meta(), &p).unwrap();
    let copy = d.path().join(m.original_ref.as_ref().unwrap());
    fs::write(&copy, b"edited").unwrap();
    assert!(v.read_original(m.id).is_err());
    assert_eq!(fs::read(&copy).unwrap(), b"edited");
    assert_eq!(fs::read(&p).unwrap(), b"before");
}

#[test]
fn fts_loss_is_rebuildable_and_sql_query_is_literal() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    v.capture_text(meta(), "needle".into()).unwrap();
    let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
    conn.execute("DELETE FROM material_fts", []).unwrap();
    v.reindex().unwrap();
    assert_eq!(v.search("needle", 10).unwrap().len(), 1);
    for query in ["OR", "\"", "*", "NEAR(foo)", "';DROP TABLE materials;--"] {
        assert!(v.search(query, 10).is_ok());
    }
}

#[test]
fn parallel_capture_and_stale_update_are_serialized() {
    let d = tempfile::tempdir().unwrap();
    let v = std::sync::Arc::new(Vault::open(d.path()).unwrap());
    let mut threads = vec![];
    for _ in 0..2 {
        let v = v.clone();
        threads.push(std::thread::spawn(move || {
            v.capture_text(meta(), "body".into()).unwrap()
        }));
    }
    let materials: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_ne!(materials[0].id, materials[1].id);
    let m = &materials[0];
    let mut threads = vec![];
    for _ in 0..2 {
        let v = v.clone();
        let id = m.id;
        threads.push(std::thread::spawn(move || v.update_metadata(id, 1, meta())));
    }
    assert_eq!(
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(Result::is_ok)
            .count(),
        1
    );
}

#[cfg(windows)]
#[test]
fn windows_open_file_replace_failure_keeps_previous_source() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v.capture_text(meta(), "keep".into()).unwrap();
    let p = d.path().join(format!("materials/{}/source.md", m.id));
    let before = fs::read(&p).unwrap();
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&p)
        .unwrap();
    assert!(v.update_metadata(m.id, 1, meta()).is_err());
    assert_eq!(fs::read(&p).unwrap(), before);
    drop(handle);
    v.update_metadata(m.id, 1, meta()).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_readonly_source_never_gets_destroyed_on_failed_replace() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v.capture_text(meta(), "keep".into()).unwrap();
    let p = d.path().join(format!("materials/{}/source.md", m.id));
    let original_permissions = fs::metadata(&p).unwrap().permissions();
    let mut permissions = original_permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&p, permissions.clone()).unwrap();
    assert!(v.update_metadata(m.id, 1, meta()).is_err());
    assert!(fs::read_to_string(&p).unwrap().ends_with("keep"));
    fs::set_permissions(p, original_permissions).unwrap();
}
