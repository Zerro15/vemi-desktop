use serde_json::Value;
use std::{fs, process::Command};
fn run(vault: &std::path::Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_vemi-dev"))
        .arg("--vault")
        .arg(vault)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn offline_cli_restart_material_file_search_confirm_delete() {
    let d = tempfile::tempdir().unwrap();
    let vault = d.path().join("vault");
    let m = run(&vault, &["capture-text", "Capture", "offline needle"]);
    let id = m["id"].as_str().unwrap();
    // Each run is a new process: storage lock releases and snapshots/index survive restart.
    let m = run(&vault, &["get", id]);
    assert_eq!(m["body"], "offline needle");
    assert_eq!(
        run(&vault, &["search", "needle"]).as_array().unwrap().len(),
        1
    );
    let m = run(&vault, &["update", id, "1", "Edited"]);
    assert_eq!(m["revision"], 2);
    let m = run(&vault, &["confirm", id, "2", "confirmed memory"]);
    assert_eq!(m["confirmed"]["text"], "confirmed memory");
    let doc = fs::read_to_string(vault.join(format!("materials/{id}/source.md"))).unwrap();
    assert!(doc.contains("confirmed memory"));
    let original = d.path().join("small.txt");
    fs::write(&original, "small fixture").unwrap();
    let m = run(
        &vault,
        &["capture-file", "File", original.to_str().unwrap()],
    );
    let file_id = m["id"].as_str().unwrap();
    let m = run(&vault, &["get", file_id]);
    assert!(vault.join(m["originalRef"].as_str().unwrap()).exists());
    assert!(original.exists());
    run(&vault, &["delete", id, "3"]);
    assert!(
        run(&vault, &["search", "needle"])
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(vault.join(format!("materials/{id}/source.md")).exists());
}
