//! Ядро «Второго мозга»: домен, порты и чистая логика.
//!
//! Крейт **не зависит от I/O** — ни SQLite, ни Telegram, ни Tauri.
//! Всё внешнее подключается через порты в [`ports`].

#![deny(missing_docs)]

pub mod cascade;
pub mod clock;
pub mod error;
pub mod extract;
pub mod id;
pub mod inference;
pub mod model;
pub mod ports;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod timeparse;

pub use error::{DomainError, Result};
pub use id::Id;

/// Версия ядра из манифеста крейта.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod smoke_tests {
    use super::*;

    #[test]
    fn version_is_not_empty() {
        assert!(!version().is_empty());
    }
}
