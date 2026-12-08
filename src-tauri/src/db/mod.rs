pub mod albums;
pub mod analytics;
pub mod queries;

use crate::error::AppError;
use rusqlite::Connection;
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

const SCHEMA_SQL: &str = include_str!("schema.sql");

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA_SQL)?;
        migrate_schema(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open_in_memory() -> Result<Self, AppError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA_SQL)?;
        migrate_schema(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn with_conn<F, T>(&self, f: F) -> Result<T, AppError>
    where
        F: FnOnce(&mut Connection) -> Result<T, AppError>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| AppError::Database("Database mutex poisoned".into()))?;
        f(&mut guard)
    }
}

fn migrate_schema(conn: &Connection) -> Result<(), AppError> {
    let mut stmt = conn.prepare("PRAGMA table_info(attachments)")?;
    let cols: HashSet<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect();

    if !cols.contains("vk_access_key") {
        conn.execute("ALTER TABLE attachments ADD COLUMN vk_access_key TEXT", [])?;
    }
    if !cols.contains("preview_local_path") {
        conn.execute("ALTER TABLE attachments ADD COLUMN preview_local_path TEXT", [])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn migrates_v20_database_adding_v21_columns() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("archive.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE attachments (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    message_id INTEGER NOT NULL,
                    peer_id INTEGER NOT NULL,
                    att_key TEXT NOT NULL,
                    att_type TEXT NOT NULL,
                    vk_owner_id INTEGER,
                    vk_media_id INTEGER,
                    date INTEGER,
                    title TEXT,
                    ext TEXT,
                    mime_type TEXT,
                    url TEXT,
                    local_path TEXT,
                    sha256 TEXT,
                    size_bytes INTEGER,
                    width INTEGER,
                    height INTEGER,
                    duration_sec INTEGER,
                    waveform_json TEXT,
                    transcript TEXT,
                    transcript_state TEXT,
                    metadata_json TEXT,
                    download_status TEXT NOT NULL DEFAULT 'pending',
                    error_message TEXT
                );",
            )
            .unwrap();
        }

        let db = Database::open(&db_path).unwrap();
        db.with_conn(|conn| {
            let mut stmt = conn.prepare("PRAGMA table_info(attachments)")?;
            let cols: HashSet<String> = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .filter_map(Result::ok)
                .collect();
            assert!(cols.contains("vk_access_key"));
            assert!(cols.contains("preview_local_path"));
            Ok(())
        })
        .unwrap();
    }
}
