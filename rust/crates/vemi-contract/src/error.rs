use serde::{Deserialize, Serialize};
use specta::Type;
use vemi_core::error::DomainError;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotFound,
    Invalid,
    Conflict,
    Storage,
    Corrupt,
    RecoveryRequired,
    MissingOriginal,
    PermissionDenied,
    NotSupported,
    Cancelled,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: ErrorCode,
    pub message: String,
}
impl From<DomainError> for CommandError {
    fn from(e: DomainError) -> Self {
        let code = match &e {
            DomainError::NotFound => ErrorCode::NotFound,
            DomainError::Invalid(_) => ErrorCode::Invalid,
            DomainError::Conflict => ErrorCode::Conflict,
            DomainError::Storage => ErrorCode::Storage,
            DomainError::Corrupt => ErrorCode::Corrupt,
            DomainError::RecoveryRequired => ErrorCode::RecoveryRequired,
            DomainError::MissingOriginal => ErrorCode::MissingOriginal,
            DomainError::PermissionDenied => ErrorCode::PermissionDenied,
            DomainError::NotSupported => ErrorCode::NotSupported,
        };
        Self {
            code,
            message: e.to_string(),
        }
    }
}
