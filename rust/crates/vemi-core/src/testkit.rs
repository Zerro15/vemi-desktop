//! Read-only friendly test doubles adapted from M0.
use crate::{
    error::Result,
    id::Id,
    ports::{AuditEntry, AuditLog, Clock, HasId, Repository, UnitOfWork},
};
use chrono::{DateTime, Utc};
use std::{collections::HashMap, sync::Mutex};

pub struct FakeClock(pub Mutex<DateTime<Utc>>);
impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock poisoned")
    }
}
pub struct InMemoryRepository<T>(pub Mutex<HashMap<Id, T>>);
impl<T> Default for InMemoryRepository<T> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}
impl<T: Clone + HasId + Send + Sync> Repository<T> for InMemoryRepository<T> {
    fn get(&self, id: Id) -> Result<Option<T>> {
        Ok(self.0.lock().expect("repo poisoned").get(&id).cloned())
    }
    fn put(&self, value: &T) -> Result<()> {
        self.0
            .lock()
            .expect("repo poisoned")
            .insert(value.id(), value.clone());
        Ok(())
    }
    fn list(&self) -> Result<Vec<T>> {
        Ok(self
            .0
            .lock()
            .expect("repo poisoned")
            .values()
            .cloned()
            .collect())
    }
}
#[derive(Default)]
pub struct RecordingAudit(pub Mutex<Vec<AuditEntry>>);
impl AuditLog for RecordingAudit {
    fn record(&self, entry: &AuditEntry) -> Result<()> {
        self.0.lock().expect("audit poisoned").push(entry.clone());
        Ok(())
    }
}
/// Deliberately does not simulate rollback; SQLite integration tests do that.
pub struct PlainUnitOfWork;
impl UnitOfWork for PlainUnitOfWork {
    fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T> {
        f()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fake_clock_keeps_time() {
        let now = Utc::now();
        assert_eq!(FakeClock(Mutex::new(now)).now(), now);
    }
    #[test]
    fn audit_records_without_content() {
        let audit = RecordingAudit::default();
        audit
            .record(&AuditEntry {
                material_id: Id::new(),
                action: "capture".into(),
                at: Utc::now(),
            })
            .unwrap();
        assert_eq!(audit.0.lock().unwrap().len(), 1);
    }
    #[test]
    fn plain_unit_returns_error() {
        let result: Result<()> =
            PlainUnitOfWork.transaction(&mut || Err(crate::error::DomainError::Storage));
        assert!(result.is_err());
    }
}
