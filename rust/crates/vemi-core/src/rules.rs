//! Deterministic local extraction rules (ported from the archived M0 `extract`).
//!
//! Rules-then-LLM: this engine only applies explicit signals (a task or event keyword
//! plus parsed time) and never invents data. **Precision-first**: with no signal there is
//! no action. Pure and I/O-free.

use crate::id::Id;
use crate::model::{ActionKind, Analysis, DerivedAction};
use crate::timeparse::{MatchKind, ParseContext, TimeMatch, parse, utc_at};
use chrono::{DateTime, NaiveDate, Utc};

/// Honest provider label for the local rules engine (no model, no quality claims).
pub const PROVIDER: &str = "rules: local (no model)";

/// Keywords that signal an event (one must "attend").
const EVENT_KW: &[&str] = &[
    "созвон",
    "созвонимся",
    "созвониться",
    "встреча",
    "встретимся",
    "встретиться",
    "митинг",
    "заседание",
    "собрание",
    "вебинар",
    "конференц",
    "интервью",
    "собеседование",
    "презентация",
    "лекция",
    "семинар",
    "день рождения",
];

/// Keywords that signal a task (something must be "done").
const TASK_KW: &[&str] = &[
    "напомни",
    "напомнить",
    "скинь",
    "скинуть",
    "отправь",
    "отправить",
    "сделай",
    "сделать",
    "подготовь",
    "подготовить",
    "позвони",
    "позвонить",
    "оплати",
    "оплатить",
    "закажи",
    "купи",
    "купить",
    "запиши",
    "записаться",
    "дедлайн",
    "сдать",
    "сдай",
    "проверь",
    "уточни",
    "напиши",
    "заполни",
    "распечатай",
    "будильник",
];

const FILLERS: &[&str] = &[
    "напомни",
    "напомнить",
    "пожалуйста",
    "надо",
    "нужно",
    "давай",
    "давайте",
    "кстати",
];

/// Analyze text locally and return suggestions (empty when no signal).
pub fn analyze(text: &str, now: DateTime<Utc>, material_id: Id) -> Analysis {
    Analysis {
        provider: PROVIDER.into(),
        suggested_actions: extract_actions(text, now, material_id),
        ..Default::default()
    }
}

/// Extract suggested actions from text. `now` disambiguates relative/ambiguous dates.
pub fn extract_actions(text: &str, now: DateTime<Utc>, material_id: Id) -> Vec<DerivedAction> {
    let lower = text.to_lowercase();
    let parsed = parse(text, &ParseContext::new(now));

    let is_task = TASK_KW.iter().any(|k| lower.contains(k));
    let is_event = EVENT_KW.iter().any(|k| lower.contains(k));

    // «до …»/«к …» with no exact instant is a deadline, not an instant → task.
    let deadline_only = parsed
        .as_ref()
        .is_some_and(|p| p.kind == MatchKind::Deadline && p.resolved.is_none());

    // Rules fire only with an explicit signal (a task or event keyword). A bare date is
    // not enough («хорошая погода сегодня» is not a task).
    let kind = if is_task {
        ActionKind::Task
    } else if is_event && !deadline_only {
        ActionKind::Event
    } else if is_event {
        ActionKind::Task
    } else {
        return Vec::new();
    };

    if kind == ActionKind::Event
        && parsed
            .as_ref()
            .is_none_or(|p| p.resolved.is_none() && p.date.is_none() && p.period.is_none())
    {
        // An event with no time at all is too vague to propose.
        return Vec::new();
    }

    let mut confidence: f64 = 0.5;
    if is_task || is_event {
        confidence += 0.2;
    }
    if parsed.is_some() {
        confidence += 0.2;
    }
    if parsed.as_ref().is_some_and(|p| p.ambiguous) {
        confidence -= 0.15;
    }
    let confidence = (confidence.clamp(0.0, 0.9) * 100.0).round() as u8;

    let (due, start, end) = match kind {
        ActionKind::Task => (deadline_of(&parsed), None, None),
        ActionKind::Event => {
            let (s, e) = event_window(&parsed, now);
            (None, s, e)
        }
        ActionKind::Note => (None, None, None),
    };

    vec![DerivedAction {
        id: Id::new(),
        material_id,
        kind,
        title: clean_title(text),
        due,
        start,
        end,
        confidence,
        evidence: text.trim().to_string(),
    }]
}

fn deadline_of(parsed: &Option<TimeMatch>) -> Option<NaiveDate> {
    match parsed {
        Some(TimeMatch {
            period: Some(p), ..
        }) => Some(p.end),
        Some(TimeMatch { date: Some(d), .. }) => Some(*d),
        _ => None,
    }
}

fn event_window(
    parsed: &Option<TimeMatch>,
    now: DateTime<Utc>,
) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    let Some(p) = parsed else {
        return (None, None);
    };
    let start = p
        .resolved
        .or_else(|| p.date.and_then(|d| utc_at(d, 10, 0)))
        .unwrap_or(now);
    // Do not invent an end: if it was not given, there is none.
    (Some(start), None)
}

fn clean_title(text: &str) -> String {
    let mut s = text
        .trim()
        .trim_matches(|c: char| c == '-' || c == '—' || c == ',')
        .trim();
    loop {
        let mut changed = false;
        for filler in FILLERS {
            if let Some(rest) = strip_prefix_ci(s, filler)
                && (rest.is_empty() || rest.starts_with(char::is_whitespace))
            {
                s = rest.trim_start();
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }
    capitalize_first(s)
}

/// Strip a prefix case-insensitively, **keeping** the original text.
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    (head.to_lowercase() == prefix).then(|| &s[prefix.len()..])
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    /// Monday, 28 September 2026, 13:00 UTC.
    fn now() -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 9, 28)
            .unwrap()
            .and_hms_opt(13, 0, 0)
            .unwrap()
            .and_utc()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn task_with_deadline() {
        let a = extract_actions("скинь отчёт до пятницы", now(), Id::new());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, ActionKind::Task);
        assert_eq!(a[0].due, Some(d(2026, 10, 2)));
        assert!(a[0].confidence > 0);
    }

    #[test]
    fn event_with_time() {
        let a = extract_actions("созвон завтра в 15:00", now(), Id::new());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, ActionKind::Event);
        let start = a[0].start.unwrap();
        assert_eq!(start.date_naive(), d(2026, 9, 29));
        assert_eq!((start.hour(), start.minute()), (15, 0));
        assert!(a[0].end.is_none(), "no explicit end — do not invent one");
    }

    #[test]
    fn deadline_before_weekend_is_task() {
        let a = extract_actions("встретимся до выходных", now(), Id::new());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, ActionKind::Task);
        assert_eq!(a[0].due, Some(d(2026, 10, 4)));
    }

    #[test]
    fn event_without_explicit_end_has_no_end() {
        let a = extract_actions("встреча в пять", now(), Id::new());
        assert_eq!(a[0].kind, ActionKind::Event);
        assert!(a[0].start.is_some());
        assert!(a[0].end.is_none());
    }

    #[test]
    fn event_with_colloquial_verb() {
        let a = extract_actions("давай созвонимся завтра в 15:00", now(), Id::new());
        assert_eq!(a[0].kind, ActionKind::Event);
    }

    #[test]
    fn plain_task_without_time() {
        let a = extract_actions("купить кофе", now(), Id::new());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, ActionKind::Task);
        assert_eq!(a[0].due, None);
    }

    #[test]
    fn weekend_task_uses_period_end() {
        let a = extract_actions("подготовь отчёт на выходных", now(), Id::new());
        assert_eq!(a[0].kind, ActionKind::Task);
        assert_eq!(a[0].due, Some(d(2026, 10, 4)));
    }

    #[test]
    fn no_signal_no_action() {
        assert!(extract_actions("просто болтаем о жизни", now(), Id::new()).is_empty());
        assert!(extract_actions("хорошая погода сегодня", now(), Id::new()).is_empty());
    }

    #[test]
    fn filler_stripped_and_case_preserved() {
        let a = extract_actions("напомни позвонить Ивану", now(), Id::new());
        assert_eq!(a[0].title, "Позвонить Ивану", "name case is preserved");
    }

    #[test]
    fn analyze_reports_honest_provider() {
        let analysis = analyze("скинь отчёт до пятницы", now(), Id::new());
        assert_eq!(analysis.provider, PROVIDER);
        assert_eq!(analysis.suggested_actions.len(), 1);
    }
}
