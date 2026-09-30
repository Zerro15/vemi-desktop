//! Разделяемый доступ к SQLite для репозиториев.
//!
//! `rusqlite::Connection` не `Sync`, а порт `Repository` требует `Send + Sync`,
//! поэтому соединение живёт за `Arc<ReentrantMutex<…>>`.
//!
//! Мьютекс **реентрантный**: use-case запускает транзакцию (держит блокировку) и
//! внутри неё вызывает методы репозиториев, которые берут блокировку повторно.

use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;

use brain_core::error::{DomainError, Result};
use brain_core::ports::UnitOfWork;
use parking_lot::{ReentrantMutex, ReentrantMutexGuard};
use rusqlite::Connection;
use tracing::debug;

use crate::storage;

thread_local! {
    /// Глубина вложенности транзакций на текущем потоке.
    static TX_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Уменьшает глубину при выходе (в т.ч. при панике).
struct DepthGuard;

impl Drop for DepthGuard {
    fn drop(&mut self) {
        TX_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Дескриптор базы, разделяемый репозиториями.
#[derive(Clone)]
pub struct Db {
    conn: Arc<ReentrantMutex<Connection>>,
}

impl Db {
    /// Открыть файловую БД (миграции применяются автоматически).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self::from_connection(storage::open(path)?))
    }

    /// Открыть БД в памяти (тесты).
    pub fn open_in_memory() -> Result<Self> {
        Ok(Self::from_connection(storage::open_in_memory()?))
    }

    /// Обернуть уже открытое соединение.
    pub fn from_connection(conn: Connection) -> Self {
        Self {
            conn: Arc::new(ReentrantMutex::new(conn)),
        }
    }

    pub(crate) fn lock(&self) -> ReentrantMutexGuard<'_, Connection> {
        self.conn.lock()
    }

    /// Выполнить набор операций **атомарно**.
    ///
    /// Замыкание должно быть синхронным и коротким (никаких `await` внутри):
    /// блокировка БД удерживается на всё время транзакции.
    ///
    /// Вложенный вызов безопасен: вместо второго `BEGIN` используется `SAVEPOINT`.
    pub fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T> {
        let conn = self.conn.lock();
        let depth = TX_DEPTH.with(Cell::get);
        let savepoint = format!("brain_sp_{depth}");
        let begin = if depth == 0 {
            "BEGIN IMMEDIATE".to_string()
        } else {
            format!("SAVEPOINT {savepoint}")
        };
        conn.execute_batch(&begin)
            .map_err(|e| DomainError::Storage(format!("begin: {e}")))?;
        TX_DEPTH.with(|d| d.set(depth + 1));
        let _guard = DepthGuard;

        match f() {
            Ok(value) => {
                let end = if depth == 0 {
                    "COMMIT".to_string()
                } else {
                    format!("RELEASE {savepoint}")
                };
                conn.execute_batch(&end)
                    .map_err(|e| DomainError::Storage(format!("commit: {e}")))?;
                if depth == 0 {
                    debug!("транзакция зафиксирована");
                }
                Ok(value)
            }
            Err(err) => {
                if depth == 0 {
                    let _ = conn.execute_batch("ROLLBACK");
                    debug!(error = %err, "транзакция откачена");
                } else {
                    let _ = conn.execute_batch(&format!("ROLLBACK TO {savepoint}"));
                    let _ = conn.execute_batch(&format!("RELEASE {savepoint}"));
                    debug!(error = %err, "вложенная транзакция откачена к savepoint");
                }
                Err(err)
            }
        }
    }
}

impl UnitOfWork for Db {
    fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T> {
        Db::transaction(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transaction_rolls_back_on_error() {
        let db = Db::open_in_memory().unwrap();

        // Успешная вставка вне транзакции — остаётся.
        {
            let conn = db.lock();
            conn.execute(
                "INSERT INTO settings(key, value, updated_at) VALUES ('a', '1', 0)",
                [],
            )
            .unwrap();
        }

        let result: Result<()> = db.transaction(&mut || {
            let conn = db.lock();
            conn.execute(
                "INSERT INTO settings(key, value, updated_at) VALUES ('b', '2', 0)",
                [],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
            Err(DomainError::Internal("намеренная ошибка".into()))
        });
        assert!(result.is_err());

        let conn = db.lock();
        let survived: i64 = conn
            .query_row("SELECT count(*) FROM settings WHERE key = 'a'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let rolled_back: i64 = conn
            .query_row("SELECT count(*) FROM settings WHERE key = 'b'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(survived, 1, "вне транзакции данные остаются");
        assert_eq!(
            rolled_back, 0,
            "откат должен убрать вставку внутри транзакции"
        );
    }

    #[test]
    fn nested_transaction_uses_savepoint() {
        let db = Db::open_in_memory().unwrap();

        let outer: Result<()> = db.transaction(&mut || {
            {
                let conn = db.lock();
                conn.execute(
                    "INSERT INTO settings(key, value, updated_at) VALUES ('outer', '1', 0)",
                    [],
                )
                .unwrap();
            }

            // Вложенная транзакция падает — не должна тронуть внешнюю.
            let inner: Result<()> = db.transaction(&mut || {
                {
                    let conn = db.lock();
                    conn.execute(
                        "INSERT INTO settings(key, value, updated_at) VALUES ('inner', '2', 0)",
                        [],
                    )
                    .unwrap();
                }
                Err(DomainError::Internal("вложенная ошибка".into()))
            });
            assert!(inner.is_err());
            Ok(())
        });
        assert!(outer.is_ok());

        let conn = db.lock();
        let count = |key: &str| -> i64 {
            conn.query_row("SELECT count(*) FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .unwrap()
        };
        assert_eq!(count("outer"), 1, "внешние данные сохранены");
        assert_eq!(count("inner"), 0, "вложенный откат отменён savepoint'ом");
    }
}
