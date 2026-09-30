//! Доменная модель (`ARCHITECTURE.md` §5).

use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::id::Id;

/// Сущность, пригодная для хранения в репозитории.
pub trait HasId {
    /// Идентификатор сущности.
    fn id(&self) -> Id;
}

/// Откуда пришло сырьё.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Сообщение из Telegram (через релей).
    Telegram,
    /// Ввод горячей клавишей на ПК.
    Hotkey,
    /// Файл с диска.
    File,
    /// Голос (распознанный локально).
    Voice,
}

/// Вложение сырья.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    /// Идентификатор вложения.
    pub id: Id,
    /// Имя файла.
    pub filename: String,
    /// MIME-тип.
    pub mime: String,
    /// Размер в байтах.
    pub size: u64,
    /// Путь к локальной копии, если есть.
    pub local_path: Option<String>,
}

/// Ссылка на чат-источник.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRef {
    /// Источник (мессенджер и т.п.).
    pub source: SourceKind,
    /// Идентификатор чата у источника.
    pub chat_id: String,
    /// Человекочитаемое имя чата.
    pub title: Option<String>,
}

/// Сырьё, поступившее в обработку.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawItem {
    /// Идентификатор.
    pub id: Id,
    /// Источник.
    pub source: SourceKind,
    /// Внешний идентификатор (для дедупликации у источника).
    pub external_id: Option<String>,
    /// Текст (распознанный или исходный).
    pub text: String,
    /// Вложения.
    pub attachments: Vec<Attachment>,
    /// Чат-источник, если применимо.
    pub chat_ref: Option<ChatRef>,
    /// Когда получено.
    pub received_at: DateTime<Local>,
}

impl HasId for RawItem {
    fn id(&self) -> Id {
        self.id
    }
}

/// Что извлекли из сырья.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateKind {
    /// Сделать + дедлайн.
    Task,
    /// Поприсутствовать + время.
    Event,
    /// Просто заметка.
    Note,
}

/// Диапазон дат (например, выходные «сб–вс»).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateRange {
    /// Начало (включительно).
    pub start: NaiveDate,
    /// Конец (включительно).
    pub end: NaiveDate,
}

/// Кандидат — то, что предлагается пользователю на подтверждение.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// Идентификатор.
    pub id: Id,
    /// Вид: задача, событие или заметка.
    pub kind: CandidateKind,
    /// Заголовок.
    pub title: String,
    /// Дедлайн (для задачи).
    pub due: Option<NaiveDate>,
    /// Начало (для события).
    pub start: Option<DateTime<Local>>,
    /// Конец (для события), если задан явно.
    pub end: Option<DateTime<Local>>,
    /// Диапазон дат (например, выходные).
    pub period: Option<DateRange>,
    /// Уверенность извлечения, `0.0..=1.0`.
    pub confidence: f64,
    /// Варианты при неоднозначности (например, 08:00 и 20:00).
    pub alternatives: Vec<DateTime<Local>>,
    /// Цитата-основание из исходного текста.
    pub evidence: String,
    /// Сырьё-источник.
    pub source_item: Id,
    /// Когда создан кандидат.
    pub created_at: DateTime<Local>,
}

impl HasId for Candidate {
    fn id(&self) -> Id {
        self.id
    }
}

/// Состояние пункта очереди «Разбор».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueState {
    /// Ждёт решения.
    Pending,
    /// Одобрен.
    Approved,
    /// Отклонён.
    Rejected,
    /// Отредактирован пользователем.
    Edited,
    /// Успешно отправлен во внешнюю систему.
    Synced,
    /// Не удалось отправить.
    Failed,
}

/// Пункт очереди «Разбор».
///
/// Идентификатор совпадает с [`Candidate::id`] (см. [`QueueItem::id`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueItem {
    /// Кандидат.
    pub candidate: Candidate,
    /// Текущее состояние.
    pub state: QueueState,
    /// Когда принято решение.
    pub decided_at: Option<DateTime<Local>>,
    /// Заметка к решению.
    pub note: Option<String>,
}

impl QueueItem {
    /// Идентификатор пункта (совпадает с идентификатором кандидата).
    pub fn id(&self) -> Id {
        self.candidate.id
    }
}

impl HasId for QueueItem {
    fn id(&self) -> Id {
        self.candidate.id
    }
}

/// Статус задачи.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Открыта.
    Open,
    /// Выполнена.
    Done,
    /// Отменена.
    Cancelled,
}

/// Задача: сделать + (опц.) дедлайн.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    /// Идентификатор.
    pub id: Id,
    /// Заголовок.
    pub title: String,
    /// Дедлайн.
    pub due: Option<NaiveDate>,
    /// Статус.
    pub status: TaskStatus,
    /// Сырьё-источник.
    pub source_item: Id,
    /// Когда создана.
    pub created_at: DateTime<Local>,
    /// Версия записи (для будущего синка).
    pub revision: u64,
}

impl HasId for Task {
    fn id(&self) -> Id {
        self.id
    }
}

/// Событие: поприсутствовать + время.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Идентификатор.
    pub id: Id,
    /// Заголовок.
    pub title: String,
    /// Начало.
    pub start: DateTime<Local>,
    /// Конец.
    pub end: DateTime<Local>,
    /// Место.
    pub location: Option<String>,
    /// Участники.
    pub participants: Vec<String>,
    /// Сырьё-источник.
    pub source_item: Id,
    /// Когда создано.
    pub created_at: DateTime<Local>,
    /// Версия записи.
    pub revision: u64,
}

impl HasId for Event {
    fn id(&self) -> Id {
        self.id
    }
}

/// Заметка (в БД не хранится — источник правды это `.md`-файл).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// Идентификатор.
    pub id: Id,
    /// Заголовок.
    pub title: String,
    /// Тело (Markdown).
    pub body: String,
    /// Теги.
    pub tags: Vec<String>,
    /// Сырьё-источник.
    pub source_item: Id,
    /// Когда создана.
    pub created_at: DateTime<Local>,
    /// Когда обновлена.
    pub updated_at: DateTime<Local>,
    /// Версия записи.
    pub revision: u64,
}

impl HasId for Note {
    fn id(&self) -> Id {
        self.id
    }
}

/// Кто совершил действие.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    /// Пользователь.
    User,
    /// Система.
    System,
    /// ИИ-агент.
    Agent,
}

/// Запись журнала.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Идентификатор записи.
    pub id: Id,
    /// Когда произошло.
    pub ts: DateTime<Local>,
    /// Кто совершил.
    pub actor: Actor,
    /// Действие (например, `approve.task`).
    pub action: String,
    /// Сущность (например, `candidate`).
    pub entity: String,
    /// Идентификатор сущности.
    pub entity_id: Option<Id>,
    /// Дополнительные данные.
    pub payload: Option<String>,
}

impl HasId for AuditEntry {
    fn id(&self) -> Id {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_roundtrip() {
        let c = Candidate {
            id: Id::new(),
            kind: CandidateKind::Event,
            title: "Созвон с Иваном".into(),
            due: None,
            start: Some(Local::now()),
            end: None,
            period: None,
            confidence: 0.8,
            alternatives: vec![],
            evidence: "созвон завтра в 15:00".into(),
            source_item: Id::new(),
            created_at: Local::now(),
        };
        let json = serde_json::to_string(&c).unwrap();
        let back: Candidate = serde_json::from_str(&json).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn queue_item_id_equals_candidate_id() {
        let candidate = Candidate {
            id: Id::new(),
            kind: CandidateKind::Task,
            title: "x".into(),
            due: None,
            start: None,
            end: None,
            period: None,
            confidence: 0.5,
            alternatives: vec![],
            evidence: "x".into(),
            source_item: Id::new(),
            created_at: Local::now(),
        };
        let item = QueueItem {
            candidate: candidate.clone(),
            state: QueueState::Pending,
            decided_at: None,
            note: None,
        };
        assert_eq!(item.id(), candidate.id);
    }

    #[test]
    fn weekend_range_roundtrip() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 3).unwrap();
        let r = DateRange { start: d, end: d };
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, r#"{"start":"2026-10-03","end":"2026-10-03"}"#);
    }

    #[test]
    fn queue_state_serde_names() {
        assert_eq!(
            serde_json::to_string(&QueueState::Pending).unwrap(),
            "\"pending\""
        );
        assert_eq!(
            serde_json::to_string(&CandidateKind::Task).unwrap(),
            "\"task\""
        );
    }
}
