use std::{fs, process::Command};
use tempfile::tempdir;
fn run(vault: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_vemi-dev"))
        .arg("--vault")
        .arg(vault)
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn cli_doctor_backup_restore_and_explicit_repair_roundtrip() {
    let d = tempdir().unwrap();
    let vault = d.path().join("vault");
    let m = run(&vault, &["capture-text", "CLI", "offline source"]);
    assert!(m.status.success());
    let report = run(&vault, &["doctor", "--json"]);
    assert!(report.status.success());
    let json: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(json["materials"], 1);
    let backup = d.path().join("backup");
    assert!(
        run(&vault, &["backup", backup.to_str().unwrap()])
            .status
            .success()
    );
    let restored = d.path().join("restored");
    assert!(
        run(&restored, &["restore", backup.to_str().unwrap()])
            .status
            .success()
    );
    assert!(run(&restored, &["search", "offline"]).status.success());
    fs::remove_file(restored.join("index.sqlite3")).unwrap();
    let fixed = run(&restored, &["doctor", "--repair"]);
    assert!(
        fixed.status.success(),
        "{}",
        String::from_utf8_lossy(&fixed.stderr)
    );
    assert!(restored.join("index.sqlite3").exists());
}
