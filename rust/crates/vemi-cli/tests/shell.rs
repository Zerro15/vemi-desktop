use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run_shell(vault: &std::path::Path, input: &str, explicit_shell: bool) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_vemi-dev"));
    command.arg("--vault").arg(vault);
    if explicit_shell {
        command.arg("shell");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn interactive_capture_show_confirm_search_persists_between_shell_starts() {
    let temp = tempfile::tempdir().unwrap();
    let vault = temp.path().join("vault");

    let first = run_shell(
        &vault,
        "capture text --title \"Планёрка команды\" \"обсудить релиз до пятницы\"\nquit\n",
        true,
    );
    let id = first
        .lines()
        .find_map(|line| line.strip_prefix("id: "))
        .expect("capture output should show the full material id");
    assert!(first.contains("# Планёрка команды"));

    // Launch without the `shell` subcommand to cover the default REPL entry point and
    // prove that canonical Markdown and its indexed search survive a process restart.
    let second = run_shell(
        &vault,
        &format!("show {id}\nconfirm {id} \"зафиксированная память\"\nquit\n"),
        false,
    );
    assert!(second.contains("обсудить релиз до пятницы"));
    assert!(second.contains("зафиксированная память"));
    assert!(second.contains("Планёрка команды"));

    // Search runs in its own restarted process so its result cannot be satisfied by
    // the preceding show or confirm output.
    let search = run_shell(&vault, "search \"обсудить релиз\"\nquit\n", true);
    let short_id: String = id.chars().take(8).collect();
    assert!(search.contains(&format!("[text] {short_id} — Планёрка команды")));
    assert!(!search.contains("пусто"));

    let persisted = run_shell(&vault, &format!("show {id}\nquit\n"), true);
    assert!(persisted.contains("зафиксированная память"));
}

#[test]
fn malformed_input_reports_error_and_keeps_shell_running() {
    let temp = tempfile::tempdir().unwrap();
    let output = run_shell(
        &temp.path().join("vault"),
        "capture text \"незакрытая строка\nhelp\nquit\n",
        true,
    );
    assert!(output.contains("кавычки не закрыты"));
    assert!(output.contains("Команды (явные"));
    assert!(!output.contains("# незакрытая строка"));
}

#[test]
fn doctor_backup_and_repair_work_while_shell_keeps_a_vault_open() {
    let temp = tempfile::tempdir().unwrap();
    let vault = temp.path().join("vault");
    let backup = temp.path().join("backup");
    let output = run_shell(
        &vault,
        &format!(
            "capture text \"local canonical body\"\ndoctor\nbackup \"{}\"\ndoctor --repair\nlist\nquit\n",
            backup.display()
        ),
        true,
    );
    assert!(!output.contains("ошибка:"), "{output}");
    assert!(!output.contains("index_busy"), "{output}");
    assert!(output.contains("OK [healthy]"), "{output}");
    assert!(output.contains("проверено материалов: 1"), "{output}");
    assert!(output.contains("бэкап:"));
    assert!(output.contains("индекс пересобран"));
    assert!(backup.join("backup-manifest.json").exists());

    let id = output
        .lines()
        .find_map(|line| line.strip_prefix("id: "))
        .expect("capture output should show the material id");
    let reopened = run_shell(&vault, &format!("show {id}\nquit\n"), false);
    assert!(reopened.contains("local canonical body"));
}

fn get_material(vault: &std::path::Path, id: &str) -> serde_json::Value {
    let output = Command::new(env!("CARGO_BIN_EXE_vemi-dev"))
        .arg("--vault")
        .arg(vault)
        .arg("get")
        .arg(id)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn repeat_accept_keeps_one_action_and_its_id() {
    let temp = tempfile::tempdir().unwrap();
    let vault = temp.path().join("vault");
    let captured = run_shell(
        &vault,
        "capture text \"Позвонить куратору завтра\"\nquit\n",
        true,
    );
    let id = captured
        .lines()
        .find_map(|line| line.strip_prefix("id: "))
        .expect("capture must print full material ID");

    let first = run_shell(&vault, &format!("confirm {id} --accept\nquit\n"), true);
    assert!(!first.contains("ошибка:"), "{first}");
    let accepted = get_material(&vault, id);
    assert_eq!(accepted["actions"].as_array().unwrap().len(), 1);
    let action_id = accepted["actions"][0]["id"].clone();

    let second = run_shell(&vault, &format!("confirm {id} --accept\nquit\n"), false);
    assert!(!second.contains("ошибка:"), "{second}");
    let repeated = get_material(&vault, id);
    assert_eq!(repeated["actions"].as_array().unwrap().len(), 1);
    assert_eq!(repeated["actions"][0]["id"], action_id);

    let without_accept = run_shell(&vault, &format!("confirm {id}\nquit\n"), true);
    assert!(!without_accept.contains("ошибка:"), "{without_accept}");
    let preserved = get_material(&vault, id);
    assert_eq!(preserved["actions"].as_array().unwrap().len(), 1);
    assert_eq!(preserved["actions"][0]["id"], action_id);
}

#[test]
fn one_shot_confirm_preserves_accepted_action_and_id() {
    let temp = tempfile::tempdir().unwrap();
    let vault = temp.path().join("vault");
    let captured = run_shell(
        &vault,
        "capture text \"Сдать отчёт до пятницы\"\nquit\n",
        true,
    );
    let id = captured
        .lines()
        .find_map(|line| line.strip_prefix("id: "))
        .expect("capture must print full material ID");
    let accepted = run_shell(&vault, &format!("confirm {id} --accept\nquit\n"), true);
    assert!(!accepted.contains("ошибка:"), "{accepted}");

    let before = get_material(&vault, id);
    assert_eq!(before["actions"].as_array().unwrap().len(), 1);
    let action_id = before["actions"][0]["id"].clone();
    let revision = before["revision"].as_u64().unwrap().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_vemi-dev"))
        .arg("--vault")
        .arg(&vault)
        .arg("confirm")
        .arg(id)
        .arg(&revision)
        .arg("Обновлённая память")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let confirmed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(confirmed["actions"].as_array().unwrap().len(), 1);
    assert_eq!(confirmed["actions"][0]["id"], action_id);
    assert_eq!(confirmed["confirmed"]["text"], "Обновлённая память");

    let reopened = get_material(&vault, id);
    assert_eq!(reopened["actions"].as_array().unwrap().len(), 1);
    assert_eq!(reopened["actions"][0]["id"], action_id);
}
