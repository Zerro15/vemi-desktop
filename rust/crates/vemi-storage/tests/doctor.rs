use std::fs;
use vemi_core::model::Metadata;
use vemi_storage::{Vault, diagnostics::doctor};

fn fixture() -> (tempfile::TempDir, vemi_core::model::Material) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v
        .capture_text(
            Metadata {
                title: "fixture".into(),
                ..Default::default()
            },
            "canonical needle".into(),
        )
        .unwrap();
    drop(v);
    (d, m)
}
#[test]
fn doctor_is_read_only_even_with_active_writer() {
    let (d, m) = fixture();
    let v = Vault::open(d.path()).unwrap();
    let source = d.path().join(format!("materials/{}/source.md", m.id));
    let before = fs::read(&source).unwrap();
    let db_before = fs::read(d.path().join("index.sqlite3")).unwrap();
    let count = fs::read_dir(d.path()).unwrap().count();
    let report = doctor(d.path());
    assert!(report.healthy());
    assert_eq!(before, fs::read(source).unwrap());
    assert_eq!(db_before, fs::read(d.path().join("index.sqlite3")).unwrap());
    assert_eq!(count, fs::read_dir(d.path()).unwrap().count());
    assert!(Vault::repair_index(d.path()).is_err());
    drop(v);
}

#[test]
fn live_doctor_checks_active_wal_without_checkpointing_or_writing() {
    let (d, material) = fixture();
    let vault = Vault::open(d.path()).unwrap();
    let source = d
        .path()
        .join(format!("materials/{}/source.md", material.id));
    let source_before = fs::read(&source).unwrap();
    let db_before = fs::read(d.path().join("index.sqlite3")).unwrap();
    let report = vault.diagnose();
    assert!(
        report.healthy(),
        "{:?}",
        report.findings.iter().map(|f| f.code).collect::<Vec<_>>()
    );
    assert!(report.findings.iter().all(|f| f.code != "index_busy"));
    assert_eq!(source_before, fs::read(&source).unwrap());
    assert_eq!(db_before, fs::read(d.path().join("index.sqlite3")).unwrap());
    let marker = d
        .path()
        .join(format!("materials/{}/check.tmp", material.id));
    fs::write(&marker, "synthetic marker").unwrap();
    let report = vault.diagnose();
    assert!(report.healthy());
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == "extra_source_file")
    );
    assert_eq!(fs::read(&marker).unwrap(), b"synthetic marker");
    assert_eq!(source_before, fs::read(source).unwrap());
    fs::remove_file(marker).unwrap();
    assert!(
        vault
            .diagnose()
            .findings
            .iter()
            .all(|f| f.code == "healthy")
    );
}
#[test]
fn doctor_marks_unknown_incomplete_capture_quarantined_and_preserves_it() {
    let (d, _) = fixture();
    let partial = d
        .path()
        .join(format!("materials/{}", vemi_core::id::Id::new()));
    fs::create_dir(&partial).unwrap();
    fs::write(partial.join("source.md.tmp"), "partial bytes").unwrap();
    let report = doctor(d.path());
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == "incomplete_capture")
    );
    assert!(
        report
            .states
            .iter()
            .any(|(_, state)| *state == "Quarantined")
    );
    assert!(Vault::repair_index(d.path()).is_ok());
    assert_eq!(
        fs::read_to_string(partial.join("source.md.tmp")).unwrap(),
        "partial bytes"
    );
}
#[test]
fn corrupt_empty_missing_database_can_be_explicitly_rebuilt_with_original_preserved() {
    for content in [Some(b"not sqlite".as_slice()), Some(b"".as_slice()), None] {
        let (d, m) = fixture();
        let db = d.path().join("index.sqlite3");
        if let Some(bytes) = content {
            fs::write(&db, bytes).unwrap();
        } else {
            fs::remove_file(&db).unwrap();
        }
        assert!(!doctor(d.path()).healthy());
        Vault::repair_index(d.path()).unwrap();
        assert_eq!(Vault::open(d.path()).unwrap().get(m.id).unwrap(), m);
        assert!(doctor(d.path()).healthy());
        if let Some(bytes) = content {
            let backup = fs::read_dir(d.path().join(".recovery"))
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path()
                .join("index.sqlite3");
            assert_eq!(fs::read(backup).unwrap(), bytes);
        }
    }
}
#[test]
fn repair_refuses_missing_known_source_and_ambiguous_markdown() {
    let (d, m) = fixture();
    let dir = d.path().join(format!("materials/{}", m.id));
    fs::rename(&dir, d.path().join("held-source")).unwrap();
    assert!(
        doctor(d.path())
            .findings
            .iter()
            .any(|f| f.code == "missing_known_source")
    );
    let db_before = fs::read(d.path().join("index.sqlite3")).unwrap();
    assert!(Vault::repair_index(d.path()).is_err());
    assert_eq!(db_before, fs::read(d.path().join("index.sqlite3")).unwrap());
    fs::rename(d.path().join("held-source"), &dir).unwrap();
    fs::write(dir.join("source.md"), "ambiguous").unwrap();
    assert!(Vault::repair_index(d.path()).is_err());
    assert_eq!(
        fs::read_to_string(dir.join("source.md")).unwrap(),
        "ambiguous"
    );
}
#[test]
fn future_schema_is_not_repaired_or_migrated() {
    let (d, _) = fixture();
    let path = d.path().join("index.sqlite3");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA user_version=99; PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    drop(conn);
    let before = fs::read(&path).unwrap();
    assert!(!doctor(d.path()).repairable());
    assert!(Vault::repair_index(d.path()).is_err());
    assert!(Vault::open(d.path()).is_err());
    assert_eq!(before, fs::read(path).unwrap());
}
#[test]
fn doctor_detects_fts_and_snapshot_loss_and_orphan_files() {
    let (d, _) = fixture();
    let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
    conn.execute_batch(
        "DELETE FROM material_fts; DELETE FROM materials; PRAGMA wal_checkpoint(TRUNCATE)",
    )
    .unwrap();
    drop(conn);
    let orphan = d.path().join("originals/orphan");
    fs::create_dir(&orphan).unwrap();
    fs::write(orphan.join("user.bin"), "retain").unwrap();
    let report = doctor(d.path());
    for code in ["fts_mismatch", "index_mismatch", "orphan_original"] {
        assert!(report.findings.iter().any(|f| f.code == code), "{code}");
    }
    Vault::repair_index(d.path()).unwrap();
    assert!(doctor(d.path()).healthy());
    assert_eq!(
        fs::read_to_string(orphan.join("user.bin")).unwrap(),
        "retain"
    );
}

#[test]
fn doctor_detects_stale_fts_content_even_when_rows_are_present() {
    let (d, m) = fixture();
    let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
    conn.execute(
        "UPDATE material_fts SET body='stale cache' WHERE material_id=?1",
        [m.id.to_string()],
    )
    .unwrap();
    drop(conn);
    assert!(
        doctor(d.path())
            .findings
            .iter()
            .any(|f| f.code == "fts_mismatch")
    );
    Vault::repair_index(d.path()).unwrap();
    assert!(doctor(d.path()).healthy());
}
