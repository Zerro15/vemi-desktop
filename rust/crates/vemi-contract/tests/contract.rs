use serde_json::{Value, json};
use vemi_contract::{CommandRequest, CommandResponse, ErrorCode, MaterialDto, dispatch};
fn request(value: Value) -> CommandRequest {
    serde_json::from_value(value).unwrap()
}
fn call(app: &vemi_app::App, value: Value) -> CommandResponse {
    dispatch(app, request(value), None).unwrap()
}
fn material(r: CommandResponse) -> MaterialDto {
    match r {
        CommandResponse::Material(m) => *m,
        _ => panic!("expected material"),
    }
}
fn meta(title: &str) -> Value {
    json!({"title":title,"category":"","project":"","tags":[]})
}
fn capture(app: &vemi_app::App) -> MaterialDto {
    material(call(
        app,
        json!({"command":"capture_text","payload":{"metadata":meta("Text"),"body":"offline needle"}}),
    ))
}

#[test]
fn editor_document_contract_roundtrips_token_and_reports_conflicts() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let created = capture(&app);
    let opened = call(
        &app,
        json!({"command":"open_editor_document","payload":{"id":created.id}}),
    );
    let CommandResponse::EditorDocument(opened) = opened else {
        panic!("expected editor document")
    };
    assert_eq!(opened.source_document_format, 1);
    assert_eq!(opened.material.body, "offline needle");
    assert_eq!(opened.source_token.len(), 64);
    assert!(
        opened
            .source_token
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    );

    let saved = call(
        &app,
        json!({"command":"save_editor_document","payload":{
            "id":created.id,
            "expectedRevision":opened.material.revision,
            "expectedSourceToken":opened.source_token,
            "body":"edited body",
            "editSequence":7
        }}),
    );
    let CommandResponse::EditorDocumentSaved(saved) = saved else {
        panic!("expected editor save result")
    };
    assert_eq!(saved.id, created.id);
    assert_eq!(saved.revision, 2);
    assert_eq!(saved.edit_sequence, 7);
    assert_eq!(saved.source_document_format, 1);
    assert_ne!(saved.source_token, opened.source_token);

    let stale = dispatch(
        &app,
        request(json!({"command":"save_editor_document","payload":{
            "id":created.id,
            "expectedRevision":opened.material.revision,
            "expectedSourceToken":opened.source_token,
            "body":"stale overwrite",
            "editSequence":8
        }})),
        None,
    )
    .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);

    let current = call(
        &app,
        json!({"command":"open_editor_document","payload":{"id":created.id}}),
    );
    let CommandResponse::EditorDocument(current) = current else {
        panic!("expected editor document")
    };
    assert_eq!(current.material.body, "edited body");
    assert_eq!(current.material.revision, saved.revision);
    assert_eq!(current.source_token, saved.source_token);
}

#[test]
fn editor_document_contract_rejects_malformed_source_token() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let created = capture(&app);
    let error = dispatch(
        &app,
        request(json!({"command":"save_editor_document","payload":{
            "id":created.id,
            "expectedRevision":created.revision,
            "expectedSourceToken":"not-a-sha256",
            "body":"must not save",
            "editSequence":1
        }})),
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Invalid);
    assert_eq!(
        material(call(
            &app,
            json!({"command":"get_material","payload":{"id":created.id}}),
        ))
        .body,
        "offline needle"
    );
}

#[test]
fn editor_recovery_draft_survives_restart_is_not_indexed_and_deletes_by_generation() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let created = capture(&app);
    let opened = call(
        &app,
        json!({"command":"open_editor_document","payload":{"id":created.id}}),
    );
    let CommandResponse::EditorDocument(opened) = opened else {
        panic!("expected editor document")
    };
    let saved_draft = call(
        &app,
        json!({"command":"save_editor_recovery_draft","payload":{
            "id":created.id,
            "baseRevision":opened.material.revision,
            "baseSourceToken":opened.source_token,
            "editSequence":4,
            "body":"recover me\nemoji 📝"
        }}),
    );
    let CommandResponse::EditorRecoveryDraftSaved(saved_draft) = saved_draft else {
        panic!("expected recovery draft")
    };
    assert_eq!(saved_draft.body, "recover me\nemoji 📝");
    assert_eq!(saved_draft.base_revision, 1);

    let search = call(
        &app,
        json!({"command":"search_materials","payload":{"query":"recover me","limit":10}}),
    );
    let CommandResponse::Materials(search) = search else {
        panic!("expected search page")
    };
    assert!(search.items.is_empty(), "recovery text must not enter FTS");

    drop(app);
    let app = vemi_runtime::open(d.path()).unwrap();
    let found = call(
        &app,
        json!({"command":"get_editor_recovery_draft","payload":{"id":created.id}}),
    );
    let CommandResponse::EditorRecoveryDraft(Some(found)) = found else {
        panic!("expected recovered draft")
    };
    assert_eq!(found.draft_token, saved_draft.draft_token);

    let newer = call(
        &app,
        json!({"command":"save_editor_recovery_draft","payload":{
            "id":created.id,
            "baseRevision":found.base_revision,
            "baseSourceToken":found.base_source_token,
            "editSequence":5,
            "body":"newer recovery text"
        }}),
    );
    let CommandResponse::EditorRecoveryDraftSaved(newer) = newer else {
        panic!("expected newer recovery draft")
    };
    let stale_delete = call(
        &app,
        json!({"command":"delete_editor_recovery_draft","payload":{
            "id":created.id,
            "editSequence":found.edit_sequence,
            "draftToken":found.draft_token
        }}),
    );
    let CommandResponse::EditorRecoveryDraftDeleted(stale_delete) = stale_delete else {
        panic!("expected delete response")
    };
    assert!(!stale_delete.deleted);
    let current = call(
        &app,
        json!({"command":"get_editor_recovery_draft","payload":{"id":created.id}}),
    );
    let CommandResponse::EditorRecoveryDraft(Some(current)) = current else {
        panic!("expected latest draft")
    };
    assert_eq!(current.draft_token, newer.draft_token);

    let deleted = call(
        &app,
        json!({"command":"delete_editor_recovery_draft","payload":{
            "id":created.id,
            "editSequence":newer.edit_sequence,
            "draftToken":newer.draft_token
        }}),
    );
    let CommandResponse::EditorRecoveryDraftDeleted(deleted) = deleted else {
        panic!("expected delete response")
    };
    assert!(deleted.deleted);
    assert!(matches!(
        call(
            &app,
            json!({"command":"get_editor_recovery_draft","payload":{"id":created.id}})
        ),
        CommandResponse::EditorRecoveryDraft(None)
    ));
}

#[test]
fn material_commands_wire_roundtrip_and_memory_preservation() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let m = capture(&app);
    let encoded = serde_json::to_value(&m).unwrap();
    assert!(encoded.get("createdAt").is_some());
    assert!(encoded.get("created_at").is_none());
    assert!(m.created_at.contains('T'));
    let m = material(call(
        &app,
        json!({"command":"update_material","payload":{"id":m.id,"expectedRevision":1,"metadata":meta("Edited")}}),
    ));
    let m = material(call(
        &app,
        json!({"command":"confirm_material","payload":{"id":m.id,"expectedRevision":2,"metadata":meta("Confirmed"),"text":"user memory","actions":[{"kind":"task","title":"Review"}]}}),
    ));
    let confirmed = m.confirmed.clone();
    let actions = serde_json::to_value(&m.actions).unwrap();
    let m = material(call(
        &app,
        json!({"command":"reanalyze_material","payload":{"id":m.id,"expectedRevision":3}}),
    ));
    assert_eq!(
        serde_json::to_value(m.confirmed).unwrap(),
        serde_json::to_value(confirmed).unwrap()
    );
    assert_eq!(serde_json::to_value(m.actions).unwrap(), actions);
    let page = call(
        &app,
        json!({"command":"search_materials","payload":{"query":"needle","limit":10}}),
    );
    match page {
        CommandResponse::Materials(page) => assert_eq!(page.items.len(), 1),
        _ => panic!(),
    };
    call(
        &app,
        json!({"command":"delete_material","payload":{"id":m.id,"expectedRevision":4}}),
    );
    let page = call(
        &app,
        json!({"command":"list_materials","payload":{"offset":0,"limit":10,"memoryOnly":false}}),
    );
    match page {
        CommandResponse::Materials(page) => assert!(page.items.is_empty()),
        _ => panic!(),
    };
}
#[test]
fn permission_errors_are_structured_and_independent() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let m = capture(&app);
    let cloud = |revision| {
        request(
            json!({"command":"request_ai_processing","payload":{"id":m.id,"expectedRevision":revision,"target":"cloud"}}),
        )
    };
    assert_eq!(
        dispatch(&app, cloud(1), None).unwrap_err().code,
        ErrorCode::PermissionDenied
    );
    call(
        &app,
        json!({"command":"set_storage_policy","payload":{"id":m.id,"expectedRevision":1,"policy":{"syncAllowed":true,"cloudAiAllowed":false}}}),
    );
    assert_eq!(
        dispatch(&app, cloud(2), None).unwrap_err().code,
        ErrorCode::PermissionDenied
    );
    call(
        &app,
        json!({"command":"set_storage_policy","payload":{"id":m.id,"expectedRevision":2,"policy":{"syncAllowed":false,"cloudAiAllowed":true}}}),
    );
    assert_eq!(
        dispatch(&app, cloud(3), None).unwrap_err().code,
        ErrorCode::NotSupported
    );
    let result = call(
        &app,
        json!({"command":"get_storage_policy","payload":{"id":m.id}}),
    );
    match result {
        CommandResponse::Policy(p) => {
            assert_eq!(p.revision, 3);
            assert!(!p.policy.sync_allowed);
            assert!(p.policy.cloud_ai_allowed)
        }
        _ => panic!(),
    };
}
#[test]
fn malformed_unknown_fields_and_paths_rejected() {
    let bad =
        json!({"command":"capture_file","payload":{"metadata":meta("File"),"path":"C:/secret"}});
    assert!(serde_json::from_value::<CommandRequest>(bad).is_err());
    assert!(
        serde_json::from_value::<CommandRequest>(
            json!({"command":"delete_material","payload":{"id":"x","expectedRevision":-1}})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<CommandRequest>(json!({"command":"status","surprise":true}))
            .is_err()
    );
}
#[test]
fn invalid_id_and_stale_revision() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let m = capture(&app);
    assert_eq!(
        dispatch(
            &app,
            request(json!({"command":"get_material","payload":{"id":"../secret"}})),
            None
        )
        .unwrap_err()
        .code,
        ErrorCode::Invalid
    );
    assert_eq!(
        dispatch(
            &app,
            request(
                json!({"command":"delete_material","payload":{"id":m.id,"expectedRevision":9}})
            ),
            None
        )
        .unwrap_err()
        .code,
        ErrorCode::Conflict
    );
    assert_eq!(
        dispatch(
            &app,
            request(
                json!({"command":"delete_material","payload":{"id":m.id,"expectedRevision":0}})
            ),
            None
        )
        .unwrap_err()
        .code,
        ErrorCode::Invalid
    );
}
#[test]
fn native_file_capture_reference_restart_and_inspection() {
    let d = tempfile::tempdir().unwrap();
    let vault = d.path().join("vault");
    let path = d.path().join("small.txt");
    std::fs::write(&path, "original fixture").unwrap();
    let app = vemi_runtime::open(&vault).unwrap();
    let req = request(json!({"command":"capture_file","payload":{"metadata":meta("File")}}));
    let m = material(dispatch(&app, req, Some(path.clone())).unwrap());
    assert!(m.original_ref.as_ref().unwrap().starts_with("originals/"));
    drop(app);
    let app = vemi_runtime::open(&vault).unwrap();
    let original = call(
        &app,
        json!({"command":"inspect_original","payload":{"id":m.id}}),
    );
    match original {
        CommandResponse::Original(o) => {
            assert_eq!(o.size_bytes, 16);
            assert_eq!(o.preview.as_deref(), Some("original fixture"));
        }
        _ => panic!(),
    };
    assert!(path.exists());
}
#[test]
fn file_dialog_cancellation() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let req = request(json!({"command":"capture_file","payload":{"metadata":meta("File")}}));
    assert_eq!(
        dispatch(&app, req, None).unwrap_err().code,
        ErrorCode::Cancelled
    );
}
#[test]
fn missing_original_error_does_not_contain_absolute_path() {
    let d = tempfile::tempdir().unwrap();
    let vault = d.path().join("vault");
    let file = d.path().join("sample.pdf");
    std::fs::write(&file, b"%PDF-1.7\nfixture").unwrap();
    let app = vemi_runtime::open(&vault).unwrap();
    let m = material(
        dispatch(
            &app,
            request(json!({"command":"capture_file","payload":{"metadata":meta("PDF")}})),
            Some(file),
        )
        .unwrap(),
    );
    std::fs::remove_file(vault.join(m.original_ref.unwrap())).unwrap();
    let error = dispatch(
        &app,
        request(json!({"command":"get_material","payload":{"id":m.id}})),
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::MissingOriginal);
    assert!(!error.message.contains(d.path().to_str().unwrap()));
}
#[test]
fn status_honestly_reports_capabilities() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    match call(&app, json!({"command":"status"})) {
        CommandResponse::Status(s) => {
            assert_eq!(s.contract_version, 1);
            assert!(s.offline);
            assert!(!s.sync_supported);
            assert!(!s.cloud_ai_supported)
        }
        _ => panic!(),
    };
}
#[test]
fn local_request_and_pagination_contract() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let m = capture(&app);
    call(
        &app,
        json!({"command":"request_ai_processing","payload":{"id":m.id,"expectedRevision":1,"target":"local"}}),
    );
    match call(
        &app,
        json!({"command":"list_materials","payload":{"offset":0,"limit":1,"memoryOnly":false}}),
    ) {
        CommandResponse::Materials(p) => assert_eq!(p.next_offset, Some(1)),
        _ => panic!(),
    };
}

#[test]
fn inbox_filters_confirmed_before_pagination() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let pending = capture(&app);
    for _ in 0..3 {
        let m = capture(&app);
        call(
            &app,
            json!({"command":"confirm_material","payload":{"id":m.id,"expectedRevision":1,"metadata":meta("Confirmed"),"text":"memory","actions":[]}}),
        );
    }
    let CommandResponse::Materials(page) = call(
        &app,
        json!({"command":"list_materials","payload":{"offset":0,"limit":2,"memoryOnly":false,"inboxOnly":true}}),
    ) else {
        panic!()
    };
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, pending.id);
    assert_eq!(page.next_offset, None);
}
