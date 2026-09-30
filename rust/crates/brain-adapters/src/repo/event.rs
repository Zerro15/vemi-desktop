//! Репозиторий событий (`events`). Удаление — мягкое (`deleted_at`).

use rusqlite::{Row, params};
use tracing::debug;

use brain_core::error::Result;
use brain_core::id::Id;
use brain_core::model::Event;
use brain_core::ports::Repository;

use super::common::{from_epoch, json_err, parse_id, storage_err, to_epoch, to_sql};
use crate::db::Db;

fn row_to_event(row: &Row<'_>) -> Result<Event> {
    let id: String = row.get("id").map_err(storage_err)?;
    let title: String = row.get("title").map_err(storage_err)?;
    let start_at: i64 = row.get("start_at").map_err(storage_err)?;
    let end_at: i64 = row.get("end_at").map_err(storage_err)?;
    let location: Option<String> = row.get("location").map_err(storage_err)?;
    let participants: String = row.get("participants").map_err(storage_err)?;
    let source_item: String = row.get("source_item").map_err(storage_err)?;
    let created_at: i64 = row.get("created_at").map_err(storage_err)?;
    let revision: i64 = row.get("revision").map_err(storage_err)?;

    let participants: Vec<String> = serde_json::from_str(&participants).map_err(json_err)?;

    Ok(Event {
        id: parse_id(&id)?,
        title,
        start: from_epoch(start_at)?,
        end: from_epoch(end_at)?,
        location,
        participants,
        source_item: parse_id(&source_item)?,
        created_at: from_epoch(created_at)?,
        revision: revision as u64,
    })
}

/// Репозиторий событий.
pub struct EventRepo {
    db: Db,
}

impl EventRepo {
    /// Создать репозиторий поверх базы.
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

impl Repository<Event> for EventRepo {
    fn get(&self, id: Id) -> Result<Option<Event>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, title, start_at, end_at, location, participants, source_item, \
                 created_at, revision FROM events WHERE id = ?1 AND deleted_at IS NULL",
            )
            .map_err(storage_err)?;
        let mut rows = stmt.query([id.to_string()]).map_err(storage_err)?;
        match rows.next().map_err(storage_err)? {
            Some(row) => Ok(Some(row_to_event(row)?)),
            None => Ok(None),
        }
    }

    fn put(&self, e: &Event) -> Result<()> {
        let conn = self.db.lock();
        let participants = serde_json::to_string(&e.participants).map_err(json_err)?;
        conn.execute(
            "INSERT INTO events
               (id, title, start_at, end_at, location, participants, source_item,
                created_at, updated_at, revision)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, 1)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title, start_at = excluded.start_at, end_at = excluded.end_at,
               location = excluded.location, participants = excluded.participants,
               source_item = excluded.source_item, updated_at = unixepoch(),
               revision = events.revision + 1",
            params![
                e.id.to_string(),
                e.title,
                to_epoch(e.start),
                to_epoch(e.end),
                e.location,
                participants,
                e.source_item.to_string(),
                to_epoch(e.created_at),
            ],
        )
        .map_err(storage_err)?;
        debug!(id = %e.id, "событие сохранено");
        Ok(())
    }

    fn delete(&self, id: Id) -> Result<()> {
        let conn = self.db.lock();
        conn.execute(
            "UPDATE events SET deleted_at = unixepoch(), updated_at = unixepoch(), \
             revision = revision + 1 WHERE id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
        )
        .map_err(storage_err)?;
        debug!(%id, "событие помечено удалённым");
        Ok(())
    }

    fn list(&self) -> Result<Vec<Event>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, title, start_at, end_at, location, participants, source_item, \
                 created_at, revision FROM events WHERE deleted_at IS NULL ORDER BY start_at",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![], |row| row_to_event(row).map_err(to_sql))
            .map_err(storage_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage_err)
    }
}
