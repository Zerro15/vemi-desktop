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
#[test]
fn task_commands_use_material_revision_and_preserve_state_on_reconfirm() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let captured = capture(&app);
    let confirmed = material(call(
        &app,
        json!({"command":"confirm_material","payload":{"id":captured.id,"expectedRevision":captured.revision,"metadata":meta("Source"),"text":"source text","actions":[{"kind":"task","title":"Call home"},{"kind":"event","title":"Meeting","start":"2026-10-10T10:00:00Z"},{"kind":"note","title":"Idea"}]}}),
    ));
    let task_id = confirmed
        .actions
        .iter()
        .find(|a| matches!(a.kind, vemi_contract::ActionKindDto::Task))
        .unwrap()
        .id
        .clone();
    let event_id = confirmed
        .actions
        .iter()
        .find(|a| matches!(a.kind, vemi_contract::ActionKindDto::Event))
        .unwrap()
        .id
        .clone();
    let changed = material(call(
        &app,
        json!({"command":"mutate_task","payload":{"materialId":confirmed.id,"actionId":task_id,"expectedRevision":confirmed.revision,"status":"done","due":"2026-10-12"}}),
    ));
    assert_eq!(
        changed.actions[0].status,
        vemi_contract::TaskStatusDto::Done
    );
    assert_eq!(changed.actions[0].due.as_deref(), Some("2026-10-12"));
    assert_eq!(dispatch(&app, request(json!({"command":"mutate_task","payload":{"materialId":confirmed.id,"actionId":event_id,"expectedRevision":changed.revision,"status":"done"}})), None).unwrap_err().code, ErrorCode::Invalid);
    assert_eq!(dispatch(&app, request(json!({"command":"mutate_task","payload":{"materialId":confirmed.id,"actionId":changed.actions[0].id,"expectedRevision":confirmed.revision,"status":"open"}})), None).unwrap_err().code, ErrorCode::Conflict);

    let reconfirmed = material(call(
        &app,
        json!({"command":"confirm_material","payload":{"id":changed.id,"expectedRevision":changed.revision,"metadata":{"title":"Source","category":"","project":"Projects","tags":["Work"]},"text":"source text","actions":[{"id":changed.actions[0].id,"kind":"task","title":"Call home","due":"2026-10-12"},{"id":changed.actions[1].id,"kind":"event","title":"Meeting","start":"2026-10-10T10:00:00Z"},{"id":changed.actions[2].id,"kind":"note","title":"Idea"}]}}),
    ));
    assert_eq!(reconfirmed.actions[0].id, task_id);
    assert_eq!(
        reconfirmed.actions[0].status,
        vemi_contract::TaskStatusDto::Done
    );
    drop(app);
    let app = vemi_runtime::open(d.path()).unwrap();
    match dispatch(&app, request(json!({"command":"list_tasks"})), None).unwrap() {
        CommandResponse::Tasks(tasks) => {
            assert_eq!(tasks.len(), 1);
            assert_eq!(tasks[0].action.status, vemi_contract::TaskStatusDto::Done);
            assert_eq!(tasks[0].action.due.as_deref(), Some("2026-10-12"));
            assert_eq!(tasks[0].source.title, "Source");
            assert_eq!(tasks[0].source.project, "Projects");
            assert_eq!(tasks[0].source.tags, vec!["Work"]);
            assert_eq!(tasks[0].source.revision, reconfirmed.revision);
        }
        _ => panic!("expected tasks"),
    }
}
#[test]
fn manual_task_creates_its_source_and_action_in_one_command() {
    let d = tempfile::tempdir().unwrap();
    let app = vemi_runtime::open(d.path()).unwrap();
    let created = material(call(
        &app,
        json!({"command":"create_task","payload":{"title":"Manual task","due":"2026-10-12"}}),
    ));
    assert_eq!(created.revision, 1);
    assert_eq!(created.metadata.title, "Manual task");
    assert_eq!(created.body, "Manual task");
    assert!(created.confirmed.is_some());
    assert_eq!(created.actions.len(), 1);
    assert!(matches!(
        created.actions[0].kind,
        vemi_contract::ActionKindDto::Task
    ));
    assert_eq!(created.actions[0].due.as_deref(), Some("2026-10-12"));
    assert_eq!(
        created.actions[0].status,
        vemi_contract::TaskStatusDto::Open
    );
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
            assert_eq!(s.contract_version, 2);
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
