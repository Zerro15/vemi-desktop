//! Универсальный идентификатор сущностей.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Идентификатор сущности. UUID v7 — сортируемый по времени создания.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(Uuid);

impl Id {
    /// Новый идентификатор (UUID v7).
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// Обернуть существующий UUID.
    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Доступ к внутреннему UUID.
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for Id {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Id {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(s)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ids_are_unique_and_parseable() {
        let a = Id::new();
        let b = Id::new();
        assert_ne!(a, b);
        let parsed: Id = a.to_string().parse().unwrap();
        assert_eq!(a, parsed);
    }

    #[test]
    fn ids_are_time_ordered() {
        let a = Id::new();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = Id::new();
        assert!(a < b, "UUID v7 должен сортироваться по времени");
    }
}
