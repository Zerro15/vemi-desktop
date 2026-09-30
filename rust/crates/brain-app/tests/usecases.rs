//! Сквозные сценарии `brain-app` на двойниках из ядра (M0-10 … M0-12).

use chrono::{DateTime, Local, NaiveDate};

use brain_app::{ingest, review};
use brain_core::cascade::CascadeEngine;
use brain_core::extract::RuleEngine;
use brain_core::id::Id;
use brain_core::inference::NoopInference;
use brain_core::model::{Event, QueueItem, QueueState, RawItem, SourceKind, Task};
use brain_core::ports::{Queue, Repository};
use brain_core::testkit::{
    FakeClock, InMemoryQueue, InMemoryRepository, PlainUnitOfWork, RecordingAudit,
};

fn now() -> DateTime<Local> {
    NaiveDate::from_ymd_opt(2026, 9, 28)
        .unwrap()
        .and_hms_opt(13, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .single()
        .unwrap()
}

fn at(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> DateTime<Local> {
    NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(hh, mm, 0)
        .unwrap()
        .and_local_timezone(Local)
        .single()
        .unwrap()
}

fn raw(text: &str) -> RawItem {
    RawItem {
        id: Id::new(),
        source: SourceKind::Telegram,
        external_id: None,
        text: text.into(),
        attachments: vec![],
        chat_ref: None,
        received_at: now(),
    }
}

struct Harness {
    clock: FakeClock,
    raw_repo: InMemoryRepository<RawItem>,
    queue: InMemoryQueue,
    tasks: InMemoryRepository<Task>,
    events: InMemoryRepository<Event>,
    audit: RecordingAudit,
    uow: PlainUnitOfWork,
    engine: CascadeEngine<RuleEngine<FakeClock>, NoopInference>,
}

impl Harness {
    fn new() -> Self {
        Self {
            clock: FakeClock::new(now()),
            raw_repo: InMemoryRepository::new(),
            queue: InMemoryQueue::new(),
            tasks: InMemoryRepository::new(),
            events: InMemoryRepository::new(),
            audit: RecordingAudit::new(),
            uow: PlainUnitOfWork,
            engine: CascadeEngine::new(RuleEngine::new(FakeClock::new(now())), NoopInference),
        }
    }

    async fn ingest(&self, text: &str) -> Vec<QueueItem> {
        ingest::ingest(
            &raw(text),
            &self.raw_repo,
            &self.queue,
            &self.engine,
            &self.audit,
            &self.uow,
            &self.clock,
        )
        .await
        .unwrap()
    }

    fn approve(
        &self,
        id: Id,
        chosen: Option<DateTime<Local>>,
    ) -> brain_core::error::Result<review::Outcome> {
        review::approve(
            id,
            chosen,
            &self.queue,
            &self.tasks,
            &self.events,
            &self.audit,
            &self.uow,
            &self.clock,
        )
    }
}

#[tokio::test]
async fn ingest_then_approve_creates_task() {
    let h = Harness::new();
    let queued = h.ingest("скинь отчёт до пятницы").await;
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].state, QueueState::Pending);
    let id = queued[0].id();

    let outcome = h.approve(id, None).unwrap();
    assert!(matches!(outcome, review::Outcome::Task(_)));
    assert_eq!(h.tasks.list().unwrap().len(), 1);
    assert_eq!(h.events.list().unwrap().len(), 0);
    assert_eq!(h.queue.list_by_state(QueueState::Pending).unwrap().len(), 0);
    assert!(h.audit.actions().iter().any(|a| a == "approve.task"));
    assert_eq!(h.raw_repo.list().unwrap().len(), 1, "сырьё сохранено");
}

#[tokio::test]
async fn ingest_then_approve_creates_event() {
    let h = Harness::new();
    let queued = h.ingest("созвон завтра в 15:00").await;
    let id = queued[0].id();

    let outcome = h.approve(id, None).unwrap();
    assert!(matches!(outcome, review::Outcome::Event(_)));

    let events = h.events.list().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].start.date_naive(),
        NaiveDate::from_ymd_opt(2026, 9, 29).unwrap()
    );
    // Конец не был задан — получил дефолт +1 час.
    assert_eq!(events[0].end - events[0].start, chrono::Duration::hours(1));
}

#[tokio::test]
async fn approved_event_can_override_time() {
    let h = Harness::new();
    let queued = h.ingest("встреча в восемь").await;
    let id = queued[0].id();

    // Пользователь выбрал вариант вручную (например, из alternatives).
    let chosen = at(2026, 9, 28, 8, 0);
    h.approve(id, Some(chosen)).unwrap();
    let events = h.events.list().unwrap();
    assert_eq!(events[0].start, chosen);
}

#[tokio::test]
async fn reject_creates_nothing() {
    let h = Harness::new();
    let queued = h.ingest("скинь отчёт до пятницы").await;
    let id = queued[0].id();

    let outcome = review::reject(id, &h.queue, &h.audit, &h.uow, &h.clock).unwrap();
    assert_eq!(outcome, review::Outcome::Rejected);
    assert_eq!(h.tasks.list().unwrap().len(), 0);
    assert_eq!(h.events.list().unwrap().len(), 0);
    assert_eq!(
        h.queue.list_by_state(QueueState::Rejected).unwrap().len(),
        1
    );
    assert!(h.audit.actions().iter().any(|a| a == "reject"));
}

#[tokio::test]
async fn edit_updates_candidate_and_audits() {
    let h = Harness::new();
    let queued = h.ingest("скинь отчёт до пятницы").await;
    let id = queued[0].id();
    let mut edited = queued[0].candidate.clone();
    edited.title = "Отправить отчёт".into();

    let outcome = review::edit(id, &edited, &h.queue, &h.audit, &h.uow, &h.clock).unwrap();
    assert_eq!(outcome, review::Outcome::Edited);
    let item = h.queue.get_item(id).unwrap().unwrap();
    assert_eq!(item.candidate.title, "Отправить отчёт");
    assert_eq!(item.state, QueueState::Edited);
    assert!(h.audit.actions().iter().any(|a| a == "edit"));
}

#[tokio::test]
async fn note_candidate_is_rejected_until_markdown_store() {
    use brain_core::model::{Candidate, CandidateKind};
    let h = Harness::new();
    let candidate = Candidate {
        id: Id::new(),
        kind: CandidateKind::Note,
        title: "Идея".into(),
        due: None,
        start: None,
        end: None,
        period: None,
        confidence: 0.6,
        alternatives: vec![],
        evidence: "идея".into(),
        source_item: Id::new(),
        created_at: now(),
    };
    h.queue.enqueue(&candidate).unwrap();

    let err = h.approve(candidate.id, None).unwrap_err();
    assert!(
        matches!(err, brain_core::error::DomainError::Invalid(_)),
        "заметка должна давать явную ошибку, а не молчаливый no-op"
    );
}

#[tokio::test]
async fn double_approve_is_rejected() {
    let h = Harness::new();
    let queued = h.ingest("скинь отчёт до пятницы").await;
    let id = queued[0].id();

    h.approve(id, None).unwrap();
    assert!(
        h.approve(id, None).is_err(),
        "повторное решение должно быть отклонено"
    );
}
