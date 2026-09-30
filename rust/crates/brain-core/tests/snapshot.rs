//! Snapshot-тест извлечения (M0-14).
//!
//! Прогоняет корпус фраз (`tests/data/phrases.txt`) и сравнивает стабильную
//! проекцию результата с эталоном (`tests/data/extraction.snapshot.json`).
//!
//! Перегенерировать эталон: `UPDATE_SNAPSHOTS=1 cargo test -p brain-core --test snapshot`.

use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, Local, NaiveDate};
use serde_json::{Value, json};

use brain_core::extract::extract_rule;
use brain_core::id::Id;
use brain_core::model::{Candidate, CandidateKind};

fn now() -> DateTime<Local> {
    NaiveDate::from_ymd_opt(2026, 9, 28)
        .unwrap()
        .and_hms_opt(13, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .single()
        .unwrap()
}

fn data_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(name)
}

fn phrases() -> Vec<String> {
    fs::read_to_string(data_path("phrases.txt"))
        .expect("phrases.txt")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

fn kind_str(kind: CandidateKind) -> &'static str {
    match kind {
        CandidateKind::Task => "task",
        CandidateKind::Event => "event",
        CandidateKind::Note => "note",
    }
}

fn stamp(dt: DateTime<Local>) -> String {
    dt.format("%Y-%m-%d %H:%M").to_string()
}

fn project(c: &Candidate) -> Value {
    json!({
        "kind": kind_str(c.kind),
        "title": c.title,
        "due": c.due.map(|d| d.to_string()),
        "start": c.start.map(stamp),
        "end": c.end.map(stamp),
        "period": c.period.map(|p| format!("{}..{}", p.start, p.end)),
        "confidence": (c.confidence * 1000.0).round() / 1000.0,
        "alternatives": c.alternatives.iter().copied().map(stamp).collect::<Vec<_>>(),
        "evidence": c.evidence,
    })
}

fn snapshot() -> String {
    let entries: Vec<Value> = phrases()
        .iter()
        .map(|phrase| {
            let candidates: Vec<Value> = extract_rule(phrase, now(), Id::new())
                .iter()
                .map(project)
                .collect();
            json!({ "phrase": phrase, "candidates": candidates })
        })
        .collect();
    serde_json::to_string_pretty(&Value::Array(entries)).expect("сериализация снимка")
}

#[test]
fn extraction_snapshot() {
    let actual = snapshot();
    let path = data_path("extraction.snapshot.json");

    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        fs::write(&path, format!("{actual}\n")).expect("запись снимка");
        eprintln!("снимок обновлён: {}", path.display());
        return;
    }

    let expected = fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        actual.trim(),
        expected.trim(),
        "снимок извлечения изменился. Если это намеренно — перегенерируй:\n\
         UPDATE_SNAPSHOTS=1 cargo test -p brain-core --test snapshot"
    );
}
