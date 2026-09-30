//! Правила извлечения кандидатов (M0-5).
//!
//! Детерминированно, без LLM: по ключевым словам и разбору времени решаем,
//! задача это или событие, и заполняем поля. **Precision-first**: если сигналов нет —
//! кандидат не создаётся.

use async_trait::async_trait;
use chrono::{DateTime, Local, NaiveDate};

use crate::error::Result;
use crate::id::Id;
use crate::model::{Candidate, CandidateKind, RawItem};
use crate::ports::{Clock, ExtractionEngine};
use crate::timeparse::{MatchKind, ParseContext, TimeMatch, local_at, parse};

/// Ключевые слова события (нужно «поприсутствовать»).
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

/// Ключевые слова задачи (нужно «сделать»).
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

/// Движок извлечения на чистых правилах.
pub struct RuleEngine<C: Clock> {
    clock: C,
}

impl<C: Clock> RuleEngine<C> {
    /// Создать движок с заданными часами.
    pub fn new(clock: C) -> Self {
        Self { clock }
    }
}

#[async_trait]
impl<C: Clock> ExtractionEngine for RuleEngine<C> {
    async fn extract(&self, item: &RawItem) -> Result<Vec<Candidate>> {
        Ok(extract_rule(&item.text, self.clock.now(), item.id))
    }
}

/// Извлечь кандидатов из текста. `now` — текущий момент (для дисамбигуации).
pub fn extract_rule(text: &str, now: DateTime<Local>, source_item: Id) -> Vec<Candidate> {
    let lower = text.to_lowercase();
    let parsed = parse(text, &ParseContext::new(now));

    let is_task = TASK_KW.iter().any(|k| lower.contains(k));
    let is_event = EVENT_KW.iter().any(|k| lower.contains(k));

    // «до …»/«к …» без точного момента — это дедлайн, а не момент: считаем задачей.
    let deadline_only = parsed
        .as_ref()
        .is_some_and(|p| p.kind == MatchKind::Deadline && p.resolved.is_none());

    // Правила срабатывают только при явном сигнале: слово-задача или слово-событие.
    // Просто дата/время — недостаточно («хорошая погода сегодня» — не задача);
    // неуверенные случаи уходят в LLM-каскад.
    let kind = if is_task {
        CandidateKind::Task
    } else if is_event && !deadline_only {
        CandidateKind::Event
    } else if is_event {
        // событие, но «до/к …» без момента — это дедлайн, значит задача
        CandidateKind::Task
    } else {
        return Vec::new();
    };

    if kind == CandidateKind::Event
        && parsed
            .as_ref()
            .is_none_or(|p| p.resolved.is_none() && p.date.is_none() && p.period.is_none())
    {
        // Событие без времени вообще не создаём — слишком расплывчато.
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
    confidence = confidence.clamp(0.0, 0.9);

    let (due, start, end) = match kind {
        CandidateKind::Task => (deadline_of(&parsed), None, None),
        CandidateKind::Event => {
            let (s, e) = event_window(&parsed, now);
            (None, s, e)
        }
        CandidateKind::Note => (None, None, None),
    };

    vec![Candidate {
        id: Id::new(),
        kind,
        title: clean_title(text),
        due,
        start,
        end,
        period: parsed.as_ref().and_then(|p| p.period),
        confidence,
        alternatives: parsed
            .as_ref()
            .map(|p| p.alternatives.clone())
            .unwrap_or_default(),
        evidence: text.trim().to_string(),
        source_item,
        created_at: now,
    }]
}

/// Ключ кандидата для дедупликации.
///
/// Включает `source_item`: кандидаты из **одного** сообщения схлопываются (правила и
/// LLM не дублируют друг друга), но разные сообщения — никогда, даже при одинаковом
/// заголовке.
pub fn candidate_key(c: &Candidate) -> String {
    format!(
        "{}|{:?}|{}|{}|{}",
        c.source_item,
        c.kind,
        normalize_title(&c.title),
        c.due.map(|d| d.to_string()).unwrap_or_default(),
        c.start.map(|s| s.to_rfc3339()).unwrap_or_default(),
    )
}

/// Нормализация заголовка для сравнения: регистр и пробелы.
fn normalize_title(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Убрать дубликаты, оставив кандидата с наибольшей уверенностью.
pub fn dedup(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut out: Vec<Candidate> = Vec::new();
    for c in candidates {
        let key = candidate_key(&c);
        match index.get(&key) {
            Some(&i) => {
                if c.confidence > out[i].confidence {
                    out[i] = c;
                }
            }
            None => {
                index.insert(key, out.len());
                out.push(c);
            }
        }
    }
    out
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
    now: DateTime<Local>,
) -> (Option<DateTime<Local>>, Option<DateTime<Local>>) {
    let Some(p) = parsed else {
        return (None, None);
    };
    let start = p
        .resolved
        .or_else(|| p.date.and_then(|d| local_at(d, 10, 0)))
        .unwrap_or(now);
    // Конец не выдумываем: если он не задан явно — его нет.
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

/// Убрать префикс без учёта регистра, **сохранив** оригинальный текст.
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
    use chrono::{Local, Timelike};

    fn now() -> DateTime<Local> {
        NaiveDate::from_ymd_opt(2026, 9, 28)
            .unwrap()
            .and_hms_opt(13, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .single()
            .unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn task_with_deadline() {
        let cs = extract_rule("скинь отчёт до пятницы", now(), Id::new());
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].kind, CandidateKind::Task);
        assert_eq!(cs[0].due, Some(d(2026, 10, 2)));
    }

    #[test]
    fn event_with_time() {
        let cs = extract_rule("созвон завтра в 15:00", now(), Id::new());
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].kind, CandidateKind::Event);
        let start = cs[0].start.unwrap();
        assert_eq!(start.date_naive(), d(2026, 9, 29));
        assert_eq!((start.hour(), start.minute()), (15, 0));
        assert!(cs[0].end.is_none(), "конец не задан — не выдумываем");
    }

    #[test]
    fn deadline_before_weekend_is_task() {
        // «до выходных» — дедлайн (задача), а не момент (событие)
        let cs = extract_rule("встретимся до выходных", now(), Id::new());
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].kind, CandidateKind::Task);
        assert_eq!(cs[0].due, Some(d(2026, 10, 4)));
    }

    #[test]
    fn event_without_explicit_end_has_no_end() {
        let cs = extract_rule("встреча в пять", now(), Id::new());
        assert_eq!(cs[0].kind, CandidateKind::Event);
        assert!(cs[0].start.is_some());
        assert!(cs[0].end.is_none());
    }

    #[test]
    fn event_with_colloquial_verb() {
        let cs = extract_rule("давай созвонимся завтра в 15:00", now(), Id::new());
        assert_eq!(cs[0].kind, CandidateKind::Event);
    }

    #[test]
    fn plain_task_without_time() {
        let cs = extract_rule("купить кофе", now(), Id::new());
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].kind, CandidateKind::Task);
        assert_eq!(cs[0].due, None);
    }

    #[test]
    fn weekend_task_uses_period_end() {
        let cs = extract_rule("подготовь отчёт на выходных", now(), Id::new());
        assert_eq!(cs[0].kind, CandidateKind::Task);
        assert_eq!(cs[0].due, Some(d(2026, 10, 4)));
        assert!(cs[0].period.is_some());
    }

    #[test]
    fn ambiguity_is_surfaced() {
        let n = d(2026, 9, 28)
            .and_hms_opt(21, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .single()
            .unwrap();
        let cs = extract_rule("встреча в восемь", n, Id::new());
        assert!(cs[0].alternatives.len() == 1);
    }

    #[test]
    fn no_signal_no_candidate() {
        let cs = extract_rule("просто болтаем о жизни", now(), Id::new());
        assert!(cs.is_empty());
    }

    #[test]
    fn filler_stripped_and_case_preserved() {
        let cs = extract_rule("напомни позвонить Ивану", now(), Id::new());
        assert_eq!(cs[0].title, "Позвонить Ивану", "регистр имён сохраняется");
    }

    #[tokio::test]
    async fn uses_clock_port() {
        use crate::testkit::FakeClock;
        let engine = RuleEngine::new(FakeClock::new(now()));
        let item = RawItem {
            id: Id::new(),
            source: crate::model::SourceKind::Telegram,
            external_id: None,
            text: "созвон завтра в 15:00".into(),
            attachments: vec![],
            chat_ref: None,
            received_at: now(),
        };
        let cs = engine.extract(&item).await.unwrap();
        assert_eq!(cs[0].kind, CandidateKind::Event);
    }
}
