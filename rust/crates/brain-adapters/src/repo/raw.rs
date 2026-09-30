//! Репозиторий сырья (`raw_items`).

use rusqlite::{Row, params};
use tracing::debug;

use brain_core::error::Result;
use brain_core::id::Id;
use brain_core::model::{Attachment, ChatRef, RawItem};
use brain_core::ports::Repository;

use super::common::{
    from_epoch, json_err, parse_id, source_from_str, source_to_str, storage_err, to_epoch, to_sql,
};
use crate::db::Db;

/// Репозиторий сырья.
pub struct RawItemRepo {
    db: Db,
}

impl RawItemRepo {
    /// Создать репозиторий поверх базы.
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

fn row_to_raw(row: &Row<'_>) -> Result<RawItem> {
    let id: String = row.get("id").map_err(storage_err)?;
    let source: String = row.get("source").map_err(storage_err)?;
    let external_id: Option<String> = row.get("external_id").map_err(storage_err)?;
    let text: String = row.get("text").map_err(storage_err)?;
    let attachments: String = row.get("attachments").map_err(storage_err)?;
    let chat_id: Option<String> = row.get("chat_id").map_err(storage_err)?;
    let chat_title: Option<String> = row.get("chat_title").map_err(storage_err)?;
    let received_at: i64 = row.get("received_at").map_err(storage_err)?;

    let source = source_from_str(&source)?;
    let attachments: Vec<Attachment> = serde_json::from_str(&attachments).map_err(json_err)?;
    let chat_ref = chat_id.map(|chat_id| ChatRef {
        source,
        chat_id,
        title: chat_title,
    });

    Ok(RawItem {
        id: parse_id(&id)?,
        source,
        external_id,
        text,
        attachments,
        chat_ref,
        received_at: from_epoch(received_at)?,
    })
}

impl Repository<RawItem> for RawItemRepo {
    fn get(&self, id: Id) -> Result<Option<RawItem>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, source, external_id, text, attachments, chat_id, chat_title, received_at \
                 FROM raw_items WHERE id = ?1",
            )
            .map_err(storage_err)?;
        let mut rows = stmt.query([id.to_string()]).map_err(storage_err)?;
        match rows.next().map_err(storage_err)? {
            Some(row) => Ok(Some(row_to_raw(row)?)),
            None => Ok(None),
        }
    }

    fn put(&self, item: &RawItem) -> Result<()> {
        let conn = self.db.lock();
        let attachments = serde_json::to_string(&item.attachments).map_err(json_err)?;
        let (chat_id, chat_title) = match &item.chat_ref {
            Some(c) => (Some(c.chat_id.clone()), c.title.clone()),
            None => (None, None),
        };
        conn.execute(
            "INSERT INTO raw_items
               (id, source, external_id, text, attachments, chat_id, chat_title, received_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(id) DO UPDATE SET
               source = excluded.source, external_id = excluded.external_id, text = excluded.text,
               attachments = excluded.attachments, chat_id = excluded.chat_id,
               chat_title = excluded.chat_title, received_at = excluded.received_at",
            params![
                item.id.to_string(),
                source_to_str(item.source),
                item.external_id,
                item.text,
                attachments,
                chat_id,
                chat_title,
                to_epoch(item.received_at),
            ],
        )
        .map_err(storage_err)?;
        debug!(id = %item.id, "raw_item сохранён");
        Ok(())
    }

    fn delete(&self, id: Id) -> Result<()> {
        let conn = self.db.lock();
        conn.execute("DELETE FROM raw_items WHERE id = ?1", [id.to_string()])
            .map_err(storage_err)?;
        Ok(())
    }

    fn list(&self) -> Result<Vec<RawItem>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, source, external_id, text, attachments, chat_id, chat_title, received_at \
                 FROM raw_items ORDER BY received_at DESC",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![], |row| row_to_raw(row).map_err(to_sql))
            .map_err(storage_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage_err)
    }
}
