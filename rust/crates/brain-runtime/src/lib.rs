//! Сборка сервисов (composition root): БД, репозитории, движок, часы.
//!
//! Используется и CLI, и десктопом (Tauri). Логики здесь нет — только проводка.

use std::path::Path;

use brain_adapters::db::Db;
use brain_adapters::repo::{AuditRepo, CandidateRepo, EventRepo, RawItemRepo, TaskRepo};
use brain_core::cascade::CascadeEngine;
use brain_core::clock::SystemClock;
use brain_core::error::{DomainError, Result};
use brain_core::extract::RuleEngine;
use brain_core::id::Id;
use brain_core::inference::NoopInference;
use brain_core::model::{Candidate, RawItem, SourceKind};
use brain_core::ports::{Clock, ExtractionEngine};

/// Движок извлечения по умолчанию (правила + заглушка модели).
pub type DefaultEngine = CascadeEngine<RuleEngine<SystemClock>, NoopInference>;

/// Готовый набор сервисов.
pub struct Runtime {
    /// База (нужна для транзакций/юнит-оф-ворка).
    pub db: Db,
    /// Репозиторий сырья.
    pub raw_items: RawItemRepo,
    /// Очередь «Разбор».
    pub queue: CandidateRepo,
    /// Задачи.
    pub tasks: TaskRepo,
    /// События.
    pub events: EventRepo,
    /// Журнал.
    pub audit: AuditRepo,
    /// Движок извлечения.
    pub engine: DefaultEngine,
    /// Часы.
    pub clock: SystemClock,
}

impl Runtime {
    /// Открыть файловую БД и собрать сервисы.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_db(Db::open(path)?)
    }

    /// Собрать сервисы на БД в памяти (тесты).
    pub fn in_memory() -> Result<Self> {
        Self::from_db(Db::open_in_memory()?)
    }

    /// Собрать сервисы поверх готовой базы.
    pub fn from_db(db: Db) -> Result<Self> {
        Ok(Self {
            raw_items: RawItemRepo::new(db.clone()),
            queue: CandidateRepo::new(db.clone()),
            tasks: TaskRepo::new(db.clone()),
            events: EventRepo::new(db.clone()),
            audit: AuditRepo::new(db.clone()),
            db,
            engine: CascadeEngine::new(RuleEngine::new(SystemClock), NoopInference),
            clock: SystemClock,
        })
    }

    /// Новый элемент сырья с текущим временем.
    pub fn new_raw_item(&self, text: impl Into<String>, source: SourceKind) -> RawItem {
        RawItem {
            id: Id::new(),
            source,
            external_id: None,
            text: text.into(),
            attachments: vec![],
            chat_ref: None,
            received_at: self.clock.now(),
        }
    }

    /// Предпросмотр извлечения — без записи в БД.
    pub async fn extract_preview(&self, text: &str) -> Result<Vec<Candidate>> {
        let item = self.new_raw_item(text, SourceKind::Hotkey);
        self.engine.extract(&item).await
    }
}

/// Быстрая проверка, что сборка работает.
pub fn ensure_ready() -> Result<()> {
    Runtime::in_memory().map(|_| ()).map_err(|e: DomainError| e)
}
