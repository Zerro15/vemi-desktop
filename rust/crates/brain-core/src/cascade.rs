//! Каскад извлечения (M0-6): **правила первыми, LLM — только при неуверенности.**
//!
//! Экономит локальную модель: если правила уверены, инференс не вызывается вовсе.
//! При `NoopInference` каскад равен чистым правилам.

use async_trait::async_trait;
use chrono::{DateTime, Local, NaiveDate};
use serde::Deserialize;

use crate::error::{DomainError, Result};
use crate::extract::{candidate_key, dedup};
use crate::id::Id;
use crate::model::{Candidate, CandidateKind, RawItem};
use crate::ports::{ExtractionEngine, Inference, InferenceRequest};

/// Порог уверенности, ниже которого спрашиваем модель.
pub const DEFAULT_LLM_THRESHOLD: f64 = 0.75;

/// Движок-каскад: сначала правила, при неуверенности — инференс.
pub struct CascadeEngine<E, I> {
    rules: E,
    inference: I,
    threshold: f64,
}

impl<E, I> CascadeEngine<E, I> {
    /// Собрать каскад из движка правил и модели.
    pub fn new(rules: E, inference: I) -> Self {
        Self {
            rules,
            inference,
            threshold: DEFAULT_LLM_THRESHOLD,
        }
    }

    /// Изменить порог обращения к модели.
    pub fn with_threshold(mut self, threshold: f64) -> Self {
        self.threshold = threshold;
        self
    }
}

#[derive(Debug, Deserialize)]
struct LlmResponse {
    #[serde(default)]
    candidates: Vec<LlmCandidate>,
}

#[derive(Debug, Deserialize)]
struct LlmCandidate {
    kind: String,
    title: String,
    #[serde(default)]
    due: Option<String>,
    #[serde(default)]
    start: Option<String>,
    #[serde(default)]
    confidence: Option<f64>,
}

const SYSTEM_PROMPT: &str = "\
Ты извлекаешь из сообщения задачи и события. Отвечай СТРОГО JSON:
{\"candidates\":[{\"kind\":\"task|event|note\",\"title\":\"кратко\",\"due\":\"YYYY-MM-DD|null\",\"start\":\"RFC3339|null\",\"confidence\":0.0}]}.
Задача — то, что надо сделать (есть дедлайн). Событие — то, где надо поприсутствовать (есть время).
Если ничего нет — {\"candidates\":[]}.";

#[async_trait]
impl<E: ExtractionEngine, I: Inference> ExtractionEngine for CascadeEngine<E, I> {
    async fn extract(&self, item: &RawItem) -> Result<Vec<Candidate>> {
        let candidates = self.rules.extract(item).await?;
        let unsure =
            candidates.is_empty() || candidates.iter().any(|c| c.confidence < self.threshold);
        if !unsure {
            return Ok(candidates);
        }

        let mut merged = candidates;
        if let Ok(more) = self.ask_llm(item).await {
            merge(&mut merged, more);
        }
        Ok(dedup(merged))
    }
}

impl<E, I> CascadeEngine<E, I> {
    async fn ask_llm(&self, item: &RawItem) -> Result<Vec<Candidate>>
    where
        I: Inference,
    {
        let request = InferenceRequest {
            system: Some(SYSTEM_PROMPT.to_string()),
            prompt: item.text.clone(),
        };
        let response = self.inference.complete(request).await?;
        let json = extract_json(&response.text)
            .ok_or_else(|| DomainError::Inference("в ответе модели нет JSON".into()))?;
        let parsed: LlmResponse = serde_json::from_str(json)
            .map_err(|e| DomainError::Inference(format!("не разобрал JSON модели: {e}")))?;
        Ok(parsed
            .candidates
            .into_iter()
            .filter_map(|c| to_candidate(c, item))
            .collect())
    }
}

fn merge(existing: &mut Vec<Candidate>, incoming: Vec<Candidate>) {
    for c in incoming {
        let key = candidate_key(&c);
        match existing.iter().position(|e| candidate_key(e) == key) {
            Some(i) => {
                if c.confidence > existing[i].confidence {
                    existing[i] = c;
                }
            }
            None => existing.push(c),
        }
    }
}

fn to_candidate(c: LlmCandidate, item: &RawItem) -> Option<Candidate> {
    if c.title.trim().is_empty() {
        return None;
    }
    let kind = match c.kind.as_str() {
        "event" => CandidateKind::Event,
        "note" => CandidateKind::Note,
        _ => CandidateKind::Task,
    };
    let due = c
        .due
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
    let start = c
        .start
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Local));

    // Событие без времени бесполезно — не создаём.
    if kind == CandidateKind::Event && start.is_none() {
        return None;
    }

    Some(Candidate {
        id: Id::new(),
        kind,
        title: c.title.trim().to_string(),
        due,
        start,
        end: None,
        period: None,
        confidence: c.confidence.unwrap_or(0.6).clamp(0.0, 0.9),
        alternatives: vec![],
        evidence: item.text.trim().to_string(),
        source_item: item.id,
        created_at: item.received_at,
    })
}

fn extract_json(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end <= start {
        return None;
    }
    Some(&s[start..=end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::RuleEngine;
    use crate::inference::NoopInference;
    use crate::model::SourceKind;
    use crate::testkit::{FakeClock, FixedInference, RecordingInference};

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

    fn item(text: &str) -> RawItem {
        RawItem {
            id: Id::new(),
            source: SourceKind::Telegram,
            external_id: None,
            text: text.into(),
            attachments: vec![],
            chat_ref: None,
            received_at: now(),
        }
    }

    #[tokio::test]
    async fn noop_inference_matches_rules() {
        let engine = CascadeEngine::new(RuleEngine::new(FakeClock::new(now())), NoopInference);
        let cs = engine
            .extract(&item("созвон завтра в 15:00"))
            .await
            .unwrap();
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].kind, CandidateKind::Event);
    }

    #[tokio::test]
    async fn llm_not_asked_when_rules_confident() {
        let engine = CascadeEngine::new(
            RuleEngine::new(FakeClock::new(now())),
            RecordingInference::new("{}"),
        );
        let _ = engine
            .extract(&item("скинь отчёт до пятницы"))
            .await
            .unwrap();
        assert_eq!(
            engine.inference.call_count(),
            0,
            "правила уверены — LLM не нужен"
        );
    }

    #[tokio::test]
    async fn llm_asked_when_unsure_and_merges() {
        let json = r#"{"candidates":[{"kind":"task","title":"оплатить счёт","due":"2026-10-05","confidence":0.8}]}"#;
        let engine = CascadeEngine::new(
            RuleEngine::new(FakeClock::new(now())),
            FixedInference::new(json),
        );
        let cs = engine
            .extract(&item("надо не забыть про счёт"))
            .await
            .unwrap();
        assert!(
            cs.iter()
                .any(|c| c.title.to_lowercase().contains("счёт") && c.due == Some(d(2026, 10, 5)))
        );
    }

    #[test]
    fn dedup_prefers_higher_confidence() {
        let source = Id::new(); // кандидаты из одного сообщения
        let make = |title: &str, confidence: f64| Candidate {
            id: Id::new(),
            kind: CandidateKind::Task,
            title: title.into(),
            due: None,
            start: None,
            end: None,
            period: None,
            confidence,
            alternatives: vec![],
            evidence: "…".into(),
            source_item: source,
            created_at: now(),
        };
        let out = dedup(vec![
            make("Позвонить маме", 0.5),
            make("позвонить маме", 0.8), // тот же ключ (нормализация регистра)
        ]);
        assert_eq!(out.len(), 1);
        assert!((out[0].confidence - 0.8).abs() < f64::EPSILON);

        // Разные сообщения с одинаковым заголовком не схлопываются.
        let other = Candidate {
            id: Id::new(),
            kind: CandidateKind::Task,
            title: "Позвонить маме".into(),
            due: None,
            start: None,
            end: None,
            period: None,
            confidence: 0.8,
            alternatives: vec![],
            evidence: "…".into(),
            source_item: Id::new(),
            created_at: now(),
        };
        assert_eq!(dedup(vec![make("Позвонить маме", 0.5), other]).len(), 2);
    }
}
