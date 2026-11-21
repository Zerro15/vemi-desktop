//! Deterministic local extraction rules (ported from the archived M0 `extract`).
//!
//! Rules-then-LLM: this engine only applies explicit signals (a task or event keyword
//! plus parsed time) and never invents data. **Precision-first**: with no signal there is
//! no action. Pure and I/O-free.

use crate::id::Id;
use crate::model::{ActionKind, Analysis, DerivedAction};
use crate::timeparse::{MatchKind, ParseContext, TimeMatch, parse, task_calendar_deadline, utc_at};
use chrono::{DateTime, Local, NaiveDate, Utc};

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

/// Calendar used for relative task deadlines. Event suggestions use the UTC clock.
#[derive(Debug, Clone, Copy)]
pub enum TaskCalendar {
    Utc,
    SystemLocal,
}

impl TaskCalendar {
    fn date_at(self, instant: DateTime<Utc>) -> NaiveDate {
        match self {
            Self::Utc => instant.date_naive(),
            Self::SystemLocal => instant.with_timezone(&Local).date_naive(),
        }
    }
}

/// Analyze text locally using the UTC calendar.
pub fn analyze(text: &str, now: DateTime<Utc>, material_id: Id) -> Analysis {
    analyze_with_task_calendar(text, now, material_id, TaskCalendar::Utc)
}

/// Analyze text locally using the selected calendar for relative task deadlines.
pub fn analyze_with_task_calendar(
    text: &str,
    now: DateTime<Utc>,
    material_id: Id,
    calendar: TaskCalendar,
) -> Analysis {
    Analysis {
        provider: PROVIDER.into(),
        suggested_actions: extract_actions_with_task_calendar(text, now, material_id, |instant| {
            calendar.date_at(instant)
        }),
        ..Default::default()
    }
}

/// Extract suggested actions from text. `now` disambiguates relative/ambiguous dates.
///
/// Recall-oriented: a task/event keyword is **not** required. A named subject plus a
/// concrete time becomes an event; an infinitive phrase becomes a task. Certainty is
/// expressed through `confidence` (keyword + concrete time → high, fragmentary phrases
/// → low) instead of dropping the suggestion.
pub fn extract_actions(text: &str, now: DateTime<Utc>, material_id: Id) -> Vec<DerivedAction> {
    extract_actions_with_task_calendar(text, now, material_id, |instant| instant.date_naive())
}

fn extract_actions_with_task_calendar(
    text: &str,
    now: DateTime<Utc>,
    material_id: Id,
    task_date_at: impl Fn(DateTime<Utc>) -> NaiveDate,
) -> Vec<DerivedAction> {
    let lower = text.to_lowercase();
    let parsed = parse(text, &ParseContext::new(now));

    let is_task = TASK_KW.iter().any(|k| lower.contains(k));
    let is_event = EVENT_KW.iter().any(|k| lower.contains(k));
    let looks_like_task = looks_like_task(text);
    if subject_words(text, &parsed).is_empty() {
        // Nothing to name besides the time («завтра в 5»).
        return Vec::new();
    }

    // «до …»/«к …» with no exact instant is a deadline, not an instant → task.
    let deadline_only = parsed
        .as_ref()
        .is_some_and(|p| p.kind == MatchKind::Deadline && p.resolved.is_none());

    let kind = if is_task {
        ActionKind::Task
    } else if is_event && !deadline_only {
        ActionKind::Event
    } else if is_event || deadline_only || looks_like_task {
        ActionKind::Task
    } else if parsed.is_some() {
        // A named subject plus any time is most likely an event/appointment.
        ActionKind::Event
    } else {
        return Vec::new();
    };

    if kind == ActionKind::Event && parsed.is_none() {
        // An event with no time at all is too vague to propose.
        return Vec::new();
    }

    let keyword_signal = is_task || is_event;
    let ambiguous = parsed.as_ref().is_some_and(|p| p.ambiguous);
    let specific = parsed.as_ref().is_some_and(|p| p.specific);
    let mut confidence: f64 = 0.5;
    if keyword_signal {
        confidence += 0.25;
    }
    if parsed.is_some() {
        confidence += 0.2;
    }
    if specific && !ambiguous {
        confidence += 0.1;
    }
    if ambiguous {
        confidence -= 0.15;
    }
    if parsed.is_some() && !specific {
        // Only a relative day («сегодня») or a bare daypart («вечером») — vague.
        confidence -= 0.2;
    }
    if looks_like_task && !keyword_signal {
        confidence += 0.1;
    }
    let confidence = (confidence.clamp(0.0, 0.9) * 100.0).round() as u8;

    let (due, start, end) = match kind {
        ActionKind::Task => (deadline_of(parsed.as_ref(), now, task_date_at), None, None),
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
        title: derive_title(text, &parsed),
        due,
        start,
        end,
        confidence,
        evidence: text.trim().to_string(),
    }]
}

fn deadline_of(
    parsed: Option<&TimeMatch>,
    now: DateTime<Utc>,
    task_date_at: impl Fn(DateTime<Utc>) -> NaiveDate,
) -> Option<NaiveDate> {
    let parsed = parsed?;
    if parsed.kind == MatchKind::Relative {
        return parsed.resolved.map(task_date_at);
    }
    task_calendar_deadline(parsed, now.date_naive(), task_date_at(now))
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

/// Words left after removing the time expression and filler words. Empty means there is
/// nothing to name (the text was only a time, e.g. «завтра в 5»).
fn subject_words(text: &str, parsed: &Option<TimeMatch>) -> Vec<String> {
    let consumed: std::collections::HashSet<usize> = parsed
        .as_ref()
        .map(|p| p.consumed.iter().copied().collect())
        .unwrap_or_default();
    crate::timeparse::tokenize_pairs(text)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !consumed.contains(i))
        .map(|(_, (original, _))| {
            original
                .trim_matches(|c: char| matches!(c, '-' | '—' | ',' | ';' | ':' | '.'))
                .to_string()
        })
        .filter(|w| !w.is_empty() && !FILLERS.contains(&w.to_lowercase().as_str()))
        .collect()
}

/// Title = the text without the time expression and filler words.
///
/// For an event this is the event name («Встреча завтра в 5» → «Встреча»); for a task —
/// what has to be done without the deadline («скинь отчёт до пятницы» → «Скинь отчёт»).
fn derive_title(text: &str, parsed: &Option<TimeMatch>) -> String {
    capitalize_first(&subject_words(text, parsed).join(" "))
}

/// Rough infinitive detector for tasks that have no entry in [`TASK_KW`]
/// («Написать маме», «Погулять с собакой»).
fn looks_like_task(text: &str) -> bool {
    text.split_whitespace().any(|w| {
        let word = w
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        word.chars().count() >= 5
            && (word.ends_with("ть") || word.ends_with("ти") || word.ends_with("ться"))
    })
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
    use chrono::{FixedOffset, Timelike};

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
    fn task_tomorrow_uses_local_calendar_across_month_and_year() {
        let text = "Позвонить Ивану завтра в 15:00";
        let material_id = Id::new();
        for (now, offset, local_due, utc_due) in [
            (
                utc_at(d(2026, 1, 31), 20, 0).unwrap(),
                FixedOffset::east_opt(5 * 3600).unwrap(),
                d(2026, 2, 2),
                d(2026, 2, 1),
            ),
            (
                utc_at(d(2027, 1, 1), 1, 0).unwrap(),
                FixedOffset::west_opt(5 * 3600).unwrap(),
                d(2027, 1, 1),
                d(2027, 1, 2),
            ),
        ] {
            let actions = extract_actions_with_task_calendar(text, now, material_id, |instant| {
                instant.with_timezone(&offset).date_naive()
            });
            let [task] = actions.as_slice() else {
                panic!("expected exactly one task");
            };
            assert_eq!(task.kind, ActionKind::Task);
            assert_eq!(task.title, "Позвонить Ивану");
            assert_eq!(task.due, Some(local_due));
            assert_eq!((task.start, task.end), (None, None));
            assert_eq!(task.evidence, text);
            assert_eq!(
                analyze(text, now, material_id).suggested_actions[0].due,
                Some(utc_due)
            );
        }
    }

    #[test]
    fn task_weekday_and_weekend_use_local_calendar() {
        let offset = FixedOffset::east_opt(5 * 3600).unwrap();
        for (text, utc_day, local_due, utc_due) in [
            (
                "подготовь отчёт на выходных",
                26,
                d(2026, 10, 4),
                d(2026, 9, 27),
            ),
            (
                "скинь отчёт до понедельника",
                28,
                d(2026, 10, 5),
                d(2026, 9, 28),
            ),
        ] {
            let now = utc_at(d(2026, 9, utc_day), 22, 0).unwrap();
            let actions = extract_actions_with_task_calendar(text, now, Id::new(), |instant| {
                instant.with_timezone(&offset).date_naive()
            });
            assert_eq!(actions[0].kind, ActionKind::Task);
            assert_eq!(actions[0].due, Some(local_due));
            assert_eq!(extract_actions(text, now, Id::new())[0].due, Some(utc_due));
        }
    }

    #[test]
    fn task_tomorrow_and_elapsed_hours_across_dst() {
        // Model the fall-back transition in New York without reading the host timezone.
        let transition = utc_at(d(2026, 11, 1), 6, 0).unwrap();
        let now = utc_at(d(2026, 11, 1), 4, 30).unwrap();
        let local_date_at = |instant: DateTime<Utc>| {
            let hours = if instant < transition { 4 } else { 5 };
            instant
                .with_timezone(&FixedOffset::west_opt(hours * 3600).unwrap())
                .date_naive()
        };
        for (text, due) in [
            ("Позвонить Ивану завтра", d(2026, 11, 2)),
            // After 24 elapsed hours it is still November 1 locally (23:30).
            ("Позвонить Ивану через 24 часа", d(2026, 11, 1)),
        ] {
            let actions = extract_actions_with_task_calendar(text, now, Id::new(), local_date_at);
            assert_eq!(actions[0].due, Some(due));
            assert_eq!((actions[0].start, actions[0].end), (None, None));
        }
    }

    #[test]
    fn task_calendar_preserves_explicit_dates_and_exact_event_hour_in_utc() {
        let now = utc_at(d(2026, 12, 31), 22, 0).unwrap();
        let offset = FixedOffset::east_opt(5 * 3600).unwrap();
        let extract = |text| {
            extract_actions_with_task_calendar(text, now, Id::new(), |instant| {
                instant.with_timezone(&offset).date_naive()
            })
        };
        for text in [
            "Позвонить Ивану 31.12.2026 в 15:00",
            "Позвонить Ивану 31.12 в 15:00",
        ] {
            let actions = extract(text);
            assert_eq!(actions[0].due, Some(d(2026, 12, 31)));
        }

        for text in ["Созвон завтра в 15:00", "Созвон 01.01.2027 в 15:00"] {
            let actions = extract(text);
            assert_eq!(actions[0].kind, ActionKind::Event);
            assert_eq!(actions[0].start, utc_at(d(2027, 1, 1), 15, 0));
            assert_eq!((actions[0].due, actions[0].end), (None, None));
        }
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
    fn no_time_no_action() {
        assert!(extract_actions("просто болтаем о жизни", now(), Id::new()).is_empty());
    }

    #[test]
    fn vague_date_is_low_confidence_event() {
        let a = extract_actions("хорошая погода сегодня", now(), Id::new());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, ActionKind::Event);
        assert!(
            a[0].confidence <= 50,
            "fragmentary phrases stay low: {}",
            a[0].confidence
        );
    }

    #[test]
    fn generic_event_without_keyword() {
        let a = extract_actions("Ужин с Машей завтра в 19:00", now(), Id::new());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, ActionKind::Event);
        assert_eq!(a[0].title, "Ужин с Машей");
        assert!(
            a[0].confidence >= 80,
            "concrete time → high confidence: {}",
            a[0].confidence
        );
    }

    #[test]
    fn generic_task_by_infinitive() {
        let a = extract_actions("Написать маме завтра в 15:00", now(), Id::new());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, ActionKind::Task);
        assert_eq!(a[0].title, "Написать маме");
    }

    #[test]
    fn timeframe_only_has_no_subject() {
        assert!(extract_actions("завтра в 5", now(), Id::new()).is_empty());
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

    #[test]
    fn event_title_drops_time_expression() {
        let a = extract_actions("Встреча завтра в 5", now(), Id::new());
        assert_eq!(a[0].kind, ActionKind::Event);
        assert_eq!(a[0].title, "Встреча");
    }

    #[test]
    fn event_title_drops_explicit_datetime() {
        let a = extract_actions("встреча в четверг в 15:00", now(), Id::new());
        assert_eq!(a[0].title, "Встреча");
    }

    #[test]
    fn task_title_drops_deadline() {
        let a = extract_actions("скинь отчёт до пятницы", now(), Id::new());
        assert_eq!(a[0].kind, ActionKind::Task);
        assert_eq!(a[0].title, "Скинь отчёт");
    }

    #[test]
    fn task_title_drops_weekend_period() {
        let a = extract_actions("подготовь отчёт на выходных", now(), Id::new());
        assert_eq!(a[0].title, "Подготовь отчёт");
    }

    #[test]
    fn title_keeps_object_after_time() {
        let a = extract_actions("позвонить в 15:00 Ивану", now(), Id::new());
        assert_eq!(a[0].title, "Позвонить Ивану");
    }

    #[test]
    fn title_without_time_is_unchanged() {
        let a = extract_actions("напомни позвонить Ивану", now(), Id::new());
        assert_eq!(a[0].title, "Позвонить Ивану");
    }
}
