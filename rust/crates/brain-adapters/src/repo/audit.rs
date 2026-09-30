//! Журнал действий (`audit_log`).

use rusqlite::params;

use brain_core::error::Result;
use brain_core::model::AuditEntry;
use brain_core::ports::AuditLog;

use super::common::{
    actor_from_str, actor_to_str, from_epoch, parse_id, storage_err, to_epoch, to_sql,
};
use crate::db::Db;

/// Журнал действий поверх SQLite.
pub struct AuditRepo {
    db: Db,
}

impl AuditRepo {
    /// Создать репозиторий поверх базы.
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Все записи журнала (по времени).
    pub fn list(&self) -> Result<Vec<AuditEntry>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, ts, actor, action, entity, entity_id, payload \
                 FROM audit_log ORDER BY ts, id",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![], |row| {
                (|| -> Result<AuditEntry> {
                    let id: String = row.get("id").map_err(storage_err)?;
                    let ts: i64 = row.get("ts").map_err(storage_err)?;
                    let actor: String = row.get("actor").map_err(storage_err)?;
                    let action: String = row.get("action").map_err(storage_err)?;
                    let entity: String = row.get("entity").map_err(storage_err)?;
                    let entity_id: Option<String> = row.get("entity_id").map_err(storage_err)?;
                    let payload: Option<String> = row.get("payload").map_err(storage_err)?;
                    Ok(AuditEntry {
                        id: parse_id(&id)?,
                        ts: from_epoch(ts)?,
                        actor: actor_from_str(&actor)?,
                        action,
                        entity,
                        entity_id: entity_id.as_deref().map(parse_id).transpose()?,
                        payload,
                    })
                })()
                .map_err(to_sql)
            })
            .map_err(storage_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage_err)
    }
}

impl AuditLog for AuditRepo {
    fn record(&self, entry: &AuditEntry) -> Result<()> {
        let conn = self.db.lock();
        conn.execute(
            "INSERT INTO audit_log (id, ts, actor, action, entity, entity_id, payload) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.id.to_string(),
                to_epoch(entry.ts),
                actor_to_str(entry.actor),
                entry.action,
                entry.entity,
                entry.entity_id.map(|i| i.to_string()),
                entry.payload,
            ],
        )
        .map_err(storage_err)?;
        Ok(())
    }
}
