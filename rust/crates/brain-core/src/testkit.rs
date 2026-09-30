//! Двойники портов для тестов (доступны при включённой фиче `testkit`).

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;
use chrono::{DateTime, Local};

use crate::error::Result;
use crate::id::Id;
use crate::model::{AuditEntry, Candidate, HasId, QueueItem, QueueState};
use crate::ports::{
    AuditLog, Clock, Inference, InferenceRequest, InferenceResponse, Queue, Repository, UnitOfWork,
};

/// Часы с управляемым «сейчас».
pub struct FakeClock {
    now: Mutex<DateTime<Local>>,
}

impl FakeClock {
    /// Завести часы на заданный момент.
    pub fn new(now: DateTime<Local>) -> Self {
        Self {
            now: Mutex::new(now),
        }
    }

    /// Перевести часы.
    pub fn set(&self, now: DateTime<Local>) {
        *self.now.lock().expect("clock poisoned") = now;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Local> {
        *self.now.lock().expect("clock poisoned")
    }
}

/// Репозиторий в памяти.
pub struct InMemoryRepository<T> {
    items: Mutex<HashMap<Id, T>>,
}

impl<T> Default for InMemoryRepository<T> {
    fn default() -> Self {
        Self {
            items: Mutex::new(HashMap::new()),
        }
    }
}

impl<T> InMemoryRepository<T> {
    /// Пустой репозиторий.
    pub fn new() -> Self {
        Self::default()
    }
}

impl<T: Clone + HasId + Send + Sync> Repository<T> for InMemoryRepository<T> {
    fn get(&self, id: Id) -> Result<Option<T>> {
        Ok(self.items.lock().expect("repo poisoned").get(&id).cloned())
    }

    fn put(&self, value: &T) -> Result<()> {
        self.items
            .lock()
            .expect("repo poisoned")
            .insert(value.id(), value.clone());
        Ok(())
    }

    fn delete(&self, id: Id) -> Result<()> {
        self.items.lock().expect("repo poisoned").remove(&id);
        Ok(())
    }

    fn list(&self) -> Result<Vec<T>> {
        Ok(self
            .items
            .lock()
            .expect("repo poisoned")
            .values()
            .cloned()
            .collect())
    }
}

/// Инференс с фиксированным ответом.
pub struct FixedInference {
    /// Ответ, который всегда возвращается.
    pub response: String,
}

impl FixedInference {
    /// Настроить ответ.
    pub fn new(response: impl Into<String>) -> Self {
        Self {
            response: response.into(),
        }
    }
}

#[async_trait]
impl Inference for FixedInference {
    async fn complete(&self, _req: InferenceRequest) -> Result<InferenceResponse> {
        Ok(InferenceResponse {
            text: self.response.clone(),
        })
    }
}

/// Инференс, запоминающий запросы (проверка «спрашиваем только при неуверенности»).
pub struct RecordingInference {
    /// Ответ, который всегда возвращается.
    pub response: String,
    calls: Mutex<Vec<InferenceRequest>>,
}

impl RecordingInference {
    /// Настроить ответ.
    pub fn new(response: impl Into<String>) -> Self {
        Self {
            response: response.into(),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Сколько раз вызвали модель.
    pub fn call_count(&self) -> usize {
        self.calls.lock().expect("inference poisoned").len()
    }
}

#[async_trait]
impl Inference for RecordingInference {
    async fn complete(&self, req: InferenceRequest) -> Result<InferenceResponse> {
        self.calls.lock().expect("inference poisoned").push(req);
        Ok(InferenceResponse {
            text: self.response.clone(),
        })
    }
}

/// Очередь «Разбор» в памяти.
pub struct InMemoryQueue {
    items: Mutex<HashMap<Id, QueueItem>>,
}

impl Default for InMemoryQueue {
    fn default() -> Self {
        Self {
            items: Mutex::new(HashMap::new()),
        }
    }
}

impl InMemoryQueue {
    /// Пустая очередь.
    pub fn new() -> Self {
        Self::default()
    }
}

impl Queue for InMemoryQueue {
    fn enqueue(&self, candidate: &Candidate) -> Result<()> {
        let mut items = self.items.lock().expect("queue poisoned");
        let state = items
            .get(&candidate.id)
            .map(|q| q.state)
            .unwrap_or(QueueState::Pending);
        items.insert(
            candidate.id,
            QueueItem {
                candidate: candidate.clone(),
                state,
                decided_at: None,
                note: None,
            },
        );
        Ok(())
    }

    fn get_item(&self, id: Id) -> Result<Option<QueueItem>> {
        Ok(self.items.lock().expect("queue poisoned").get(&id).cloned())
    }

    fn list_by_state(&self, state: QueueState) -> Result<Vec<QueueItem>> {
        Ok(self
            .items
            .lock()
            .expect("queue poisoned")
            .values()
            .filter(|q| q.state == state)
            .cloned()
            .collect())
    }

    fn set_state(&self, id: Id, state: QueueState, note: Option<&str>) -> Result<()> {
        let mut items = self.items.lock().expect("queue poisoned");
        if let Some(item) = items.get_mut(&id) {
            item.state = state;
            item.note = note.map(str::to_string);
        }
        Ok(())
    }
}

/// Журнал в памяти.
#[derive(Default)]
pub struct RecordingAudit {
    entries: Mutex<Vec<AuditEntry>>,
}

impl RecordingAudit {
    /// Пустой журнал.
    pub fn new() -> Self {
        Self::default()
    }

    /// Все записанные действия (в порядке появления).
    pub fn actions(&self) -> Vec<String> {
        self.entries
            .lock()
            .expect("audit poisoned")
            .iter()
            .map(|e| e.action.clone())
            .collect()
    }

    /// Все записи целиком.
    pub fn entries(&self) -> Vec<AuditEntry> {
        self.entries.lock().expect("audit poisoned").clone()
    }
}

impl AuditLog for RecordingAudit {
    fn record(&self, entry: &AuditEntry) -> Result<()> {
        self.entries
            .lock()
            .expect("audit poisoned")
            .push(entry.clone());
        Ok(())
    }
}

/// Единица работы без транзакции (для двойников в памяти).
pub struct PlainUnitOfWork;

impl UnitOfWork for PlainUnitOfWork {
    fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T> {
        f()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CandidateKind;

    fn sample_candidate() -> Candidate {
        Candidate {
            id: Id::new(),
            kind: CandidateKind::Task,
            title: "Скинуть отчёт".into(),
            due: None,
            start: None,
            end: None,
            period: None,
            confidence: 0.7,
            alternatives: vec![],
            evidence: "скинь отчёт до пятницы".into(),
            source_item: Id::new(),
            created_at: Local::now(),
        }
    }

    #[test]
    fn repository_put_get_list_delete() {
        let repo: InMemoryRepository<Candidate> = InMemoryRepository::new();
        let c = sample_candidate();
        repo.put(&c).unwrap();
        assert_eq!(repo.get(c.id).unwrap().as_ref(), Some(&c));
        assert_eq!(repo.list().unwrap().len(), 1);
        repo.delete(c.id).unwrap();
        assert!(repo.get(c.id).unwrap().is_none());
    }

    #[test]
    fn fake_clock_is_settable() {
        let t = Local::now();
        let clock = FakeClock::new(t);
        assert_eq!(clock.now(), t);
    }

    #[test]
    fn queue_enqueue_defaults_pending_and_keeps_state() {
        let queue = InMemoryQueue::new();
        let c = sample_candidate();
        queue.enqueue(&c).unwrap();
        assert_eq!(
            queue.get_item(c.id).unwrap().unwrap().state,
            QueueState::Pending
        );
        queue.set_state(c.id, QueueState::Approved, None).unwrap();
        queue.enqueue(&c).unwrap();
        assert_eq!(
            queue.get_item(c.id).unwrap().unwrap().state,
            QueueState::Approved
        );
    }
}
