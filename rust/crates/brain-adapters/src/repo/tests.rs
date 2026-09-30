//! Тесты репозиториев.

use chrono::{DateTime, Local, NaiveDate};

use brain_core::error::Result;
use brain_core::id::Id;
use brain_core::model::{
    Actor, Attachment, AuditEntry, Candidate, CandidateKind, ChatRef, DateRange, Event, QueueState,
    RawItem, SourceKind, Task, TaskStatus,
};
use brain_core::ports::{AuditLog, Queue, Repository};

use super::{AuditRepo, CandidateRepo, EventRepo, RawItemRepo, TaskRepo};
use crate::db::Db;

fn ts(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> DateTime<Local> {
    NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(hh, mm, 0)
        .unwrap()
        .and_local_timezone(Local)
        .single()
        .unwrap()
}

fn db() -> Db {
    Db::open_in_memory().unwrap()
}

/// Создать исходное сырьё и вернуть его id (кандидаты ссылаются на него по FK).
fn seed_raw(d: &Db) -> Id {
    let repo = RawItemRepo::new(d.clone());
    let item = RawItem {
        id: Id::new(),
        source: SourceKind::Telegram,
        external_id: None,
        text: "исходное сообщение".into(),
        attachments: vec![],
        chat_ref: None,
        received_at: ts(2026, 9, 28, 13, 0),
    };
    let id = item.id;
    repo.put(&item).unwrap();
    id
}

fn sample_candidate(source_item: Id) -> Candidate {
    Candidate {
        id: Id::new(),
        kind: CandidateKind::Task,
        title: "Скинь отчёт".into(),
        due: None,
        start: None,
        end: None,
        period: None,
        confidence: 0.7,
        alternatives: vec![],
        evidence: "скинь отчёт".into(),
        source_item,
        created_at: ts(2026, 9, 28, 13, 0),
    }
}

#[test]
fn raw_item_roundtrip() {
    let repo = RawItemRepo::new(db());
    let item = RawItem {
        id: Id::new(),
        source: SourceKind::Telegram,
        external_id: Some("msg-1".into()),
        text: "созвон завтра в 15:00".into(),
        attachments: vec![Attachment {
            id: Id::new(),
            filename: "a.png".into(),
            mime: "image/png".into(),
            size: 42,
            local_path: None,
        }],
        chat_ref: Some(ChatRef {
            source: SourceKind::Telegram,
            chat_id: "-100".into(),
            title: Some("Работа".into()),
        }),
        received_at: ts(2026, 9, 28, 13, 0),
    };
    repo.put(&item).unwrap();
    assert_eq!(repo.get(item.id).unwrap().as_ref(), Some(&item));
    assert_eq!(repo.list().unwrap().len(), 1);
    repo.delete(item.id).unwrap();
    assert!(repo.get(item.id).unwrap().is_none());
}

#[test]
fn task_roundtrip_revision_and_soft_delete() {
    let repo = TaskRepo::new(db());
    let t = Task {
        id: Id::new(),
        title: "Купить хлеб".into(),
        due: Some(NaiveDate::from_ymd_opt(2026, 10, 2).unwrap()),
        status: TaskStatus::Open,
        source_item: Id::new(),
        created_at: ts(2026, 9, 28, 13, 0),
        revision: 1,
    };
    repo.put(&t).unwrap();
    assert_eq!(repo.get(t.id).unwrap().as_ref(), Some(&t));

    repo.put(&t).unwrap();
    assert_eq!(repo.get(t.id).unwrap().unwrap().revision, 2);

    repo.delete(t.id).unwrap();
    assert!(
        repo.get(t.id).unwrap().is_none(),
        "мягко удалённая не видна"
    );
    assert_eq!(repo.list().unwrap().len(), 0);
}

#[test]
fn event_roundtrip() {
    let repo = EventRepo::new(db());
    let e = Event {
        id: Id::new(),
        title: "Созвон с Иваном".into(),
        start: ts(2026, 9, 29, 15, 0),
        end: ts(2026, 9, 29, 16, 0),
        location: Some("Zoom".into()),
        participants: vec!["Иван".into()],
        source_item: Id::new(),
        created_at: ts(2026, 9, 28, 13, 0),
        revision: 1,
    };
    repo.put(&e).unwrap();
    assert_eq!(repo.get(e.id).unwrap().as_ref(), Some(&e));
}

#[test]
fn candidate_roundtrip_with_period_and_alternatives() {
    let d = db();
    let repo = CandidateRepo::new(d.clone());
    let c = Candidate {
        id: Id::new(),
        kind: CandidateKind::Task,
        title: "Подготовь отчёт".into(),
        due: Some(NaiveDate::from_ymd_opt(2026, 10, 4).unwrap()),
        start: None,
        end: None,
        period: Some(DateRange {
            start: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
            end: NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(),
        }),
        confidence: 0.9,
        alternatives: vec![ts(2026, 9, 28, 8, 0), ts(2026, 9, 28, 20, 0)],
        evidence: "подготовь отчёт на выходных".into(),
        source_item: seed_raw(&d),
        created_at: ts(2026, 9, 28, 13, 0),
    };
    repo.put(&c).unwrap();
    assert_eq!(repo.get(c.id).unwrap().as_ref(), Some(&c));
}

#[test]
fn queue_state_defaults_pending_and_survives_candidate_update() {
    let d = db();
    let repo = CandidateRepo::new(d.clone());
    let mut c = sample_candidate(seed_raw(&d));
    repo.put(&c).unwrap();

    assert_eq!(repo.state_of(c.id).unwrap(), Some(QueueState::Pending));
    assert_eq!(repo.list_by_state(QueueState::Pending).unwrap().len(), 1);
    assert_eq!(
        repo.get_item(c.id).unwrap().map(|q| q.state),
        Some(QueueState::Pending)
    );

    repo.set_state(c.id, QueueState::Approved, Some("ок"))
        .unwrap();
    assert_eq!(repo.state_of(c.id).unwrap(), Some(QueueState::Approved));

    c.title = "Скинь отчёт (уточнено)".into();
    repo.put(&c).unwrap();
    assert_eq!(repo.state_of(c.id).unwrap(), Some(QueueState::Approved));
    assert_eq!(repo.list_by_state(QueueState::Pending).unwrap().len(), 0);
}

#[test]
fn audit_repo_records_and_lists() -> Result<()> {
    let repo = AuditRepo::new(db());
    let entry = AuditEntry {
        id: Id::new(),
        ts: ts(2026, 9, 28, 13, 0),
        actor: Actor::Agent,
        action: "queue.enqueue".into(),
        entity: "candidate".into(),
        entity_id: Some(Id::new()),
        payload: Some("Скинь отчёт".into()),
    };
    repo.record(&entry)?;
    let list = repo.list()?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0], entry);
    Ok(())
}
