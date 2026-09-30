//! Доменные ошибки.

use thiserror::Error;

/// Ошибка домена. Адаптеры оборачивают свои ошибки в эти варианты.
#[derive(Debug, Error)]
pub enum DomainError {
    /// Сущность не найдена.
    #[error("не найдено: {0}")]
    NotFound(String),

    /// Некорректный ввод или недопустимое состояние.
    #[error("неверный ввод: {0}")]
    Invalid(String),

    /// Ошибка хранилища (SQLite и т.п.).
    #[error("ошибка хранилища: {0}")]
    Storage(String),

    /// Ошибка вывода модели (LLM/STT).
    #[error("ошибка вывода (LLM/STT): {0}")]
    Inference(String),

    /// Ошибка внешней системы (Google и т.п.).
    #[error("ошибка внешней системы: {0}")]
    External(String),

    /// Внутренняя ошибка.
    #[error("внутренняя ошибка: {0}")]
    Internal(String),
}

/// Результат доменных операций.
pub type Result<T> = std::result::Result<T, DomainError>;
