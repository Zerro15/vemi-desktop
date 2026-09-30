//! Сценарий «принять сырьё» (M0-10): сохранить → извлечь → в очередь «Разбор».

use tracing::{debug, info};

use brain_core::error::Result;
use brain_core::model::{Actor, QueueItem, QueueState, RawItem};
use brain_core::ports::{AuditLog, Clock, ExtractionEngine, Queue, Repository, UnitOfWork};

use crate::entry::entry;

/// Принять сырьё: извлечь кандидатов и **атомарно** сохранить сырьё + кандидатов + журнал.
///
/// Извлечение выполняется **до** транзакции: не держим блокировку БД под вызовом модели.
pub async fn ingest<E: ExtractionEngine>(
    item: &RawItem,
    raw_items: &impl Repository<RawItem>,
    queue: &impl Queue,
    engine: &E,
    audit: &impl AuditLog,
    uow: &impl UnitOfWork,
    clock: &impl Clock,
) -> Result<Vec<QueueItem>> {
    let candidates = engine.extract(item).await?;
    debug!(raw_item = %item.id, count = candidates.len(), "извлечение завершено");

    uow.transaction(&mut || {
        raw_items.put(item)?;
        audit.record(&entry(
            clock,
            Actor::System,
            "ingest.raw",
            "raw_item",
            Some(item.id),
            None,
        ))?;
        for candidate in &candidates {
            queue.enqueue(candidate)?;
            audit.record(&entry(
                clock,
                Actor::Agent,
                "queue.enqueue",
                "candidate",
                Some(candidate.id),
                Some(&candidate.title),
            ))?;
        }
        Ok(())
    })?;

    let queued = candidates
        .into_iter()
        .map(|candidate| QueueItem {
            candidate,
            state: QueueState::Pending,
            decided_at: None,
            note: None,
        })
        .collect::<Vec<_>>();

    info!(raw_item = %item.id, queued = queued.len(), "сырьё принято");
    Ok(queued)
}
