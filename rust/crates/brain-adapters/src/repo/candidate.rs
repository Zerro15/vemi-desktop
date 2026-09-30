//! Репозиторий кандидатов и очередь «Разбор» (`candidates`).

use rusqlite::{Row, params};
use tracing::debug;

use brain_core::error::Result;
use brain_core::id::Id;
use brain_core::model::{Candidate, DateRange, QueueItem, QueueState};
use brain_core::ports::{Queue, Repository};

use super::common::{
    date_from_str, date_to_str, from_epoch, json_err, kind_from_str, kind_to_str, parse_id,
    state_from_str, state_to_str, storage_err, to_epoch, to_sql,
};
use crate::db::Db;

const CAND_SELECT: &str = "SELECT id, raw_item_id, kind, title, due, start_at, end_at, \
                           period_start, period_end, confidence, alternatives, evidence, created_at";

fn row_to_candidate(row: &Row<'_>) -> Result<Candidate> {
    let id: String = row.get("id").map_err(storage_err)?;
    let raw_item_id: String = row.get("raw_item_id").map_err(storage_err)?;
    let kind: String = row.get("kind").map_err(storage_err)?;
    let title: String = row.get("title").map_err(storage_err)?;
    let due: Option<String> = row.get("due").map_err(storage_err)?;
    let start_at: Option<i64> = row.get("start_at").map_err(storage_err)?;
    let end_at: Option<i64> = row.get("end_at").map_err(storage_err)?;
    let period_start: Option<String> = row.get("period_start").map_err(storage_err)?;
    let period_end: Option<String> = row.get("period_end").map_err(storage_err)?;
    let confidence: f64 = row.get("confidence").map_err(storage_err)?;
    let alternatives: String = row.get("alternatives").map_err(storage_err)?;
    let evidence: String = row.get("evidence").map_err(storage_err)?;
    let created_at: i64 = row.get("created_at").map_err(storage_err)?;

    let period = match (period_start, period_end) {
        (Some(s), Some(e)) => Some(DateRange {
            start: date_from_str(&s)?,
            end: date_from_str(&e)?,
        }),
        _ => None,
    };
    let alt_epochs: Vec<i64> = serde_json::from_str(&alternatives).map_err(json_err)?;
    let alternatives = alt_epochs
        .into_iter()
        .map(from_epoch)
        .collect::<Result<Vec<_>>>()?;

    Ok(Candidate {
        id: parse_id(&id)?,
        kind: kind_from_str(&kind)?,
        title,
        due: due.as_deref().map(date_from_str).transpose()?,
        start: start_at.map(from_epoch).transpose()?,
        end: end_at.map(from_epoch).transpose()?,
        period,
        confidence,
        alternatives,
        evidence,
        source_item: parse_id(&raw_item_id)?,
        created_at: from_epoch(created_at)?,
    })
}

/// Строка `candidates` вместе с колонками очереди → пункт очереди.
fn row_to_queue_item(row: &Row<'_>) -> Result<QueueItem> {
    let candidate = row_to_candidate(row)?;
    let state: String = row.get("state").map_err(storage_err)?;
    let decided_at: Option<i64> = row.get("decided_at").map_err(storage_err)?;
    let note: Option<String> = row.get("note").map_err(storage_err)?;
    Ok(QueueItem {
        candidate,
        state: state_from_str(&state)?,
        decided_at: decided_at.map(from_epoch).transpose()?,
        note,
    })
}

/// Репозиторий кандидатов (очередь «Разбор»).
pub struct CandidateRepo {
    db: Db,
}

impl CandidateRepo {
    /// Создать репозиторий поверх базы.
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Текущее состояние пункта.
    pub fn state_of(&self, id: Id) -> Result<Option<QueueState>> {
        let conn = self.db.lock();
        let mut stmt = conn
            .prepare("SELECT state FROM candidates WHERE id = ?1")
            .map_err(storage_err)?;
        let mut rows = stmt.query([id.to_string()]).map_err(storage_err)?;
        match rows.next().map_err(storage_err)? {
            Some(row) => {
                let state: String = row.get("state").map_err(storage_err)?;
                Ok(Some(state_from_str(&state)?))
            }
            None => Ok(None),
        }
    }
}

impl Queue for CandidateRepo {
    fn enqueue(&self, candidate: &Candidate) -> Result<()> {
        Repository::put(self, candidate)
    }

    fn get_item(&self, id: Id) -> Result<Option<QueueItem>> {
        let conn = self.db.lock();
        let sql = format!("{CAND_SELECT}, state, decided_at, note FROM candidates WHERE id = ?1");
        let mut stmt = conn.prepare(&sql).map_err(storage_err)?;
        let mut rows = stmt.query([id.to_string()]).map_err(storage_err)?;
        match rows.next().map_err(storage_err)? {
            Some(row) => Ok(Some(row_to_queue_item(row)?)),
            None => Ok(None),
        }
    }

    fn list_by_state(&self, state: QueueState) -> Result<Vec<QueueItem>> {
        let conn = self.db.lock();
        let sql = format!(
            "{CAND_SELECT}, state, decided_at, note FROM candidates \
             WHERE state = ?1 ORDER BY created_at"
        );
        let mut stmt = conn.prepare(&sql).map_err(storage_err)?;
        let rows = stmt
            .query_map([state_to_str(state)], |row| {
                row_to_queue_item(row).map_err(to_sql)
            })
            .map_err(storage_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage_err)
    }

    fn set_state(&self, id: Id, state: QueueState, note: Option<&str>) -> Result<()> {
        let conn = self.db.lock();
        conn.execute(
            "UPDATE candidates SET state = ?2, decided_at = unixepoch(), note = ?3 WHERE id = ?1",
            params![id.to_string(), state_to_str(state), note],
        )
        .map_err(storage_err)?;
        debug!(%id, state = state_to_str(state), "состояние кандидата изменено");
        Ok(())
    }
}

impl Repository<Candidate> for CandidateRepo {
    fn get(&self, id: Id) -> Result<Option<Candidate>> {
        let conn = self.db.lock();
        let sql = format!("{CAND_SELECT} FROM candidates WHERE id = ?1");
        let mut stmt = conn.prepare(&sql).map_err(storage_err)?;
        let mut rows = stmt.query([id.to_string()]).map_err(storage_err)?;
        match rows.next().map_err(storage_err)? {
            Some(row) => Ok(Some(row_to_candidate(row)?)),
            None => Ok(None),
        }
    }

    fn put(&self, c: &Candidate) -> Result<()> {
        let conn = self.db.lock();
        let alternatives = serde_json::to_string(
            &c.alternatives
                .iter()
                .map(|d| d.timestamp())
                .collect::<Vec<i64>>(),
        )
        .map_err(json_err)?;
        conn.execute(
            "INSERT INTO candidates
               (id, raw_item_id, kind, title, due, start_at, end_at, period_start, period_end,
                confidence, alternatives, evidence, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
               raw_item_id = excluded.raw_item_id, kind = excluded.kind, title = excluded.title,
               due = excluded.due, start_at = excluded.start_at, end_at = excluded.end_at,
               period_start = excluded.period_start, period_end = excluded.period_end,
               confidence = excluded.confidence, alternatives = excluded.alternatives,
               evidence = excluded.evidence",
            params![
                c.id.to_string(),
                c.source_item.to_string(),
                kind_to_str(c.kind),
                c.title,
                c.due.map(date_to_str),
                c.start.map(to_epoch),
                c.end.map(to_epoch),
                c.period.map(|p| date_to_str(p.start)),
                c.period.map(|p| date_to_str(p.end)),
                c.confidence,
                alternatives,
                c.evidence,
                to_epoch(c.created_at),
            ],
        )
        .map_err(storage_err)?;
        Ok(())
    }

    fn delete(&self, id: Id) -> Result<()> {
        let conn = self.db.lock();
        conn.execute("DELETE FROM candidates WHERE id = ?1", [id.to_string()])
            .map_err(storage_err)?;
        Ok(())
    }

    fn list(&self) -> Result<Vec<Candidate>> {
        let conn = self.db.lock();
        let sql = format!("{CAND_SELECT} FROM candidates ORDER BY created_at");
        let mut stmt = conn.prepare(&sql).map_err(storage_err)?;
        let rows = stmt
            .query_map(params![], |row| row_to_candidate(row).map_err(to_sql))
            .map_err(storage_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage_err)
    }
}
