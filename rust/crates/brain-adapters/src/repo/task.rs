//! Репозиторий задач (`tasks`). Удаление — мягкое (`deleted_at`).

use rusqlite::{Row, params};
use tracing::debug;

use brain_core::error::Result;
use brain_core::id::Id;
use brain_core::model::Task;
use brain_core::ports::Repository;

use super::common::{
    date_from_str, date_to_str, from_epoch, parse_id, storage_err, task_status_from_str,
    task_status_to_str, to_epoch, to_sql,
};
use crate::db::Db;

fn row_to_task(row: &Row<'_>) -> Result<Task> {
    let id: String = row.get("id").map_err(storage_err)?;
    let title: String = row.get("title").map_err(storage_err)?;
    let due: Option<String> = row.get("due").map_err(storage_err)?;
    let status: String = row.get("status").map_err(storage_err)?;
    let source_item: String = row.get("source_item").map_err(storage_err)?;
    let created_at: i64 = row.get("created_at").map_err(storage_err)?;
    let revision: i64 = row.get("revision").map_err(storage_err)?;

    Ok(Task {
        id: parse_id(&id)?,
        title,
        due: due.as_deref().map(date_from_str).transpose()?,
        status: task_status_from_str(&status)?,
        source_item: parse_id(&source_item)?,
        created_at: from_epoch(created_at)?,
        revision: revision as u64,
    })
}

/// Репозиторий задач.
pub struct TaskRepo {
    db: Db,
}

impl TaskRepo {
    /// Создать репозиторий поверх базы.
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

impl Repository<Task> for TaskRepo {
    fn get(&self, id: Id) -> Result<Option<Task>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, title, due, status, source_item, created_at, revision FROM tasks \
                 WHERE id = ?1 AND deleted_at IS NULL",
            )
            .map_err(storage_err)?;
        let mut rows = stmt.query([id.to_string()]).map_err(storage_err)?;
        match rows.next().map_err(storage_err)? {
            Some(row) => Ok(Some(row_to_task(row)?)),
            None => Ok(None),
        }
    }

    fn put(&self, t: &Task) -> Result<()> {
        let conn = self.db.lock();
        conn.execute(
            "INSERT INTO tasks (id, title, due, status, source_item, created_at, updated_at, revision)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 1)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title, due = excluded.due, status = excluded.status,
               source_item = excluded.source_item, updated_at = unixepoch(),
               revision = tasks.revision + 1",
            params![
                t.id.to_string(),
                t.title,
                t.due.map(date_to_str),
                task_status_to_str(t.status),
                t.source_item.to_string(),
                to_epoch(t.created_at),
            ],
        )
        .map_err(storage_err)?;
        debug!(id = %t.id, "задача сохранена");
        Ok(())
    }

    fn delete(&self, id: Id) -> Result<()> {
        let conn = self.db.lock();
        conn.execute(
            "UPDATE tasks SET deleted_at = unixepoch(), updated_at = unixepoch(), \
             revision = revision + 1 WHERE id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
        )
        .map_err(storage_err)?;
        debug!(%id, "задача помечена удалённой");
        Ok(())
    }

    fn list(&self) -> Result<Vec<Task>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, title, due, status, source_item, created_at, revision FROM tasks \
                 WHERE deleted_at IS NULL ORDER BY (due IS NULL), due, created_at",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![], |row| row_to_task(row).map_err(to_sql))
            .map_err(storage_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage_err)
    }
}
