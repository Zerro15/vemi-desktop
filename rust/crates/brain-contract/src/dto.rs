//! DTO для UI: только примитивы на проводе (строки), поля — `camelCase`.

use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use specta::Type;

use brain_core::model;

fn ts(dt: DateTime<Local>) -> String {
    dt.to_rfc3339()
}

fn date(d: NaiveDate) -> String {
    d.to_string()
}

/// Вид кандидата.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CandidateKindDto {
    /// Задача.
    Task,
    /// Событие.
    Event,
    /// Заметка.
    Note,
}

/// Состояние пункта очереди.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum QueueStateDto {
    /// Ждёт решения.
    Pending,
    /// Одобрен.
    Approved,
    /// Отклонён.
    Rejected,
    /// Отредактирован.
    Edited,
    /// Отправлен.
    Synced,
    /// Ошибка отправки.
    Failed,
}

/// Статус задачи.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatusDto {
    /// Открыта.
    Open,
    /// Выполнена.
    Done,
    /// Отменена.
    Cancelled,
}

/// Автор действия в журнале.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ActorDto {
    /// Пользователь.
    User,
    /// Система.
    System,
    /// Агент.
    Agent,
}

/// Диапазон дат.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PeriodDto {
    /// Начало, `YYYY-MM-DD`.
    pub start: String,
    /// Конец, `YYYY-MM-DD`.
    pub end: String,
}

/// Кандидат (предложение).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CandidateDto {
    /// Идентификатор.
    pub id: String,
    /// Вид.
    pub kind: CandidateKindDto,
    /// Заголовок.
    pub title: String,
    /// Дедлайн, `YYYY-MM-DD`.
    pub due: Option<String>,
    /// Начало события, ISO-8601.
    pub start: Option<String>,
    /// Конец события, ISO-8601.
    pub end: Option<String>,
    /// Диапазон дат.
    pub period: Option<PeriodDto>,
    /// Уверенность `0.0..=1.0`.
    pub confidence: f64,
    /// Варианты времени при неоднозначности, ISO-8601.
    pub alternatives: Vec<String>,
    /// Цитата-основание.
    pub evidence: String,
}

/// Пункт очереди «Разбор».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueItemDto {
    /// Идентификатор пункта (== идентификатор кандидата).
    pub id: String,
    /// Кандидат.
    pub candidate: CandidateDto,
    /// Состояние.
    pub state: QueueStateDto,
    /// Когда принято решение, ISO-8601.
    pub decided_at: Option<String>,
    /// Заметка к решению.
    pub note: Option<String>,
}

/// Задача.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskDto {
    /// Идентификатор.
    pub id: String,
    /// Заголовок.
    pub title: String,
    /// Дедлайн, `YYYY-MM-DD`.
    pub due: Option<String>,
    /// Статус.
    pub status: TaskStatusDto,
    /// Создана, ISO-8601.
    pub created_at: String,
}

/// Событие.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EventDto {
    /// Идентификатор.
    pub id: String,
    /// Заголовок.
    pub title: String,
    /// Начало, ISO-8601.
    pub start: String,
    /// Конец, ISO-8601.
    pub end: String,
    /// Место.
    pub location: Option<String>,
    /// Участники.
    pub participants: Vec<String>,
    /// Создано, ISO-8601.
    pub created_at: String,
}

/// Запись журнала.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntryDto {
    /// Идентификатор записи.
    pub id: String,
    /// Когда, ISO-8601.
    pub ts: String,
    /// Кто.
    pub actor: ActorDto,
    /// Действие.
    pub action: String,
    /// Сущность.
    pub entity: String,
    /// Идентификатор сущности.
    pub entity_id: Option<String>,
    /// Дополнительные данные.
    pub payload: Option<String>,
}

/// Состояние системы (для экрана «статус»).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    /// Версия ядра.
    pub version: String,
    /// Сколько пунктов ждёт решения.
    pub pending_count: u32,
    /// Размер индекса заметок (позже).
    pub note_count: u32,
}

// --- Преобразования из домена ----------------------------------------------

impl From<&model::Candidate> for CandidateDto {
    fn from(c: &model::Candidate) -> Self {
        Self {
            id: c.id.to_string(),
            kind: match c.kind {
                model::CandidateKind::Task => CandidateKindDto::Task,
                model::CandidateKind::Event => CandidateKindDto::Event,
                model::CandidateKind::Note => CandidateKindDto::Note,
            },
            title: c.title.clone(),
            due: c.due.map(date),
            start: c.start.map(ts),
            end: c.end.map(ts),
            period: c.period.map(|p| PeriodDto {
                start: date(p.start),
                end: date(p.end),
            }),
            confidence: c.confidence,
            alternatives: c.alternatives.iter().copied().map(ts).collect(),
            evidence: c.evidence.clone(),
        }
    }
}

impl From<&model::QueueItem> for QueueItemDto {
    fn from(q: &model::QueueItem) -> Self {
        Self {
            id: q.id().to_string(),
            candidate: CandidateDto::from(&q.candidate),
            state: match q.state {
                model::QueueState::Pending => QueueStateDto::Pending,
                model::QueueState::Approved => QueueStateDto::Approved,
                model::QueueState::Rejected => QueueStateDto::Rejected,
                model::QueueState::Edited => QueueStateDto::Edited,
                model::QueueState::Synced => QueueStateDto::Synced,
                model::QueueState::Failed => QueueStateDto::Failed,
            },
            decided_at: q.decided_at.map(ts),
            note: q.note.clone(),
        }
    }
}

impl From<&model::Task> for TaskDto {
    fn from(t: &model::Task) -> Self {
        Self {
            id: t.id.to_string(),
            title: t.title.clone(),
            due: t.due.map(date),
            status: match t.status {
                model::TaskStatus::Open => TaskStatusDto::Open,
                model::TaskStatus::Done => TaskStatusDto::Done,
                model::TaskStatus::Cancelled => TaskStatusDto::Cancelled,
            },
            created_at: ts(t.created_at),
        }
    }
}

impl From<&model::Event> for EventDto {
    fn from(e: &model::Event) -> Self {
        Self {
            id: e.id.to_string(),
            title: e.title.clone(),
            start: ts(e.start),
            end: ts(e.end),
            location: e.location.clone(),
            participants: e.participants.clone(),
            created_at: ts(e.created_at),
        }
    }
}

impl From<&model::AuditEntry> for AuditEntryDto {
    fn from(a: &model::AuditEntry) -> Self {
        Self {
            id: a.id.to_string(),
            ts: ts(a.ts),
            actor: match a.actor {
                model::Actor::User => ActorDto::User,
                model::Actor::System => ActorDto::System,
                model::Actor::Agent => ActorDto::Agent,
            },
            action: a.action.clone(),
            entity: a.entity.clone(),
            entity_id: a.entity_id.map(|i| i.to_string()),
            payload: a.payload.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brain_core::id::Id;

    #[test]
    fn candidate_dto_is_camel_case_with_iso() {
        let candidate = model::Candidate {
            id: Id::new(),
            kind: model::CandidateKind::Task,
            title: "Скинь отчёт".into(),
            due: Some(NaiveDate::from_ymd_opt(2026, 10, 2).unwrap()),
            start: None,
            end: None,
            period: None,
            confidence: 0.9,
            alternatives: vec![],
            evidence: "скинь отчёт до пятницы".into(),
            source_item: Id::new(),
            created_at: Local::now(),
        };
        let dto = CandidateDto::from(&candidate);
        let value: serde_json::Value = serde_json::to_value(&dto).unwrap();
        assert_eq!(value["kind"], "task");
        assert_eq!(value["due"], "2026-10-02");
        assert!(value.get("evidence").is_some());
    }
}
