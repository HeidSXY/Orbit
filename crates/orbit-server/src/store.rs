//! SQLite persistence layer for conversation history.
//!
//! Schema:
//! - sessions: one per unique conversation (identified by title hash)
//! - turns: one per Working→Idle cycle, stores the structured HTML

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection};
use tracing::info;

/// A persisted conversation session.
#[derive(Debug, Clone, serde::Serialize)]
#[allow(dead_code)]
pub struct Session {
    pub id: String,
    pub project: String,
    pub title: String,
    pub page_url: String,
    pub created_at: String,
    pub updated_at: String,
}

/// A persisted turn (one complete AI response).
#[derive(Debug, Clone, serde::Serialize)]
pub struct Turn {
    pub id: i64,
    pub session_id: String,
    pub ai_html: String,
    pub ai_text: String,
    pub source: String,
    pub created_at: String,
}

/// Thread-safe SQLite store.
pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    /// Open or create the database at the given path.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, rusqlite::Error> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let conn = Connection::open(path)?;

        // Enable WAL mode for better concurrent read performance
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;

        // Auto-migrate
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS sessions (
                id         TEXT PRIMARY KEY,
                project    TEXT NOT NULL,
                title      TEXT NOT NULL,
                page_url   TEXT DEFAULT '',
                created_at TEXT DEFAULT (datetime('now')),
                updated_at TEXT DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS turns (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id TEXT NOT NULL REFERENCES sessions(id),
                ai_html    TEXT NOT NULL,
                ai_text    TEXT DEFAULT '',
                source     TEXT DEFAULT 'tailwind',
                created_at TEXT DEFAULT (datetime('now'))
            );

            CREATE INDEX IF NOT EXISTS idx_turns_session
                ON turns(session_id, created_at);
            ",
        )?;

        info!("💾 Store opened: {}", path.display());

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Create or update a session. Returns the session ID.
    pub fn ensure_session(
        &self,
        id: &str,
        project: &str,
        title: &str,
        page_url: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO sessions (id, project, title, page_url)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                 updated_at = datetime('now'),
                 page_url = ?4",
            params![id, project, title, page_url],
        )?;
        info!("💾 Session ensured: {} ({})", title, id);
        Ok(())
    }

    /// Insert a new turn for a session.
    pub fn insert_turn(
        &self,
        session_id: &str,
        ai_html: &str,
        ai_text: &str,
        source: &str,
    ) -> Result<i64, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO turns (session_id, ai_html, ai_text, source)
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id, ai_html, ai_text, source],
        )?;
        let turn_id = conn.last_insert_rowid();

        // Update session timestamp
        conn.execute(
            "UPDATE sessions SET updated_at = datetime('now') WHERE id = ?1",
            params![session_id],
        )?;

        info!("💾 Turn #{} saved for session {}", turn_id, session_id);
        Ok(turn_id)
    }

    /// Get all turns for a session, ordered by creation time.
    pub fn get_turns(&self, session_id: &str) -> Result<Vec<Turn>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, ai_html, ai_text, source, created_at
             FROM turns WHERE session_id = ?1 ORDER BY created_at ASC",
        )?;
        let turns = stmt
            .query_map(params![session_id], |row| {
                Ok(Turn {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    ai_html: row.get(2)?,
                    ai_text: row.get(3)?,
                    source: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(turns)
    }

    /// Get all sessions, ordered by last update.
    #[allow(dead_code)]
    pub fn get_sessions(&self) -> Result<Vec<Session>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, project, title, page_url, created_at, updated_at
             FROM sessions ORDER BY updated_at DESC",
        )?;
        let sessions = stmt
            .query_map([], |row| {
                Ok(Session {
                    id: row.get(0)?,
                    project: row.get(1)?,
                    title: row.get(2)?,
                    page_url: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(sessions)
    }

    /// Get turn count for a session.
    #[allow(dead_code)]
    pub fn turn_count(&self, session_id: &str) -> Result<usize, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM turns WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> Store {
        Store::open(":memory:").expect("Failed to open in-memory store")
    }

    #[test]
    fn test_open_creates_tables() {
        let store = test_store();
        // Should not panic — tables exist
        let sessions = store.get_sessions().unwrap();
        assert!(sessions.is_empty());
    }

    #[test]
    fn test_ensure_session_and_get() {
        let store = test_store();
        store
            .ensure_session("sess1", "my-project", "My Title", "http://localhost")
            .unwrap();

        let sessions = store.get_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, "sess1");
        assert_eq!(sessions[0].project, "my-project");
        assert_eq!(sessions[0].title, "My Title");
    }

    #[test]
    fn test_ensure_session_upsert() {
        let store = test_store();
        store
            .ensure_session("sess1", "proj", "Title", "http://a")
            .unwrap();
        store
            .ensure_session("sess1", "proj", "Title", "http://b")
            .unwrap();

        let sessions = store.get_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].page_url, "http://b");
    }

    #[test]
    fn test_insert_and_get_turns() {
        let store = test_store();
        store.ensure_session("s1", "proj", "Title", "").unwrap();

        let id1 = store
            .insert_turn("s1", "<p>Hello</p>", "Hello", "notify")
            .unwrap();
        let id2 = store
            .insert_turn("s1", "<p>World</p>", "World", "tailwind")
            .unwrap();

        assert!(id2 > id1);

        let turns = store.get_turns("s1").unwrap();
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].ai_html, "<p>Hello</p>");
        assert_eq!(turns[0].source, "notify");
        assert_eq!(turns[1].ai_text, "World");
    }

    #[test]
    fn test_turn_count() {
        let store = test_store();
        store.ensure_session("s1", "p", "t", "").unwrap();

        assert_eq!(store.turn_count("s1").unwrap(), 0);

        store.insert_turn("s1", "a", "a", "notify").unwrap();
        store.insert_turn("s1", "b", "b", "notify").unwrap();

        assert_eq!(store.turn_count("s1").unwrap(), 2);
    }

    #[test]
    fn test_empty_session_returns_no_turns() {
        let store = test_store();
        let turns = store.get_turns("nonexistent").unwrap();
        assert!(turns.is_empty());
    }
}
