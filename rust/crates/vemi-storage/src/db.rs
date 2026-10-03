//! M0 WAL/migrations/UnitOfWork adapted to connection-local nesting and panic rollback.
use parking_lot::{ReentrantMutex, ReentrantMutexGuard};
use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};
use std::{path::Path, sync::Arc};
use vemi_core::{
    error::{DomainError, Result},
    id::Id,
    ports::UnitOfWork,
};

#[derive(Clone)]
pub struct Db {
    conn: Arc<ReentrantMutex<Connection>>,
}
impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if path.exists()
            && std::fs::metadata(path)
                .map_err(|_| DomainError::Storage)?
                .len()
                == 0
        {
            return Err(DomainError::Corrupt);
        }
        let mut conn = Connection::open(path).map_err(|_| DomainError::Corrupt)?;
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| DomainError::Corrupt)?;
        if version > 1 {
            return Err(DomainError::Corrupt);
        }
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;",
        )
        .map_err(|_| DomainError::Corrupt)?;
        Migrations::new(vec![M::up(include_str!(
            "../migrations/0001_materials.sql"
        ))])
        .to_latest(&mut conn)
        .map_err(|_| DomainError::Corrupt)?;
        let check: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|_| DomainError::Corrupt)?;
        if check != "ok" {
            return Err(DomainError::Corrupt);
        }
        conn.prepare("SELECT snapshot FROM materials LIMIT 0")
            .map_err(|_| DomainError::Corrupt)?;
        conn.execute(
            "INSERT INTO material_fts(material_fts) VALUES ('integrity-check')",
            [],
        )
        .map_err(|_| DomainError::Corrupt)?;
        Ok(Self {
            conn: Arc::new(ReentrantMutex::new(conn)),
        })
    }
    pub(crate) fn lock(&self) -> ReentrantMutexGuard<'_, Connection> {
        self.conn.lock()
    }
    pub fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T> {
        let conn = self.conn.lock();
        let nested = !conn.is_autocommit();
        let name = format!("vemi_{}", Id::new().to_string().replace('-', ""));
        let begin = if nested {
            format!("SAVEPOINT {name}")
        } else {
            "BEGIN IMMEDIATE".into()
        };
        let end = if nested {
            format!("RELEASE {name}")
        } else {
            "COMMIT".into()
        };
        let rollback = if nested {
            format!("ROLLBACK TO {name}; RELEASE {name}")
        } else {
            "ROLLBACK".into()
        };
        conn.execute_batch(&begin)
            .map_err(|_| DomainError::Storage)?;
        struct Rollback<'a> {
            conn: &'a Connection,
            sql: String,
            done: bool,
        }
        impl Drop for Rollback<'_> {
            fn drop(&mut self) {
                if !self.done {
                    let _ = self.conn.execute_batch(&self.sql);
                }
            }
        }
        let mut guard = Rollback {
            conn: &conn,
            sql: rollback,
            done: false,
        };
        let result = f()?;
        conn.execute_batch(&end).map_err(|_| DomainError::Storage)?;
        guard.done = true;
        Ok(result)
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
    fn outer_error_rolls_back_and_migrations_reopen() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("x.db");
        let db = Db::open(&path).unwrap();
        let result: Result<()> = db.transaction(&mut || {
            db.lock()
                .execute("INSERT INTO settings VALUES ('a','1')", [])
                .unwrap();
            Err(DomainError::Storage)
        });
        assert!(result.is_err());
        drop(db);
        let db = Db::open(&path).unwrap();
        let n: i64 = db
            .lock()
            .query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
    #[test]
    fn rollback_and_nested_savepoint() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("x.db")).unwrap();
        db.transaction(&mut || {
            db.lock()
                .execute("INSERT INTO settings VALUES ('a','1')", [])
                .unwrap();
            let result: Result<()> = db.transaction(&mut || {
                db.lock()
                    .execute("INSERT INTO settings VALUES ('b','2')", [])
                    .unwrap();
                Err(DomainError::Storage)
            });
            assert!(result.is_err());
            Ok(())
        })
        .unwrap();
        let n: i64 = db
            .lock()
            .query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }
    #[test]
    fn panic_rolls_back() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("x.db")).unwrap();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            db.transaction(&mut || -> Result<()> {
                db.lock()
                    .execute("INSERT INTO settings VALUES ('a','1')", [])
                    .unwrap();
                panic!("test")
            })
        }));
        assert!(db.lock().is_autocommit());
        let n: i64 = db
            .lock()
            .query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
    #[test]
    fn different_db_nesting_is_independent() {
        let d = tempfile::tempdir().unwrap();
        let a = Db::open(&d.path().join("a.db")).unwrap();
        let b = Db::open(&d.path().join("b.db")).unwrap();
        a.transaction(&mut || b.transaction(&mut || Ok(())))
            .unwrap();
    }
}
