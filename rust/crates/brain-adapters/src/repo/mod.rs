//! Репозитории поверх SQLite (M0-9).
//!
//! Реализуют порт [`Repository`](brain_core::ports::Repository) для `raw_items`,
//! `candidates`, `tasks`, `events`, плюс очередь «Разбор» и журнал.
//!
//! Решения ревью: доступ к колонкам по имени; у задач/событий мягкое удаление;
//! обязательные поля читаются как обязательные (без тихих подстановок).

mod audit;
mod candidate;
mod common;
mod event;
mod raw;
mod task;

pub use audit::AuditRepo;
pub use candidate::CandidateRepo;
pub use event::EventRepo;
pub use raw::RawItemRepo;
pub use task::TaskRepo;

#[cfg(test)]
mod tests;
