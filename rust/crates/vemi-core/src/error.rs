//! Structured errors; storage adapters must not expose user paths or SQL details.
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("Material не найден")]
    NotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("Версия изменилась; обновите Material")]
    Conflict,
    #[error("Ошибка локального хранилища")]
    Storage,
    #[error("Повреждён документ или индекс; данные сохранены для восстановления")]
    Corrupt,
    #[error("Изменение могло сохраниться; повторно откройте материал для проверки состояния")]
    RecoveryRequired,
    #[error("Оригинал недоступен")]
    MissingOriginal,
    #[error("Нет разрешения на cloud обработку")]
    PermissionDenied,
    #[error("Возможность пока не поддерживается")]
    NotSupported,
}
pub type Result<T> = std::result::Result<T, DomainError>;
