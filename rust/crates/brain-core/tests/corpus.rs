//! Корпус реальных русских фраз — регрессия правил извлечения (M0-14).
//!
//! Каждый случай: что должно быть извлечено из фразы при фиксированном «сейчас»
//! (понедельник, 28 сентября 2026, 13:00).

use chrono::{DateTime, Local, NaiveDate};

use brain_core::extract::extract_rule;
use brain_core::id::Id;
use brain_core::model::CandidateKind;

fn now() -> DateTime<Local> {
    NaiveDate::from_ymd_opt(2026, 9, 28)
        .unwrap()
        .and_hms_opt(13, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .single()
        .unwrap()
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn stamp(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> DateTime<Local> {
    day(y, m, d)
        .and_hms_opt(hh, mm, 0)
        .unwrap()
        .and_local_timezone(Local)
        .single()
        .unwrap()
}

#[derive(Debug)]
struct Case {
    text: &'static str,
    kind: Option<CandidateKind>,
    due: Option<NaiveDate>,
    start: Option<DateTime<Local>>,
}

fn c(text: &'static str, kind: CandidateKind, due: Option<NaiveDate>) -> Case {
    Case {
        text,
        kind: Some(kind),
        due,
        start: None,
    }
}

fn event(text: &'static str, start: DateTime<Local>) -> Case {
    Case {
        text,
        kind: Some(CandidateKind::Event),
        due: None,
        start: Some(start),
    }
}

fn nothing(text: &'static str) -> Case {
    Case {
        text,
        kind: None,
        due: None,
        start: None,
    }
}

#[test]
fn corpus_of_russian_phrases() {
    let cases = [
        // Задачи с дедлайном.
        c(
            "скинь отчёт до пятницы",
            CandidateKind::Task,
            Some(day(2026, 10, 2)),
        ),
        c(
            "встретимся до выходных",
            CandidateKind::Task,
            Some(day(2026, 10, 4)),
        ),
        c(
            "подготовь отчёт на выходных",
            CandidateKind::Task,
            Some(day(2026, 10, 4)),
        ),
        c(
            "напомни через 2 часа позвонить маме",
            CandidateKind::Task,
            Some(day(2026, 9, 28)),
        ),
        c(
            "21-го октября сдать проект",
            CandidateKind::Task,
            Some(day(2026, 10, 21)),
        ),
        // Задачи без срока.
        c("купить кофе", CandidateKind::Task, None),
        c("напомни позвонить Ивану", CandidateKind::Task, None),
        c("будильник пол шестого", CandidateKind::Task, None),
        // События с временем.
        event("созвон завтра в 15:00", stamp(2026, 9, 29, 15, 0)),
        event("встреча в четверг в 10:00", stamp(2026, 10, 1, 10, 0)),
        event("давай созвонимся завтра в 15:00", stamp(2026, 9, 29, 15, 0)),
        event(
            "встреча двадцать первого октября в 10:00",
            stamp(2026, 10, 21, 10, 0),
        ),
        // Не кандидаты (важно для precision).
        nothing("пришли 2 документа"),
        nothing("у меня 5 задач"),
        nothing("просто болтаем о жизни"),
        nothing("хорошая погода сегодня"),
        nothing("первое ноября"),
    ];

    let mut failures: Vec<String> = Vec::new();
    for case in &cases {
        let found = extract_rule(case.text, now(), Id::new());
        match case.kind {
            None => {
                if !found.is_empty() {
                    failures.push(format!(
                        "«{}»: ожидалось ничего, получено {:?}",
                        case.text,
                        found.iter().map(|x| x.kind).collect::<Vec<_>>()
                    ));
                }
            }
            Some(expected_kind) => {
                if found.len() != 1 {
                    failures.push(format!(
                        "«{}»: ожидался 1 кандидат, получено {}",
                        case.text,
                        found.len()
                    ));
                    continue;
                }
                let cand = &found[0];
                if cand.kind != expected_kind {
                    failures.push(format!(
                        "«{}»: вид {:?}, ожидался {:?}",
                        case.text, cand.kind, expected_kind
                    ));
                }
                if cand.due != case.due {
                    failures.push(format!(
                        "«{}»: дедлайн {:?}, ожидался {:?}",
                        case.text, cand.due, case.due
                    ));
                }
                if cand.start != case.start {
                    failures.push(format!(
                        "«{}»: начало {:?}, ожидалось {:?}",
                        case.text, cand.start, case.start
                    ));
                }
            }
        }
    }

    assert!(
        failures.is_empty(),
        "корпус провален ({} из {}):\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
