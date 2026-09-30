//! Сценарий «разбор» (M0-11): approve / reject / edit.

use chrono::{DateTime, Duration, Local};
use tracing::info;

use brain_core::error::{DomainError, Result};
use brain_core::id::Id;
use brain_core::model::{
    Actor, Candidate, CandidateKind, Event, QueueItem, QueueState, Task, TaskStatus,
};
use brain_core::ports::{AuditLog, Clock, Queue, Repository, UnitOfWork};

use crate::entry::entry;

/// Итог решения по кандидату.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Создана задача.
    Task(Id),
    /// Создано событие.
    Event(Id),
    Rejected,
    Edited,
}

fn ensure_open(item: &QueueItem) -> Result<()> {
    if matches!(item.state, QueueState::Pending | QueueState::Edited) {
        Ok(())
    } else {
        Err(DomainError::Invalid(format!(
            "кандидат {} уже решён",
            item.id()
        )))
    }
}

/// Одобрить кандидата: создать задачу или событие и отметить решение.
///
/// `chosen` — выбранный вручную момент (например, из `alternatives` при неоднозначности);
/// если задан и это событие, он имеет приоритет над распознанным временем.
// Много аргументов — это осознанная «обвязка» портов в одном use-case.
#[allow(clippy::too_many_arguments)]
pub fn approve(
    id: Id,
    chosen: Option<DateTime<Local>>,
    queue: &impl Queue,
    tasks: &impl Repository<Task>,
    events: &impl Repository<Event>,
    audit: &impl AuditLog,
    uow: &impl UnitOfWork,
    clock: &impl Clock,
) -> Result<Outcome> {
    let item = queue
        .get_item(id)?
        .ok_or_else(|| DomainError::NotFound(format!("кандидат {id}")))?;
    ensure_open(&item)?;

    let c = &item.candidate;
    let outcome = match c.kind {
        CandidateKind::Task => {
            let task = Task {
                id: Id::new(),
                title: c.title.clone(),
                due: c.due,
                status: TaskStatus::Open,
                source_item: c.source_item,
                created_at: clock.now(),
                revision: 1,
            };
            let task_id = task.id;
            uow.transaction(&mut || {
                tasks.put(&task)?;
                queue.set_state(id, QueueState::Approved, None)?;
                audit.record(&entry(
                    clock,
                    Actor::User,
                    "approve.task",
                    "task",
                    Some(task_id),
                    Some(&task.title),
                ))?;
                Ok(())
            })?;
            Outcome::Task(task_id)
        }
        CandidateKind::Event => {
            let start = chosen
                .or(c.start)
                .ok_or_else(|| DomainError::Invalid("у события нет времени".into()))?;
            // Конец по умолчанию — +1 час (дефолт на этапе записи, а не в извлечении).
            let end = c.end.unwrap_or(start + Duration::hours(1));
            let event = Event {
                id: Id::new(),
                title: c.title.clone(),
                start,
                end,
                location: None,
                participants: vec![],
                source_item: c.source_item,
                created_at: clock.now(),
                revision: 1,
            };
            let event_id = event.id;
            uow.transaction(&mut || {
                events.put(&event)?;
                queue.set_state(id, QueueState::Approved, None)?;
                audit.record(&entry(
                    clock,
                    Actor::User,
                    "approve.event",
                    "event",
                    Some(event_id),
                    Some(&event.title),
                ))?;
                Ok(())
            })?;
            Outcome::Event(event_id)
        }
        CandidateKind::Note => {
            return Err(DomainError::Invalid(
                "заметки появятся вместе с markdown-хранилищем — отклоните или отредактируйте"
                    .into(),
            ));
        }
    };

    info!(%id, "кандидат одобрен");
    Ok(outcome)
}

/// Отклонить кандидата: эффектов нет.
pub fn reject(
    id: Id,
    queue: &impl Queue,
    audit: &impl AuditLog,
    uow: &impl UnitOfWork,
    clock: &impl Clock,
) -> Result<Outcome> {
    let item = queue
        .get_item(id)?
        .ok_or_else(|| DomainError::NotFound(format!("кандидат {id}")))?;
    ensure_open(&item)?;

    uow.transaction(&mut || {
        queue.set_state(id, QueueState::Rejected, None)?;
        audit.record(&entry(
            clock,
            Actor::User,
            "reject",
            "candidate",
            Some(id),
            None,
        ))?;
        Ok(())
    })?;

    info!(%id, "кандидат отклонён");
    Ok(Outcome::Rejected)
}

/// Поправить кандидата (пользователь изменил формулировку/время).
pub fn edit(
    id: Id,
    edited: &Candidate,
    queue: &impl Queue,
    audit: &impl AuditLog,
    uow: &impl UnitOfWork,
    clock: &impl Clock,
) -> Result<Outcome> {
    let item = queue
        .get_item(id)?
        .ok_or_else(|| DomainError::NotFound(format!("кандидат {id}")))?;
    ensure_open(&item)?;

    let mut c = item.candidate;
    c.title = edited.title.clone();
    c.due = edited.due;
    c.start = edited.start;
    c.end = edited.end;
    c.period = edited.period;
    c.confidence = edited.confidence;

    uow.transaction(&mut || {
        queue.enqueue(&c)?;
        queue.set_state(id, QueueState::Edited, None)?;
        audit.record(&entry(
            clock,
            Actor::User,
            "edit",
            "candidate",
            Some(id),
            Some(&c.title),
        ))?;
        Ok(())
    })?;

    info!(%id, "кандидат отредактирован");
    Ok(Outcome::Edited)
}
