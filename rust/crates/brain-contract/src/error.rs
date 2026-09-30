//! Ошибки контракта — то, что UI получает вместо доменных ошибок.

use serde::{Deserialize, Serialize};
use specta::Type;

use brain_core::error::DomainError;

/// Машиночитаемый код ошибки (строковый литерал в TS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Не найдено.
    NotFound,
    /// Некорректный ввод/состояние.
    Invalid,
    /// Ошибка хранилища.
    Storage,
    /// Ошибка модели (LLM/STT).
    Inference,
    /// Ошибка внешней системы.
    External,
    /// Внутренняя ошибка.
    Internal,
}

/// Ошибка для UI: код + человекочитаемое сообщение.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    /// Код для программной обработки.
    pub code: ErrorCode,
    /// Сообщение для пользователя.
    pub message: String,
}

impl From<DomainError> for CommandError {
    fn from(e: DomainError) -> Self {
        let code = match e {
            DomainError::NotFound(_) => ErrorCode::NotFound,
            DomainError::Invalid(_) => ErrorCode::Invalid,
            DomainError::Storage(_) => ErrorCode::Storage,
            DomainError::Inference(_) => ErrorCode::Inference,
            DomainError::External(_) => ErrorCode::External,
            DomainError::Internal(_) => ErrorCode::Internal,
        };
        Self {
            code,
            message: e.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_error_is_camel_case_with_code() {
        let err: CommandError = DomainError::Invalid("у события нет времени".into()).into();
        let json = serde_json::to_string(&err).unwrap();
        assert_eq!(
            json,
            r#"{"code":"invalid","message":"неверный ввод: у события нет времени"}"#
        );
    }
}
