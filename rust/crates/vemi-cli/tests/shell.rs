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
