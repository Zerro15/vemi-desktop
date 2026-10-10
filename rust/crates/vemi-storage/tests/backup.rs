use std::fs;
use vemi_core::{
    id::Id,
    model::{ActionKind, Analysis, DerivedAction, Memory, Metadata, Policy, TaskStatus},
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
fn completed_task_survives_backup_restore_doctor_and_fts_rebuild() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    let created = v
        .create_task(
            "Отчётность".into(),
            Some(chrono::NaiveDate::from_ymd_opt(2026, 10, 10).unwrap()),
        )
        .unwrap();
    let due = chrono::NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
    let done = v
        .change(
            created.id,
            created.revision,
            Change::TaskUpdate {
                action_id: created.actions[0].id,
                status: Some(TaskStatus::Done),
                due: Some(Some(due)),
            },
        )
        .unwrap();
    let source = format!("materials/{}/source.md", created.id);
    let original = fs::read(root.join(&source)).unwrap();
    assert_eq!(v.search("отчет", 10).unwrap()[0].id, created.id);
    assert!(v.diagnose().healthy());
    drop(v);

    let backup_dir = d.path().join("backup");
    backup(&root, &backup_dir).unwrap();
    let restored = d.path().join("restored");
    restore(&backup_dir, &restored).unwrap();
    let r = Vault::open(&restored).unwrap();
    assert_eq!(r.get(created.id).unwrap(), done);
    let task_list = r.list_tasks().unwrap();
    assert_eq!(task_list.len(), 1);
    assert_eq!(task_list[0].id, done.id);
    assert_eq!(task_list[0].revision, done.revision);
    assert_eq!(task_list[0].title, done.metadata.title);
    assert_eq!(task_list[0].project, done.metadata.project);
    assert_eq!(task_list[0].tags, done.metadata.tags);
    assert_eq!(task_list[0].tasks, vec![done.actions[0].clone()]);
    assert_eq!(r.search("отчет", 10).unwrap()[0].id, created.id);
    assert!(r.diagnose().healthy());
    assert_eq!(fs::read(restored.join(&source)).unwrap(), original);
    drop(r);

    fs::remove_file(restored.join("index.sqlite3")).unwrap();
    let rebuilt = Vault::open(&restored).unwrap();
    assert_eq!(rebuilt.get(created.id).unwrap(), done);
    assert_eq!(rebuilt.search("отчет", 10).unwrap()[0].id, created.id);
    assert!(rebuilt.diagnose().healthy());
    assert_eq!(fs::read(restored.join(source)).unwrap(), original);
}

#[test]
fn legacy_vault_requires_verified_migration_before_completing_task() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    let task = v.create_task("Старый Vault".into(), None).unwrap();
    let source = root.join(format!("materials/{}/source.md", task.id));
    drop(v);
    fs::remove_file(root.join("vault.json")).unwrap();
    let original = fs::read(&source).unwrap();

    let legacy = Vault::open(&root).unwrap();
    assert!(
        legacy
            .change(
                task.id,
                task.revision,
                Change::TaskUpdate {
                    action_id: task.actions[0].id,
                    status: Some(TaskStatus::Done),
                    due: None,
                },
            )
            .is_err()
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(legacy.get(task.id).unwrap(), task);
    drop(legacy);

    let verified_backup = d.path().join("legacy-backup");
    vemi_storage::backup::migrate_legacy(&root, &verified_backup).unwrap();
    assert!(verified_backup.join("backup-manifest.json").exists());
    let migrated = Vault::open(&root).unwrap();
    let done = migrated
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
    assert!(
        fs::read_to_string(root.join("vault.json"))
            .unwrap()
            .contains("\"materialFormatVersion\": 2")
    );
    drop(migrated);
    assert_eq!(Vault::open(&root).unwrap().get(task.id).unwrap(), done);
}

#[test]
fn reconciliation_upgrades_stale_v1_marker_for_completed_task_without_changing_source() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    let task = v.create_task("Отчётность".into(), None).unwrap();
    let done = v
        .change(
            task.id,
            task.revision,
            Change::TaskUpdate {
                action_id: task.actions[0].id,
                status: Some(TaskStatus::Done),
                due: Some(Some(chrono::NaiveDate::from_ymd_opt(2026, 10, 12).unwrap())),
            },
        )
        .unwrap();
    let source = root.join(format!("materials/{}/source.md", task.id));
    let original = fs::read(&source).unwrap();
    drop(v);
    fs::write(
        root.join("vault.json"),
        b"{\"formatVersion\":1,\"materialFormatVersion\":1}\n",
    )
    .unwrap();
    assert!(
        vemi_storage::diagnostics::doctor(&root)
            .findings
            .iter()
            .any(|f| f.code == "task_format_mismatch")
    );

    let reopened = Vault::open(&root).unwrap();
    assert_eq!(reopened.get(task.id).unwrap(), done);
    let task_list = reopened.list_tasks().unwrap();
    assert_eq!(task_list.len(), 1);
    assert_eq!(task_list[0].id, done.id);
    assert_eq!(task_list[0].revision, done.revision);
    assert_eq!(task_list[0].tasks, vec![done.actions[0].clone()]);
    assert_eq!(reopened.search("отчет", 10).unwrap()[0].id, task.id);
    assert!(reopened.diagnose().healthy());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(
        fs::read_to_string(root.join("vault.json"))
            .unwrap()
            .contains("\"materialFormatVersion\": 2")
    );
}

#[test]
fn missing_marker_with_completed_task_requires_backup_migration() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    let task = v.create_task("Сохранённая задача".into(), None).unwrap();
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
    let source = format!("materials/{}/source.md", task.id);
    let original = fs::read(root.join(&source)).unwrap();
    drop(v);
    fs::remove_file(root.join("vault.json")).unwrap();
    assert!(
        vemi_storage::diagnostics::doctor(&root)
            .findings
            .iter()
            .any(|f| f.code == "task_format_mismatch")
    );
    assert!(Vault::open(&root).is_err());
    assert_eq!(fs::read(root.join(&source)).unwrap(), original);

    let saved = d.path().join("verified-backup");
    vemi_storage::backup::migrate_legacy(&root, &saved).unwrap();
    for marker in [root.join("vault.json"), saved.join("vault.json")] {
        assert!(
            fs::read_to_string(marker)
                .unwrap()
                .contains("\"materialFormatVersion\": 2")
        );
    }
    let restored = d.path().join("restored");
    restore(&saved, &restored).unwrap();
    assert_eq!(Vault::open(&restored).unwrap().get(task.id).unwrap(), done);
    assert_eq!(fs::read(root.join(&source)).unwrap(), original);
    assert_eq!(fs::read(restored.join(source)).unwrap(), original);
}

#[test]
fn suggested_done_task_also_requires_v2_marker() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    let captured = v
        .capture_text(
            Metadata {
                title: "Предложение".into(),
                ..Default::default()
            },
            "Текст".into(),
        )
        .unwrap();
    let updated = v
        .mutate(captured.id, captured.revision, "analysis", |m| {
            m.analysis.suggested_actions.push(DerivedAction {
                id: Id::new(),
                material_id: m.id,
                kind: ActionKind::Task,
                title: "Предложенная задача".into(),
                status: TaskStatus::Done,
                due: None,
                start: None,
                end: None,
                confidence: 75,
                evidence: String::new(),
            });
            Ok(())
        })
        .unwrap();
    let source = root.join(format!("materials/{}/source.md", captured.id));
    let original = fs::read(&source).unwrap();
    drop(v);
    fs::write(
        root.join("vault.json"),
        b"{\"formatVersion\":1,\"materialFormatVersion\":1}\n",
    )
    .unwrap();

    let reopened = Vault::open(&root).unwrap();
    assert_eq!(reopened.get(captured.id).unwrap(), updated);
    assert_eq!(fs::read(source).unwrap(), original);
    assert!(
        fs::read_to_string(root.join("vault.json"))
            .unwrap()
            .contains("\"materialFormatVersion\": 2")
    );
}

#[test]
fn malformed_neighbor_prevents_partial_marker_upgrade() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("vault");
    let v = Vault::open(&root).unwrap();
    let task = v.create_task("Задача".into(), None).unwrap();
    v.change(
        task.id,
        task.revision,
        Change::TaskUpdate {
            action_id: task.actions[0].id,
            status: Some(TaskStatus::Done),
            due: None,
        },
    )
    .unwrap();
    let neighbor = v
        .capture_text(
            Metadata {
                title: "Сосед".into(),
                ..Default::default()
            },
            "Текст".into(),
        )
        .unwrap();
    let task_source = root.join(format!("materials/{}/source.md", task.id));
    let original = fs::read(&task_source).unwrap();
    drop(v);
    fs::write(
        root.join(format!("materials/{}/source.md", neighbor.id)),
        b"broken source",
    )
    .unwrap();
    let marker = root.join("vault.json");
    let v1 = b"{\"formatVersion\":1,\"materialFormatVersion\":1}\n";
    fs::write(&marker, v1).unwrap();

    assert!(Vault::open(&root).is_err());
    assert_eq!(fs::read(&marker).unwrap(), v1);
    assert_eq!(fs::read(task_source).unwrap(), original);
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
