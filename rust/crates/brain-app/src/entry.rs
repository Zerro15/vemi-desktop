//! Помощник для записей журнала.

use brain_core::id::Id;
use brain_core::model::{Actor, AuditEntry};
use brain_core::ports::Clock;

pub(crate) fn entry(
    clock: &impl Clock,
    actor: Actor,
    action: &str,
    entity: &str,
    entity_id: Option<Id>,
    payload: Option<&str>,
) -> AuditEntry {
    AuditEntry {
        id: Id::new(),
        ts: clock.now(),
        actor,
        action: action.to_string(),
        entity: entity.to_string(),
        entity_id,
        payload: payload.map(str::to_string),
    }
}
