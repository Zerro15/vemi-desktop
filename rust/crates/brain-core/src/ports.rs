//! Порты ядра (`ARCHITECTURE.md` §4).
//!
//! Домен зависит только от этих traits. Конкретный I/O — в адаптерах.

use async_trait::async_trait;
use chrono::{DateTime, Local};

use crate::error::Result;
use crate::id::Id;
use crate::model::{AuditEntry, Candidate, Event, QueueItem, QueueState, RawItem, Task};

/// Источник сырья (Telegram через релей, горячая клавиша, файл, голос).
#[async_trait]
pub trait Source: Send + Sync {
    /// Дождаться следующего элемента.
    async fn next(&mut self) -> Result<RawItem>;
}

/// Извлечение кандидатов из сырья (правила → LLM).
#[async_trait]
pub trait ExtractionEngine: Send + Sync {
    /// Извлечь кандидатов из одного элемента сырья.
    async fn extract(&self, item: &RawItem) -> Result<Vec<Candidate>>;
}

/// Запрос к модели.
#[derive(Debug, Clone, PartialEq)]
pub struct InferenceRequest {
    /// Системная инструкция, если нужна.
    pub system: Option<String>,
    /// Пользовательский запрос (обычно текст сообщения).
    pub prompt: String,
}

/// Ответ модели.
#[derive(Debug, Clone, PartialEq)]
pub struct InferenceResponse {
    /// Текст ответа (для каскада — ожидается JSON).
    pub text: String,
}

/// Локальный LLM (llama.cpp; движок сменный).
#[async_trait]
pub trait Inference: Send + Sync {
    /// Выполнить запрос и получить ответ.
    async fn complete(&self, req: InferenceRequest) -> Result<InferenceResponse>;
}

/// Распознавание речи (whisper-rs).
#[async_trait]
pub trait Transcriber: Send + Sync {
    /// Распознать текст из аудио.
    async fn transcribe(&self, audio: &[u8]) -> Result<String>;
}

/// Ссылка на внешний объект (Google и др.).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExternalRef {
    /// Провайдер (например, `google`).
    pub provider: String,
    /// Идентификатор у провайдера.
    pub external_id: String,
}

/// Приёмник событий (Google Calendar, `.ics`).
#[async_trait]
pub trait CalendarSink: Send + Sync {
    /// Создать или обновить событие во внешней системе.
    async fn upsert_event(&self, event: &Event) -> Result<ExternalRef>;
}

/// Приёмник задач (Google Tasks).
#[async_trait]
pub trait TaskSink: Send + Sync {
    /// Создать или обновить задачу во внешней системе.
    async fn upsert_task(&self, task: &Task) -> Result<ExternalRef>;
}

/// Хранилище сущностей.
pub trait Repository<T>: Send + Sync {
    /// Получить по идентификатору.
    fn get(&self, id: Id) -> Result<Option<T>>;
    /// Сохранить (вставка или обновление).
    fn put(&self, value: &T) -> Result<()>;
    /// Удалить (для задач/событий — мягко, через `deleted_at`).
    fn delete(&self, id: Id) -> Result<()>;
    /// Все записи.
    fn list(&self) -> Result<Vec<T>>;
}

/// Секреты (OS keychain: токен бота, refresh token Google).
pub trait Secrets: Send + Sync {
    /// Прочитать секрет.
    fn get(&self, key: &str) -> Result<Option<String>>;
    /// Записать секрет.
    fn set(&self, key: &str, value: &str) -> Result<()>;
}

/// Текущее время (подменяется в тестах).
pub trait Clock: Send + Sync {
    /// Текущий момент.
    fn now(&self) -> DateTime<Local>;
}

/// Уведомление (сводка, напоминание).
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    /// Заголовок.
    pub title: String,
    /// Текст.
    pub body: String,
}

/// Отправка уведомлений пользователю.
#[async_trait]
pub trait Notifier: Send + Sync {
    /// Показать уведомление.
    async fn notify(&self, msg: &Notification) -> Result<()>;
}

/// Очередь «Разбор» (кандидаты + решения пользователя).
pub trait Queue: Send + Sync {
    /// Положить кандидата в очередь (upsert по id, состояние сохраняется).
    fn enqueue(&self, candidate: &Candidate) -> Result<()>;
    /// Получить пункт очереди.
    fn get_item(&self, id: Id) -> Result<Option<QueueItem>>;
    /// Пункты в заданном состоянии.
    fn list_by_state(&self, state: QueueState) -> Result<Vec<QueueItem>>;
    /// Сменить состояние пункта (решение пользователя).
    fn set_state(&self, id: Id, state: QueueState, note: Option<&str>) -> Result<()>;
}

/// Журнал действий: сюда пишется каждый side-effect и каждое решение.
pub trait AuditLog: Send + Sync {
    /// Записать действие.
    fn record(&self, entry: &AuditEntry) -> Result<()>;
}

/// Единица работы: всё внутри замыкания выполняется **атомарно**.
///
/// Используется use-cases, чтобы «создать сущность + сменить состояние + записать
/// журнал» было одной операцией (иначе возможны частичные состояния и дубли).
pub trait UnitOfWork: Send + Sync {
    /// Выполнить замыкание в транзакции: `Ok` — фиксация, `Err` — откат.
    fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T>;
}
