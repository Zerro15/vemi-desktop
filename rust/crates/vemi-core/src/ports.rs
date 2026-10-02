//! Small I/O boundaries adapted from M0. No Telegram/cloud implementations.
use crate::{error::Result, id::Id};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}
pub trait HasId {
    fn id(&self) -> Id;
}
pub trait Repository<T>: Send + Sync {
    fn get(&self, id: Id) -> Result<Option<T>>;
    fn put(&self, value: &T) -> Result<()>;
    fn list(&self) -> Result<Vec<T>>;
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub material_id: Id,
    pub action: String,
    pub at: DateTime<Utc>,
}
pub trait AuditLog: Send + Sync {
    fn record(&self, entry: &AuditEntry) -> Result<()>;
}
pub trait UnitOfWork {
    fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T>;
}
