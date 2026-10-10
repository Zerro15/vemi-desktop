use std::fs;
use tempfile::TempDir;
use vemi_core::{
    error::DomainError,
    model::{
        ActionKind, DerivedAction, MaterialKind, Memory, Metadata, PdfTextStatus, Policy,
        TaskStatus,
    },
};
use vemi_storage::Vault;
#[cfg(windows)]
#[test]
fn windows_junction_rejected() {
    let d = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let junction = d.path().join("materials");
    let result = std::process::Command::new("cmd.exe")
        .args(["/C", "mklink", "/J"])
        .arg(&junction)
        .arg(outside.path())
        .output()
        .unwrap();
    assert!(result.status.success(), "junction fixture creation failed");
    assert!(Vault::open(d.path()).is_err());
    // remove_dir removes the junction itself, not the target tree.
    fs::remove_dir(&junction).unwrap();
    assert!(outside.path().exists());
}
fn meta(title: &str) -> Metadata {
    Metadata {
        title: title.into(),
        ..Default::default()
    }
}
fn vault() -> (TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}
fn source(d: &TempDir, id: impl std::fmt::Display) -> std::path::PathBuf {
    d.path().join(format!("materials/{id}/source.md"))
}

fn edit_source_header(
    d: &TempDir,
    id: impl std::fmt::Display,
    edit: impl FnOnce(&mut serde_json::Value),
) {
    let path = source(d, id);
    let document = fs::read_to_string(&path).unwrap();
    let header = document
        .strip_prefix("---vemi-json\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap()
        .0;
    let body = document.split_once("\n---\n").unwrap().1;
    let mut value: serde_json::Value = serde_json::from_str(header).unwrap();
    edit(&mut value);
    fs::write(
        path,
        format!(
            "---vemi-json\n{}\n---\n{body}",
            serde_json::to_string_pretty(&value).unwrap()
        ),
    )
    .unwrap();
}

fn pdf_with_content(content: &str) -> Vec<u8> {
    pdf_with_stream(&format!("BT /F1 12 Tf 72 720 Td ({content}) Tj ET"))
}

fn pdf_with_stream(stream: &str) -> Vec<u8> {
    use std::io::Write;
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}\nendstream", stream.len(), stream),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        write!(pdf, "{} 0 obj\n{}\nendobj\n", index + 1, object).unwrap();
    }
    let xref = pdf.len();
    write!(pdf, "xref\n0 {}\n0000000000 65535 f \n", offsets.len()).unwrap();
    for offset in offsets.iter().skip(1) {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        offsets.len()
    )
    .unwrap();
    pdf
}

fn encrypted_pdf(bytes: &[u8]) -> Vec<u8> {
    let mut document = lopdf::Document::load_mem(bytes).unwrap();
    let file_id = lopdf::Object::String(vec![0; 16], lopdf::StringFormat::Hexadecimal);
    document
        .trailer
        .set("ID", lopdf::Object::Array(vec![file_id.clone(), file_id]));
    let encryption = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V1 {
        document: &document,
        owner_password: "owner",
        user_password: "locked",
        permissions: lopdf::Permissions::COPYABLE | lopdf::Permissions::PRINTABLE,
    })
    .unwrap();
    document.encrypt(&encryption).unwrap();
    let mut encrypted = Vec::new();
    document.save_to(&mut encrypted).unwrap();
    encrypted
}

#[test]
fn text_persists_restart_with_markdown_truth() {
    let (d, v) = vault();
    let m = v
        .capture_text(meta("Alpha"), "offline persistence".into())
        .unwrap();
    let path = source(&d, m.id);
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .ends_with("offline persistence")
    );
    drop(v);
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(v.get(m.id).unwrap(), m);
    assert_eq!(v.search("persistence", 10).unwrap().len(), 1);
}
#[test]
fn metadata_search_and_quoted_sql_inputs() {
    let (_dir, v) = vault();
    let mut metadata = meta("'; DROP TABLE materials; --");
    metadata.tags = vec!["alpha".into()];
    v.capture_text(metadata, "risks".into()).unwrap();
    assert_eq!(v.search("alpha", 10).unwrap().len(), 1);
    assert_eq!(v.list(0, 10, false).unwrap().len(), 1);
    assert!(v.search("\" OR 1=1 --", 10).is_ok());
}
#[test]
fn update_revision_conflict() {
    let (_dir, v) = vault();
    let m = v.capture_text(meta("Before"), "text".into()).unwrap();
    let changed = v.update_metadata(m.id, m.revision, meta("After")).unwrap();
    assert_eq!(changed.revision, 2);
    assert!(matches!(
        v.update_metadata(m.id, 1, meta("Lost update")),
        Err(DomainError::Conflict)
    ));
}
#[test]
fn confirm_memory_persists() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Memory"), "source".into()).unwrap();
    let m = v
        .mutate(m.id, 1, "confirm", |m| {
            m.confirmed = Some(Memory {
                text: "user correction".into(),
                metadata: m.metadata.clone(),
                confirmed_at: chrono::Utc::now(),
            });
            Ok(())
        })
        .unwrap();
    assert_eq!(v.list(0, 10, true).unwrap().len(), 1);
    drop(v);
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(
        v.get(m.id).unwrap().confirmed.unwrap().text,
        "user correction"
    );
}
#[test]
fn task_state_and_due_roundtrip_restart_and_rebuild_without_changing_other_actions() {
    let (d, v) = vault();
    let m = v
        .capture_text(meta("Task source"), "call home".into())
        .unwrap();
    let task_id = vemi_core::id::Id::new();
    let event_id = vemi_core::id::Id::new();
    let note_id = vemi_core::id::Id::new();
    let confirmed = v
        .mutate(m.id, m.revision, "confirm", |m| {
            m.confirmed = Some(Memory {
                text: m.body.clone(),
                metadata: m.metadata.clone(),
                confirmed_at: chrono::Utc::now(),
            });
            m.actions = vec![
                DerivedAction {
                    id: task_id,
                    material_id: m.id,
                    kind: ActionKind::Task,
                    title: "Call home".into(),
                    status: TaskStatus::Open,
                    due: None,
                    start: None,
                    end: None,
                    confidence: 90,
                    evidence: "call home tomorrow".into(),
                },
                DerivedAction {
                    id: event_id,
                    material_id: m.id,
                    kind: ActionKind::Event,
                    title: "Meeting".into(),
                    status: TaskStatus::Open,
                    due: None,
                    start: Some(chrono::Utc::now()),
                    end: None,
                    confidence: 70,
                    evidence: "meeting".into(),
                },
                DerivedAction {
                    id: note_id,
                    material_id: m.id,
                    kind: ActionKind::Note,
                    title: "Idea".into(),
                    status: TaskStatus::Open,
                    due: None,
                    start: None,
                    end: None,
                    confidence: 80,
                    evidence: "idea".into(),
                },
            ];
            Ok(())
        })
        .unwrap();
    assert_eq!(confirmed.actions[0].status, TaskStatus::Open);
    let old_source = fs::read_to_string(source(&d, m.id)).unwrap();
    assert!(
        !old_source.contains("\"status\""),
        "open state remains implicit and backward-readable"
    );
    let legacy_action: DerivedAction = serde_json::from_str(&format!(
        "{{\"id\":\"{task_id}\",\"materialId\":\"{}\",\"kind\":\"task\",\"title\":\"Legacy\"}}",
        m.id
    ))
    .unwrap();
    assert_eq!(legacy_action.status, TaskStatus::Open);

    let due = chrono::NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
    let changed = v
        .mutate(m.id, confirmed.revision, "task_update", |m| {
            let task = m.actions.iter_mut().find(|a| a.id == task_id).unwrap();
            task.due = Some(due);
            task.status = TaskStatus::Done;
            Ok(())
        })
        .unwrap();
    assert!(matches!(
        v.mutate(m.id, confirmed.revision, "task_update", |_| Ok(())),
        Err(DomainError::Conflict)
    ));
    let event_before = changed
        .actions
        .iter()
        .find(|a| a.id == event_id)
        .unwrap()
        .clone();
    let note_before = changed
        .actions
        .iter()
        .find(|a| a.id == note_id)
        .unwrap()
        .clone();
    assert_eq!(changed.actions[0].confidence, 90);
    assert_eq!(changed.actions[0].evidence, "call home tomorrow");
    assert!(
        fs::read_to_string(d.path().join("vault.json"))
            .unwrap()
            .contains("\"materialFormatVersion\": 2")
    );
    let tasks = v.list_tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, m.id);
    assert_eq!(tasks[0].revision, changed.revision);
    assert_eq!(tasks[0].title, "Task source");
    assert_eq!(tasks[0].project, changed.metadata.project);
    assert_eq!(tasks[0].tags, changed.metadata.tags);
    assert_eq!(tasks[0].tasks.len(), 1);
    assert_eq!(tasks[0].tasks[0].id, task_id);
    assert_eq!(tasks[0].tasks[0].status, TaskStatus::Done);
    assert_eq!(tasks[0].tasks[0].due, Some(due));
    drop(v);
    fs::remove_file(d.path().join("index.sqlite3")).unwrap();

    let v = Vault::open(d.path()).unwrap();
    let persisted = v.get(m.id).unwrap();
    assert_eq!(persisted.actions[0].due, Some(due));
    assert_eq!(persisted.actions[0].status, TaskStatus::Done);
    assert_eq!(
        persisted.actions.iter().find(|a| a.id == event_id).unwrap(),
        &event_before
    );
    assert_eq!(
        persisted.actions.iter().find(|a| a.id == note_id).unwrap(),
        &note_before
    );
    let reopened = v
        .mutate(m.id, persisted.revision, "task_update", |m| {
            let task = m.actions.iter_mut().find(|a| a.id == task_id).unwrap();
            task.status = TaskStatus::Open;
            Ok(())
        })
        .unwrap();
    drop(v);
    let v = Vault::open(d.path()).unwrap();
    let rebuilt = v.get(m.id).unwrap();
    assert_eq!(rebuilt.actions[0].status, TaskStatus::Open);
    assert_eq!(rebuilt.actions[0].due, Some(due));
    assert_eq!(rebuilt.confirmed.unwrap().text, "call home");
    assert_eq!(reopened.actions[0].status, TaskStatus::Open);
}
#[test]
fn list_tasks_filters_large_vault_with_many_materials_without_tasks() {
    let (_d, v) = vault();
    let mut no_task_ids = Vec::new();
    for index in 0..256 {
        no_task_ids.push(
            v.capture_text(
                meta(&format!("No task {index}")),
                "large source payload ".repeat(512),
            )
            .unwrap()
            .id,
        );
    }
    let older_task = v.create_task("Older task".into(), None).unwrap();
    let newer_task = v.create_task("Newer task".into(), None).unwrap();

    // Exercise a Vault where text payloads dwarf the small task projection.
    // Source files stay below DOCUMENT_LIMIT while the full-vault payload is >8 MiB.
    for id in no_task_ids {
        fs::write(source(&_d, id), {
            let path = source(&_d, id);
            let doc = fs::read_to_string(path).unwrap();
            format!("{doc}{}", "body ".repeat(6_400))
        })
        .unwrap();
    }
    let input = tempfile::tempdir().unwrap();
    let pdf_path = input.path().join("large-extraction.pdf");
    fs::write(&pdf_path, pdf_with_content("pdf extraction fixture")).unwrap();
    for index in 0..16 {
        let pdf = v
            .capture_file(meta(&format!("Large extracted text {index}")), &pdf_path)
            .unwrap();
        assert_eq!(pdf.pdf_text_status, PdfTextStatus::Extracted);
        edit_source_header(&_d, pdf.id, |header| {
            header["extractedText"] = serde_json::Value::String("extracted ".repeat(12_000));
        });
        fs::write(source(&_d, pdf.id), {
            let path = source(&_d, pdf.id);
            let doc = fs::read_to_string(path).unwrap();
            format!("{doc}{}", "pdf body ".repeat(12_000))
        })
        .unwrap();
    }

    let tasks = v.list_tasks().unwrap();
    assert_eq!(
        tasks.iter().map(|material| material.id).collect::<Vec<_>>(),
        vec![newer_task.id, older_task.id]
    );
    assert!(tasks.iter().all(|material| {
        material
            .tasks
            .iter()
            .all(|action| action.kind == ActionKind::Task)
    }));
    let repeated = v.list_tasks().unwrap();
    assert_eq!(
        repeated, tasks,
        "repeated task projection must not duplicate rows"
    );
}

#[test]
fn list_tasks_reconciles_external_edits_and_refuses_missing_known_source() {
    let (d, v) = vault();
    let task = v.create_task("Before external edit".into(), None).unwrap();
    let action_id = task.actions[0].id;
    edit_source_header(&d, task.id, |header| {
        header["metadata"]["title"] = "After external edit".into();
        header["metadata"]["project"] = "External".into();
        header["metadata"]["tags"] = serde_json::json!(["edited", "task"]);
        header["actions"][0]["due"] = "2026-10-11".into();
        header["actions"][0]["status"] = "done".into();
    });

    let summaries = v.list_tasks().unwrap();
    assert_eq!(summaries.len(), 1);
    let summary = &summaries[0];
    assert_eq!(summary.title, "After external edit");
    assert_eq!(summary.project, "External");
    assert_eq!(summary.tags, vec!["edited".to_string(), "task".to_string()]);
    assert!(summary.revision > task.revision);
    assert_eq!(summary.tasks.len(), 1);
    assert_eq!(summary.tasks[0].id, action_id);
    assert_eq!(summary.tasks[0].status, TaskStatus::Done);
    assert_eq!(summary.tasks[0].due.unwrap().to_string(), "2026-10-11");

    fs::remove_file(source(&d, task.id)).unwrap();
    assert!(matches!(v.list_tasks(), Err(DomainError::Corrupt)));
}
#[test]
fn soft_delete_retains_sources_and_hides_search() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Delete"), "needle".into()).unwrap();
    v.soft_delete(m.id, 1).unwrap();
    assert!(source(&d, m.id).exists());
    assert!(v.get(m.id).unwrap().deleted_at.is_some());
    assert!(v.list(0, 10, false).unwrap().is_empty());
    assert!(v.search("needle", 10).unwrap().is_empty());
    drop(v);
    assert!(
        Vault::open(d.path())
            .unwrap()
            .get(m.id)
            .unwrap()
            .deleted_at
            .is_some()
    );
}
#[test]
fn file_import_copy_collision_safe_and_persists() {
    let (d, v) = vault();
    let original = tempfile::tempdir().unwrap();
    let p = original.path().join("example.pdf");
    fs::write(&p, b"%PDF-1.7\nsmall fixture").unwrap();
    let a = v.capture_file(meta("PDF"), &p).unwrap();
    let b = v.capture_file(meta("PDF again"), &p).unwrap();
    assert_eq!(a.kind, MaterialKind::Pdf);
    assert_ne!(a.original_ref, b.original_ref);
    assert!(p.exists());
    assert_eq!(fs::read(&p).unwrap(), v.read_original(a.id).unwrap());
    drop(v);
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(v.read_original(a.id).unwrap(), b"%PDF-1.7\nsmall fixture");
    assert!(d.path().join(a.original_ref.unwrap()).is_file());
}

#[test]
fn text_pdf_is_searchable_after_restart_and_original_is_unchanged() {
    let (d, v) = vault();
    let original_dir = tempfile::tempdir().unwrap();
    let path = original_dir.path().join("searchable.pdf");
    let bytes = pdf_with_content("VemiUniquePdfNeedle");
    fs::write(&path, &bytes).unwrap();

    let material = v.capture_file(meta("Searchable PDF"), &path).unwrap();
    assert_eq!(material.kind, MaterialKind::Pdf);
    assert_eq!(material.pdf_text_status, PdfTextStatus::Extracted);
    assert!(material.extracted_text.contains("VemiUniquePdfNeedle"));
    assert!(
        material.body.is_empty(),
        "derived PDF text must not replace user text"
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(v.read_original(material.id).unwrap(), bytes);

    drop(v);
    let reopened = Vault::open(d.path()).unwrap();
    assert_eq!(
        reopened.search("VemiUniquePdfNeedle", 10).unwrap()[0].id,
        material.id
    );
    assert!(reopened.diagnose().healthy());
    assert_eq!(
        reopened.get(material.id).unwrap().extracted_text,
        material.extracted_text
    );
}

#[test]
fn pdf_extraction_errors_scans_and_size_limits_do_not_prevent_local_save() {
    let (_d, v) = vault();
    let original_dir = tempfile::tempdir().unwrap();
    let mut cases = vec![
        (
            "corrupt.pdf",
            b"%PDF-1.4\ncorrupt fixture".to_vec(),
            PdfTextStatus::Failed,
        ),
        (
            "scan.pdf",
            pdf_with_stream("q 1 0 0 1 0 0 cm Q"),
            PdfTextStatus::NoText,
        ),
        (
            "encrypted.pdf",
            encrypted_pdf(&pdf_with_content("secret text")),
            PdfTextStatus::Failed,
        ),
    ];
    let mut oversized = b"%PDF-1.4\n".to_vec();
    oversized.resize(8 * 1024 * 1024 + 1, b' ');
    cases.push(("oversized.pdf", oversized, PdfTextStatus::SkippedLarge));

    for (name, bytes, expected) in cases {
        let path = original_dir.path().join(name);
        fs::write(&path, &bytes).unwrap();
        let material = v.capture_file(meta(name), &path).unwrap();
        assert_eq!(material.pdf_text_status, expected, "{name}");
        assert!(material.extracted_text.is_empty(), "{name}");
        assert_eq!(fs::read(&path).unwrap(), bytes, "{name}");
        assert_eq!(v.read_original(material.id).unwrap(), bytes, "{name}");
    }
}
#[test]
fn binary_not_stored_in_sqlite() {
    let (d, v) = vault();
    let original = tempfile::tempdir().unwrap();
    let p = original.path().join("x.bin");
    fs::write(&p, b"binary-unique-original-only-32786").unwrap();
    let m = v.capture_file(meta("File"), &p).unwrap();
    drop(v);
    let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
    let snapshot: String = conn
        .query_row(
            "SELECT snapshot FROM materials WHERE id=?1",
            [m.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!snapshot.contains("binary-unique-original"));
}
#[test]
fn policies_survive_independently() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Private"), "secret".into()).unwrap();
    assert!(m.policy.is_local_only());
    v.mutate(m.id, 1, "policy", |m| {
        m.policy = Policy {
            sync_allowed: true,
            cloud_ai_allowed: false,
        };
        Ok(())
    })
    .unwrap();
    drop(v);
    let p = Vault::open(d.path()).unwrap().get(m.id).unwrap().policy;
    assert!(p.sync_allowed);
    assert!(!p.cloud_ai_allowed);
}
#[test]
fn external_markdown_edit_reindexes_and_conflicts() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Edited"), "old body".into()).unwrap();
    let p = source(&d, m.id);
    let doc = fs::read_to_string(&p).unwrap();
    fs::write(&p, doc.replace("old body", "replacement needle")).unwrap();
    assert_eq!(v.search("needle", 10).unwrap().len(), 1);
    assert_eq!(v.get(m.id).unwrap().body, "replacement needle");
    assert!(matches!(
        v.update_metadata(m.id, 1, meta("stale")),
        Err(DomainError::Conflict)
    ));
}
#[test]
fn rebuild_index_from_files() {
    let (d, v) = vault();
    let m = v
        .capture_text(meta("Recover"), "source-of-truth".into())
        .unwrap();
    drop(v);
    fs::remove_file(d.path().join("index.sqlite3")).unwrap();
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(v.get(m.id).unwrap(), m);
    assert_eq!(v.search("truth", 10).unwrap().len(), 1);
}

#[test]
fn prefix_search_normalizes_russian_and_keeps_phrase_order() {
    let (d, v) = vault();
    let words = ["Отчёт", "Отчёта", "Отчётность"];
    let ids: std::collections::HashSet<_> = words
        .iter()
        .map(|word| {
            v.capture_text(meta(word), format!("Нужный {word}"))
                .unwrap()
                .id
        })
        .collect();
    for query in ["отчё", "отчет", "ОТЧЁ"] {
        let found: std::collections::HashSet<_> = v
            .search(query, 10)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(found, ids, "query: {query}");
    }
    assert_eq!(v.search("нужный отчё", 10).unwrap().len(), 3);
    assert!(v.search("отчё нужный", 10).unwrap().is_empty());
    assert_eq!(v.search("нужный отчё", 1).unwrap().len(), 1);
    assert!(v.search("тчёт", 10).unwrap().is_empty());

    let unicode = v
        .capture_text(meta("中文文档"), "Straße café".into())
        .unwrap();
    assert_eq!(v.search("中文文", 10).unwrap()[0].id, unicode.id);
    assert_eq!(v.search("stra", 10).unwrap()[0].id, unicode.id);
    assert_eq!(v.search("caf", 10).unwrap()[0].id, unicode.id);
    let decomposed = v
        .capture_text(meta("cafe\u{301}slong"), "Unicode NFC".into())
        .unwrap();
    assert_eq!(v.search("cafe\u{301}s", 10).unwrap()[0].id, decomposed.id);

    let deleted = v
        .capture_text(meta("Удалить"), "Отчёт удалён".into())
        .unwrap();
    v.soft_delete(deleted.id, 1).unwrap();
    assert_eq!(v.search("отчё", 10).unwrap().len(), 3);
    assert!(
        fs::read_to_string(source(&d, deleted.id))
            .unwrap()
            .contains("Отчёт")
    );
}

#[test]
fn prefix_search_quotes_operators_and_limits_short_queries() {
    let (_d, v) = vault();
    let exact = v.capture_text(meta("AI"), "alpha beta".into()).unwrap();
    v.capture_text(meta("AID"), "gamma".into()).unwrap();
    assert_eq!(v.search("AI", 10).unwrap()[0].id, exact.id);
    assert_eq!(v.search("AI", 10).unwrap().len(), 1);
    for query in [
        "",
        "  ",
        "*",
        "\"",
        "NEAR(foo)",
        "alpha OR gamma",
        "alpha* gamma",
    ] {
        assert!(v.search(query, 10).unwrap().is_empty(), "query: {query}");
    }
    assert_eq!(v.search("alpha \"beta\"", 10).unwrap()[0].id, exact.id);
    assert!(v.search("a\u{345}\u{345}", 10).unwrap().is_empty());
    v.capture_text(meta("abcdef"), "symbol guard".into())
        .unwrap();
    assert!(v.search("ab\u{24b6}", 10).unwrap().is_empty());
    assert_eq!(
        v.search("ab\u{301}c", 10).unwrap()[0].metadata.title,
        "abcdef"
    );
    v.capture_text(meta("alpha abe xlong"), "separator".into())
        .unwrap();
    assert!(v.search("alpha abe\u{345}x", 10).unwrap().is_empty());
    assert!(matches!(
        v.search(&"a".repeat(501), 10),
        Err(DomainError::Invalid(_))
    ));
    assert!(matches!(v.search("alpha", 0), Err(DomainError::Invalid(_))));
    assert!(matches!(
        v.search("alpha", 101),
        Err(DomainError::Invalid(_))
    ));
}

#[test]
fn old_fts_index_is_rebuilt_from_unchanged_markdown_on_open() {
    let (d, v) = vault();
    let m = v
        .capture_text(meta("Отчёт"), "Документы и отчётность".into())
        .unwrap();
    let original = fs::read(source(&d, m.id)).unwrap();
    drop(v);
    let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
    conn.execute("DELETE FROM settings WHERE key='fts_content_version'", [])
        .unwrap();
    conn.execute(
        "UPDATE material_fts SET title='Отчёт', body='Документы и отчётность\n\n' WHERE material_id=?1",
        [m.id.to_string()],
    )
    .unwrap();
    drop(conn);
    assert!(vemi_storage::diagnostics::doctor(d.path()).healthy());

    let reopened = Vault::open(d.path()).unwrap();
    assert_eq!(reopened.search("отчет", 10).unwrap()[0].id, m.id);
    assert_eq!(reopened.search("докум", 10).unwrap()[0].id, m.id);
    assert_eq!(fs::read(source(&d, m.id)).unwrap(), original);
    assert!(vemi_storage::diagnostics::doctor(d.path()).healthy());
    reopened.reindex().unwrap();
    assert_eq!(reopened.search("отчет", 10).unwrap()[0].id, m.id);
    assert_eq!(fs::read(source(&d, m.id)).unwrap(), original);
    drop(reopened);
    fs::remove_file(d.path().join("index.sqlite3")).unwrap();
    let rebuilt = Vault::open(d.path()).unwrap();
    assert_eq!(rebuilt.search("отчет", 10).unwrap()[0].id, m.id);
    assert_eq!(fs::read(source(&d, m.id)).unwrap(), original);
}
#[test]
fn malformed_document_never_silently_overwritten() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Broken"), "keep".into()).unwrap();
    let p = source(&d, m.id);
    fs::write(&p, "broken").unwrap();
    assert!(matches!(v.reindex(), Err(DomainError::Corrupt)));
    assert_eq!(fs::read_to_string(p).unwrap(), "broken");
}
#[test]
fn duplicate_action_ids_are_rejected_without_rewriting_markdown() {
    let (d, v) = vault();
    let material = v
        .capture_text(meta("Duplicate actions"), "keep source".into())
        .unwrap();
    let task_id = vemi_core::id::Id::new();
    let event_id = vemi_core::id::Id::new();
    v.mutate(material.id, material.revision, "confirm", |material| {
        material.actions = vec![
            DerivedAction {
                id: task_id,
                material_id: material.id,
                kind: ActionKind::Task,
                title: "Task".into(),
                status: TaskStatus::Open,
                due: None,
                start: None,
                end: None,
                confidence: 0,
                evidence: String::new(),
            },
            DerivedAction {
                id: event_id,
                material_id: material.id,
                kind: ActionKind::Event,
                title: "Event".into(),
                status: TaskStatus::Open,
                due: None,
                start: Some(chrono::Utc::now()),
                end: None,
                confidence: 0,
                evidence: String::new(),
            },
        ];
        Ok(())
    })
    .unwrap();

    let path = source(&d, material.id);
    let valid_source = fs::read_to_string(&path).unwrap();
    assert!(
        v.mutate(material.id, 2, "invalid_duplicate", |material| {
            material.actions[1].id = material.actions[0].id;
            Ok(())
        })
        .is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), valid_source);

    let duplicate_source = valid_source.replace(
        &format!("\"id\": \"{event_id}\""),
        &format!("\"id\": \"{task_id}\""),
    );
    assert_ne!(duplicate_source, valid_source);
    fs::write(&path, &duplicate_source).unwrap();

    assert!(
        v.mutate(material.id, 2, "task_update", |material| {
            material.actions[0].status = TaskStatus::Done;
            Ok(())
        })
        .is_err()
    );
    assert!(v.get(material.id).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), duplicate_source);
}
#[test]
fn missing_document_is_corrupt_not_silent_delete() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Missing"), "keep".into()).unwrap();
    fs::remove_file(source(&d, m.id)).unwrap();
    assert!(matches!(v.reindex(), Err(DomainError::Corrupt)));
}
#[test]
fn missing_original_detected_without_erasing_metadata() {
    let (d, v) = vault();
    let original = tempfile::tempdir().unwrap();
    let p = original.path().join("x.bin");
    fs::write(&p, "fixture").unwrap();
    let m = v.capture_file(meta("File"), &p).unwrap();
    fs::remove_file(d.path().join(m.original_ref.unwrap())).unwrap();
    assert!(matches!(v.get(m.id), Err(DomainError::MissingOriginal)));
    assert!(source(&d, m.id).exists());
}
#[test]
fn corrupted_database_preserved() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("index.sqlite3"), "broken sqlite").unwrap();
    assert!(matches!(Vault::open(d.path()), Err(DomainError::Corrupt)));
    assert_eq!(
        fs::read(d.path().join("index.sqlite3")).unwrap(),
        b"broken sqlite"
    );
}
#[test]
fn unsafe_references_rejected() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Safe"), "source".into()).unwrap();
    let p = source(&d, m.id);
    let doc = fs::read_to_string(&p).unwrap();
    fs::write(
        &p,
        doc.replace("\"originalRef\": null", "\"originalRef\": \"../../secret\""),
    )
    .unwrap();
    assert!(v.get(m.id).is_err());
}
#[test]
fn directories_and_oversized_files_rejected() {
    let (_dir, v) = vault();
    let original = tempfile::tempdir().unwrap();
    assert!(v.capture_file(meta("Dir"), original.path()).is_err());
    let p = original.path().join("large.bin");
    fs::File::create(&p)
        .unwrap()
        .set_len(33 * 1024 * 1024)
        .unwrap();
    assert!(v.capture_file(meta("Large"), &p).is_err());
}
#[test]
fn url_capture_never_accesses_network() {
    let (_dir, v) = vault();
    let m = v
        .capture_url(
            meta("URL"),
            "https://example.invalid/unreachable".into(),
            "user text".into(),
        )
        .unwrap();
    assert_eq!(m.kind, MaterialKind::Url);
    assert_eq!(m.body, "user text");
    assert!(
        v.capture_url(meta("Bad"), "file:///secret".into(), String::new())
            .is_err()
    );
}
#[test]
fn exclusive_lock_prevents_second_writer() {
    let (d, v) = vault();
    assert!(Vault::open(d.path()).is_err());
    drop(v);
    assert!(Vault::open(d.path()).is_ok());
}
#[test]
fn deleted_material_cannot_be_mutated() {
    let (_dir, v) = vault();
    let m = v.capture_text(meta("Dead"), "source".into()).unwrap();
    v.soft_delete(m.id, 1).unwrap();
    assert!(matches!(
        v.update_metadata(m.id, 2, meta("Changed")),
        Err(DomainError::NotFound)
    ));
}
#[test]
fn pagination_and_limits() {
    let (_dir, v) = vault();
    for i in 0..3 {
        v.capture_text(meta(&format!("M{i}")), "body".into())
            .unwrap();
    }
    assert_eq!(v.list(0, 2, false).unwrap().len(), 2);
    assert_eq!(v.list(2, 2, false).unwrap().len(), 1);
    assert!(v.list(0, 101, false).is_err());
}
#[test]
fn identity_change_rejected() {
    let (_dir, v) = vault();
    let m = v.capture_text(meta("Identity"), "body".into()).unwrap();
    assert!(
        v.mutate(m.id, 1, "bad", |m| {
            m.id = vemi_core::id::Id::new();
            Ok(())
        })
        .is_err()
    );
    assert_eq!(v.get(m.id).unwrap().revision, 1);
}
#[cfg(unix)]
#[test]
fn symlink_original_and_managed_dir_rejected() {
    let (d, v) = vault();
    let original = tempfile::tempdir().unwrap();
    fs::write(original.path().join("x"), "secret").unwrap();
    std::os::unix::fs::symlink(original.path().join("x"), original.path().join("link")).unwrap();
    assert!(
        v.capture_file(meta("Link"), &original.path().join("link"))
            .is_err()
    );
    let m = v.capture_text(meta("Safe"), "text".into()).unwrap();
    let p = source(&d, m.id);
    fs::remove_file(&p).unwrap();
    std::os::unix::fs::symlink(original.path().join("x"), &p).unwrap();
    assert!(v.get(m.id).is_err());
}
#[test]
fn text_limit_rejects_before_document_write() {
    let (d, v) = vault();
    assert!(
        v.capture_text(meta("Too much"), "x".repeat(1024 * 1024 + 1))
            .is_err()
    );
    assert_eq!(fs::read_dir(d.path().join("materials")).unwrap().count(), 0);
}
#[test]
fn file_soft_delete_keeps_imported_and_user_original() {
    let (d, v) = vault();
    let original = tempfile::tempdir().unwrap();
    let p = original.path().join("sample.txt");
    fs::write(&p, "user data").unwrap();
    let m = v.capture_file(meta("File"), &p).unwrap();
    v.soft_delete(m.id, 1).unwrap();
    assert!(p.exists());
    assert!(d.path().join(m.original_ref.unwrap()).exists());
}
#[test]
fn invalid_metadata_keeps_previous_file() {
    let (d, v) = vault();
    let m = v.capture_text(meta("Keep"), "text".into()).unwrap();
    let before = fs::read(source(&d, m.id)).unwrap();
    assert!(v.update_metadata(m.id, 1, meta("")).is_err());
    assert_eq!(fs::read(source(&d, m.id)).unwrap(), before);
}
