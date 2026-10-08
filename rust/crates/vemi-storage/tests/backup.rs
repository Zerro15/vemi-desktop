use std::fs;
use vemi_core::{
    id::Id,
    model::{ActionKind, Analysis, DerivedAction, Memory, Metadata, Policy},
    ports::{Change, MaterialRepository},
};
use vemi_storage::{
    Vault,
    backup::{backup, restore},
};
#[test]
fn canonical_backup_restore_index_loss_restart_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let source_file = d.path().join("source.pdf");
    fs::write(&source_file, b"%PDF-1.7\noriginal bytes").unwrap();
    let v = Vault::open(&root).unwrap();
    let mut text = v
        .capture_text(
            Metadata {
                title: "Text".into(),
                category: "Research".into(),
                project: "Local".into(),
                tags: vec!["tag".into()],
            },
            "canonical body".into(),
        )
        .unwrap();
    let fixed = text.updated_at;
    text = v
        .change(
            text.id,
            1,
            Change::Analysis(Analysis {
                provider: "fixture".into(),
                summary: "summary".into(),
                suggested_metadata: None,
                entities: vec!["entity".into()],
                relations: vec!["relation".into()],
                suggested_actions: vec![],
            }),
        )
        .unwrap();
    text = v
        .change(
            text.id,
            2,
            Change::Confirm {
                memory: Memory {
                    text: "confirmed memory".into(),
                    metadata: text.metadata.clone(),
                    confirmed_at: fixed,
                },
                actions: vec![DerivedAction {
                    id: Id::new(),
                    material_id: text.id,
                    kind: ActionKind::Task,
                    title: "derived task".into(),
                    status: Default::default(),
                    due: None,
                    start: None,
                    end: None,
                    confidence: 0,
                    evidence: String::new(),
                }],
            },
        )
        .unwrap();
    text = v
        .change(
            text.id,
            3,
            Change::Policy(Policy {
                sync_allowed: true,
                cloud_ai_allowed: false,
            }),
        )
        .unwrap();
    let url = v
        .capture_url(
            Metadata {
                title: "URL".into(),
                ..Default::default()
            },
            "https://example.invalid".into(),
            "user text".into(),
        )
        .unwrap();
    let file = v
        .capture_file(
            Metadata {
                title: "Binary".into(),
                ..Default::default()
            },
            &source_file,
        )
        .unwrap();
    let dead = v
        .capture_text(
            Metadata {
                title: "Deleted".into(),
                ..Default::default()
            },
            "retained tombstone".into(),
        )
        .unwrap();
    let dead = v.soft_delete(dead.id, 1).unwrap();
    drop(v);
    let backup_dir = d.path().join("backup");
    let manifest = backup(&root, &backup_dir).unwrap();
    assert!(
        manifest
            .entries
            .iter()
            .all(|e| !e.path.ends_with("sqlite3"))
    );
    assert!(
        backup(&root, &backup_dir).is_err(),
        "must never overwrite prior backup"
    );
    let restored = d.path().join("restored");
    restore(&backup_dir, &restored).unwrap();
    let conn = rusqlite::Connection::open(restored.join("index.sqlite3")).unwrap();
    for m in [&text, &url, &file, &dead] {
        let snapshot: String = conn
            .query_row(
                "SELECT snapshot FROM materials WHERE id=?1",
                [m.id.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<vemi_core::model::Material>(&snapshot).unwrap(),
            *m
        );
    }
    drop(conn);
    fs::remove_file(restored.join("index.sqlite3")).unwrap();
    let r = Vault::open(&restored).unwrap();
    assert_eq!(r.get(text.id).unwrap(), text);
    assert_eq!(r.get(url.id).unwrap(), url);
    assert_eq!(r.get(file.id).unwrap(), file);
    assert_eq!(r.get(dead.id).unwrap(), dead);
    assert_eq!(
        r.read_original(file.id).unwrap(),
        b"%PDF-1.7\noriginal bytes"
    );
    assert_eq!(fs::read(&source_file).unwrap(), b"%PDF-1.7\noriginal bytes");
    assert_eq!(r.search("confirmed", 10).unwrap().len(), 1);
    assert!(
        r.list(0, 100, false)
            .unwrap()
            .iter()
            .all(|m| m.id != dead.id)
    );
}

#[test]
fn incomplete_corrupt_modified_and_future_backups_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    v.capture_text(
        Metadata {
            title: "safe".into(),
            ..Default::default()
        },
        "body".into(),
    )
    .unwrap();
    drop(v);
    let backup_dir = d.path().join("backup");
    backup(&root, &backup_dir).unwrap();
    let manifest = backup_dir.join("backup-manifest.json");
    let bytes = fs::read(&manifest).unwrap();
    fs::write(&manifest, b"partial").unwrap();
    assert!(restore(&backup_dir, &d.path().join("bad-1")).is_err());
    fs::write(&manifest, &bytes).unwrap();
    let material = fs::read_dir(backup_dir.join("materials"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("source.md");
    fs::write(&material, "tampered").unwrap();
    assert!(restore(&backup_dir, &d.path().join("bad-2")).is_err());
    assert!(
        restore(&backup_dir, &root).is_err(),
        "restore never replaces existing destination"
    );
    assert!(
        restore(&backup_dir, &d.path().join("bad-2")).is_err(),
        "incomplete destination is not overwritten"
    );
}

#[test]
fn migration_of_legacy_format_requires_separate_verified_backup() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    v.capture_text(
        Metadata {
            title: "legacy".into(),
            ..Default::default()
        },
        "body".into(),
    )
    .unwrap();
    drop(v);
    fs::remove_file(root.join("vault.json")).unwrap();
    let saved = d.path().join("backup");
    vemi_storage::backup::migrate_legacy(&root, &saved).unwrap();
    assert!(root.join("vault.json").exists());
    assert!(saved.join("backup-manifest.json").exists());
    fs::write(
        root.join("vault.json"),
        b"{\"formatVersion\":999,\"materialFormatVersion\":1}",
    )
    .unwrap();
    assert!(Vault::open(&root).is_err());
}

#[test]
fn open_vault_can_be_checked_and_backed_up_without_releasing_writer_lock() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    let material = v
        .capture_text(
            Metadata {
                title: "live".into(),
                ..Default::default()
            },
            "active writer backup".into(),
        )
        .unwrap();
    let report = v.diagnose();
    assert!(
        report.healthy(),
        "{:?}",
        report.findings.iter().map(|f| f.code).collect::<Vec<_>>()
    );
    assert!(report.findings.iter().all(|f| f.code != "index_busy"));
    let target = d.path().join("gui-backup");
    let manifest = v.backup(&target).unwrap();
    assert!(
        manifest
            .entries
            .iter()
            .any(|entry| entry.path == format!("materials/{}/source.md", material.id))
    );
    assert!(
        Vault::repair_index(&root).is_err(),
        "the active Vault writer lock remains held"
    );
    let restored = d.path().join("restored");
    restore(&target, &restored).unwrap();
    let copy = Vault::open(&restored).unwrap();
    assert_eq!(copy.get(material.id).unwrap(), material);
    assert!(copy.search("active writer backup", 10).unwrap().len() == 1);
}
