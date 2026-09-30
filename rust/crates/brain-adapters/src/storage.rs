//! Хранилище: открытие SQLite и миграции (M0-7).

use std::path::Path;

use brain_core::error::{DomainError, Result};
use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

/// Набор миграций схемы. **Только добавляем; применённые не редактируем.**
pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(include_str!("../migrations/0001_init.sql")),
        M::up(include_str!("../migrations/0002_schema_v1.sql")),
    ])
}

/// Открыть файловую БД, применив миграции.
pub fn open(path: impl AsRef<Path>) -> Result<Connection> {
    let conn = Connection::open(path).map_err(storage_err)?;
    prepare(conn)
}

/// Открыть БД в памяти (тесты).
pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory().map_err(storage_err)?;
    prepare(conn)
}

fn prepare(mut conn: Connection) -> Result<Connection> {
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA foreign_keys=ON;
         PRAGMA busy_timeout=5000;",
    )
    .map_err(storage_err)?;
    migrations()
        .to_latest(&mut conn)
        .map_err(|e| DomainError::Storage(format!("миграции: {e}")))?;
    Ok(conn)
}

fn storage_err(e: rusqlite::Error) -> DomainError {
    DomainError::Storage(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_on_empty_db() {
        let conn = open_in_memory().unwrap();
        let count: i64 = conn
            .query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn migrations_are_idempotent() {
        let mut conn = open_in_memory().unwrap();
        // Повторное применение не должно падать (идемпотентность).
        migrations().to_latest(&mut conn).unwrap();
        migrations().to_latest(&mut conn).unwrap();
    }

    #[test]
    fn file_db_persists_data() {
        let dir = std::env::temp_dir().join(format!("brain-adapters-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("brain.db");

        {
            let conn = open(&path).unwrap();
            conn.execute(
                "INSERT INTO settings(key, value, updated_at) VALUES ('k', 'v', 0)",
                [],
            )
            .unwrap();
        }
        {
            let conn = open(&path).unwrap();
            let value: String = conn
                .query_row("SELECT value FROM settings WHERE key = 'k'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(value, "v");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_v1_has_all_tables() {
        let conn = open_in_memory().unwrap();
        let expected = [
            "raw_items",
            "candidates",
            "tasks",
            "events",
            "note_index",
            "chats",
            "audit_log",
            "outbox",
            "settings",
            "sync_state",
        ];
        for table in expected {
            let exists: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(exists, 1, "нет таблицы {table}");
        }

        // Инвариант: заметки — это файлы, а не таблица с содержимым.
        let notes_table: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'notes'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(notes_table, 0, "содержимое заметок не хранится в таблице");
    }

    #[test]
    fn fts5_is_available() {
        let conn = open_in_memory().unwrap();
        conn.execute_batch("CREATE VIRTUAL TABLE probe USING fts5(x);")
            .unwrap();
    }

    #[test]
    fn note_fts_indexes_and_searches() {
        let conn = open_in_memory().unwrap();
        // Так это делает индексатор: файл → note_index + note_fts.
        conn.execute(
            "INSERT INTO note_index(id, path, title, content_hash, file_mtime, indexed_at)
             VALUES ('n1', 'notes/proekt-alfa.md', 'Проект Альфа', 'hash', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO note_fts(note_id, title, body)
             VALUES ('n1', 'Проект Альфа', 'главные риски и сроки')",
            [],
        )
        .unwrap();

        let found: i64 = conn
            .query_row(
                "SELECT count(*) FROM note_fts WHERE note_fts MATCH 'риски'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(found, 1, "FTS5 должен найти заметку по слову");
    }

    #[test]
    fn tombstone_columns_exist() {
        let conn = open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO tasks(id, title, source_item, created_at, updated_at) \
             VALUES ('t1', 'x', 'raw-1', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE tasks SET deleted_at = 1, revision = revision + 1 WHERE id = 't1'",
            [],
        )
        .unwrap();
        let revision: i64 = conn
            .query_row("SELECT revision FROM tasks WHERE id = 't1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(revision, 2);
    }
}
