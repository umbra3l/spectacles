use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::library::{BookFormat, ScannedBook};

const SCHEMA_VERSION: i64 = 5;

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    UnsupportedSchema { found: i64, supported: i64 },
    NonUtf8Path(PathBuf),
    UnknownFormat(String),
    InvalidProgress,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Sqlite(error) => write!(f, "library database error: {error}"),
            StoreError::UnsupportedSchema { found, supported } => write!(
                f,
                "library database schema {found} is newer than supported schema {supported}"
            ),
            StoreError::NonUtf8Path(path) => {
                write!(f, "book path is not valid UTF-8: {}", path.display())
            }
            StoreError::UnknownFormat(format) => {
                write!(f, "unknown book format in database: {format}")
            }
            StoreError::InvalidProgress => write!(f, "progress percent must be a finite number"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Sqlite(error) => Some(error),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        StoreError::Sqlite(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredBook {
    pub hash: String,
    pub path: String,
    pub format: BookFormat,
    pub size: u64,
    pub added_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub scanned: usize,
    pub imported: usize,
    pub already_present: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub hash: String,
    /// Format-specific locator, opaque to the store (JSON for the text reader).
    pub locator: String,
    /// Reading position from 0.0 to 1.0.
    pub percent: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    /// Globally unique UUID so highlights can sync between devices.
    pub id: String,
    pub hash: String,
    /// Format-specific anchor JSON (text offsets, PDF page/rects, EPUB CFI).
    pub locator: String,
    pub quote: String,
    pub note: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgressRow {
    pub hash: String,
    pub locator: String,
    pub percent: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAnnotationRow {
    pub id: String,
    pub hash: String,
    pub locator: String,
    pub quote: String,
    pub note: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncState {
    pub server_url: String,
    pub username: String,
    pub token: String,
    pub cursor: i64,
    pub last_sync_at: Option<i64>,
}

pub struct LibraryStore {
    conn: Connection,
}

impl LibraryStore {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        Self::from_conn(conn)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        Self::from_conn(conn)
    }

    fn from_conn(conn: Connection) -> Result<Self, StoreError> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // WAL keeps readers from blocking the importer; in-memory databases report "memory".
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<(), StoreError> {
        let mut version: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::UnsupportedSchema {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        while version < SCHEMA_VERSION {
            let tx = self.conn.transaction()?;
            match version {
                0 => tx.execute_batch(
                    "CREATE TABLE books (
                         hash TEXT PRIMARY KEY NOT NULL,
                         path TEXT NOT NULL,
                         format TEXT NOT NULL,
                         size INTEGER NOT NULL,
                         added_at INTEGER NOT NULL
                     );
                     CREATE INDEX books_added_at ON books (added_at DESC, hash ASC);",
                )?,
                1 => tx.execute_batch(
                    "CREATE TABLE progress (
                         hash TEXT PRIMARY KEY NOT NULL REFERENCES books(hash) ON DELETE CASCADE,
                         locator TEXT NOT NULL,
                         percent REAL NOT NULL,
                         updated_at INTEGER NOT NULL
                     );",
                )?,
                2 => tx.execute_batch(
                    "CREATE TABLE annotations (
                         id INTEGER PRIMARY KEY AUTOINCREMENT,
                         hash TEXT NOT NULL REFERENCES books(hash) ON DELETE CASCADE,
                         locator TEXT NOT NULL,
                         quote TEXT NOT NULL,
                         note TEXT NOT NULL DEFAULT '',
                         created_at INTEGER NOT NULL,
                         updated_at INTEGER NOT NULL
                     );
                     CREATE INDEX annotations_by_book
                         ON annotations (hash, created_at ASC, id ASC);",
                )?,
                3 => {
                    // Sync schema: UUID annotation ids, tombstones, dirty flags, sync state.
                    tx.execute_batch(
                        "ALTER TABLE progress ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
                         CREATE TABLE sync_state (
                             id INTEGER PRIMARY KEY CHECK (id = 1),
                             server_url TEXT NOT NULL DEFAULT '',
                             username TEXT NOT NULL DEFAULT '',
                             token TEXT NOT NULL DEFAULT '',
                             cursor INTEGER NOT NULL DEFAULT 0,
                             last_sync_at INTEGER
                         );
                         INSERT OR IGNORE INTO sync_state (id) VALUES (1);
                         CREATE TABLE annotations_v4 (
                             id TEXT PRIMARY KEY NOT NULL,
                             hash TEXT NOT NULL,
                             locator TEXT NOT NULL,
                             quote TEXT NOT NULL,
                             note TEXT NOT NULL DEFAULT '',
                             created_at INTEGER NOT NULL,
                             updated_at INTEGER NOT NULL,
                             deleted_at INTEGER,
                             dirty INTEGER NOT NULL DEFAULT 1
                         );",
                    )?;
                    let existing: Vec<(String, String, String, String, i64, i64)> = {
                        let mut statement = tx.prepare(
                            "SELECT hash, locator, quote, note, created_at, updated_at FROM annotations",
                        )?;
                        let rows = statement.query_map([], |row| {
                            Ok((
                                row.get(0)?,
                                row.get(1)?,
                                row.get(2)?,
                                row.get(3)?,
                                row.get(4)?,
                                row.get(5)?,
                            ))
                        })?;
                        let mut out = Vec::new();
                        for row in rows {
                            out.push(row?);
                        }
                        out
                    };
                    for (hash, locator, quote, note, created_at, updated_at) in existing {
                        tx.execute(
                            "INSERT INTO annotations_v4
                                 (id, hash, locator, quote, note, created_at, updated_at, dirty)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
                            params![
                                Uuid::new_v4().to_string(),
                                hash,
                                locator,
                                quote,
                                note,
                                created_at,
                                updated_at
                            ],
                        )?;
                    }
                    tx.execute_batch(
                        "DROP TABLE annotations;
                         ALTER TABLE annotations_v4 RENAME TO annotations;
                         CREATE INDEX annotations_by_book
                             ON annotations (hash, created_at ASC, id ASC);",
                    )?;
                }
                4 => tx.execute_batch(
                    "CREATE TABLE book_tombstones (
                         hash TEXT PRIMARY KEY NOT NULL,
                         deleted_at INTEGER NOT NULL
                     );",
                )?,
                _ => unreachable!("missing migration for schema version {version}"),
            }
            version += 1;
            tx.pragma_update(None, "user_version", version)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Insert unseen books; rows already present (by content hash) are left untouched.
    pub fn import_books(
        &mut self,
        books: &[ScannedBook],
        added_at: i64,
    ) -> Result<ImportSummary, StoreError> {
        let mut imported = 0;
        let mut already_present = 0;
        let tx = self.conn.transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT OR IGNORE INTO books (hash, path, format, size, added_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for book in books {
                let path = book
                    .path
                    .to_str()
                    .ok_or_else(|| StoreError::NonUtf8Path(book.path.clone()))?;
                let inserted = insert.execute(params![
                    book.hash,
                    path,
                    book.format.as_str(),
                    book.size as i64,
                    added_at,
                ])?;
                if inserted == 1 {
                    imported += 1;
                } else {
                    already_present += 1;
                }
            }
        }
        tx.commit()?;
        if imported > 0 {
            // A book added after the cursor moved on may have synced progress/annotations
            // waiting on the server; re-pull from the start (merges are idempotent).
            self.conn
                .execute("UPDATE sync_state SET cursor = 0 WHERE id = 1", [])?;
            // Re-importing a previously removed book resurrects it on the server.
            for book in books {
                self.conn.execute(
                    "DELETE FROM book_tombstones WHERE hash = ?1",
                    params![&book.hash],
                )?;
            }
        }
        Ok(ImportSummary {
            scanned: books.len(),
            imported,
            already_present,
        })
    }

    /// All books, newest import first, then by hash for a stable order within one import.
    pub fn list_books(&self) -> Result<Vec<StoredBook>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT hash, path, format, size, added_at FROM books
             ORDER BY added_at DESC, hash ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
        let mut books = Vec::new();
        for row in rows {
            let (hash, path, format, size, added_at) = row?;
            books.push(book_from_row(hash, path, format, size, added_at)?);
        }
        Ok(books)
    }

    pub fn get_book(&self, hash: &str) -> Result<Option<StoredBook>, StoreError> {
        let mut statement = self
            .conn
            .prepare("SELECT hash, path, format, size, added_at FROM books WHERE hash = ?1")?;
        let mut rows = statement.query_map(params![hash], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
        match rows.next() {
            Some(row) => {
                let (hash, path, format, size, added_at) = row?;
                Ok(Some(book_from_row(hash, path, format, size, added_at)?))
            }
            None => Ok(None),
        }
    }

    /// Upsert the reading position for an existing book.
    pub fn save_progress(
        &mut self,
        hash: &str,
        locator: &str,
        percent: f64,
        updated_at: i64,
    ) -> Result<(), StoreError> {
        if !percent.is_finite() {
            return Err(StoreError::InvalidProgress);
        }
        let percent = percent.clamp(0.0, 1.0);
        self.conn.execute(
            "INSERT INTO progress (hash, locator, percent, updated_at, dirty)
             VALUES (?1, ?2, ?3, ?4, 1)
             ON CONFLICT(hash) DO UPDATE SET
                 locator = excluded.locator,
                 percent = excluded.percent,
                 updated_at = excluded.updated_at,
                 dirty = 1",
            params![hash, locator, percent, updated_at],
        )?;
        Ok(())
    }

    pub fn get_progress(&self, hash: &str) -> Result<Option<Progress>, StoreError> {
        let mut statement = self
            .conn
            .prepare("SELECT hash, locator, percent, updated_at FROM progress WHERE hash = ?1")?;
        let mut rows = statement.query_map(params![hash], progress_from_row)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    /// All saved positions, most recently updated first.
    pub fn list_progress(&self) -> Result<Vec<Progress>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT hash, locator, percent, updated_at FROM progress ORDER BY updated_at DESC",
        )?;
        let rows = statement.query_map([], progress_from_row)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    /// Remove a book row; its progress cascades. Annotations are content-addressed
    /// and stay in the database (so re-importing the file restores highlights, and
    /// sync tombstones are not lost). A local tombstone queues the removal for sync.
    pub fn remove_book(&mut self, hash: &str, deleted_at: i64) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let removed = tx.execute("DELETE FROM books WHERE hash = ?1", params![hash])?;
        if removed > 0 {
            tx.execute(
                "INSERT INTO book_tombstones (hash, deleted_at) VALUES (?1, ?2)
                 ON CONFLICT(hash) DO UPDATE SET deleted_at = excluded.deleted_at",
                params![hash, deleted_at],
            )?;
        }
        tx.commit()?;
        Ok(removed > 0)
    }

    /// Remove a book row because another device deleted it (no new local tombstone).
    pub fn remove_book_from_remote(&mut self, hash: &str) -> Result<bool, StoreError> {
        let removed = self
            .conn
            .execute("DELETE FROM books WHERE hash = ?1", params![hash])?;
        Ok(removed > 0)
    }

    /// Insert a book downloaded from the sync server. Resets the sync cursor so its
    /// progress/annotations are pulled on the next round. Returns whether it was new.
    pub fn add_synced_book(
        &mut self,
        hash: &str,
        path: &str,
        format: &str,
        size: u64,
        added_at: i64,
    ) -> Result<bool, StoreError> {
        let parsed = BookFormat::parse(format)
            .ok_or_else(|| StoreError::UnknownFormat(format.to_string()))?;
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO books (hash, path, format, size, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![hash, path, parsed.as_str(), size as i64, added_at],
        )?;
        if inserted > 0 {
            self.conn
                .execute("DELETE FROM book_tombstones WHERE hash = ?1", params![hash])?;
            self.conn
                .execute("UPDATE sync_state SET cursor = 0 WHERE id = 1", [])?;
        }
        Ok(inserted > 0)
    }

    /// Local book removals waiting to be pushed to the sync server.
    pub fn pending_book_tombstones(&self) -> Result<Vec<(String, i64)>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT hash, deleted_at FROM book_tombstones ORDER BY deleted_at ASC, hash ASC",
        )?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn clear_book_tombstone(&mut self, hash: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM book_tombstones WHERE hash = ?1", params![hash])?;
        Ok(())
    }

    /// Save a highlight under a fresh UUID; returns the stored row.
    pub fn add_annotation(
        &mut self,
        hash: &str,
        locator: &str,
        quote: &str,
        note: &str,
        now: i64,
    ) -> Result<Annotation, StoreError> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO annotations (id, hash, locator, quote, note, created_at, updated_at, dirty)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 1)",
            params![id, hash, locator, quote, note, now],
        )?;
        Ok(Annotation {
            id,
            hash: hash.to_string(),
            locator: locator.to_string(),
            quote: quote.to_string(),
            note: note.to_string(),
            created_at: now,
            updated_at: now,
        })
    }

    /// Live annotations for one book, oldest first. Deleted tombstones are excluded.
    pub fn list_annotations(&self, hash: &str) -> Result<Vec<Annotation>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, hash, locator, quote, note, created_at, updated_at
             FROM annotations WHERE hash = ?1 AND deleted_at IS NULL
             ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = statement.query_map(params![hash], annotation_from_row)?;
        let mut annotations = Vec::new();
        for row in rows {
            annotations.push(row?);
        }
        Ok(annotations)
    }

    /// Replace an annotation's note; returns the updated row, or `None` if the id is unknown/deleted.
    pub fn update_annotation(
        &mut self,
        id: &str,
        note: &str,
        now: i64,
    ) -> Result<Option<Annotation>, StoreError> {
        let changed = self.conn.execute(
            "UPDATE annotations SET note = ?1, updated_at = ?2, dirty = 1
             WHERE id = ?3 AND deleted_at IS NULL",
            params![note, now, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let mut statement = self.conn.prepare(
            "SELECT id, hash, locator, quote, note, created_at, updated_at
             FROM annotations WHERE id = ?1",
        )?;
        let mut rows = statement.query_map(params![id], annotation_from_row)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    /// Tombstone an annotation (it stays for sync); returns whether it was live.
    pub fn delete_annotation(&mut self, id: &str, now: i64) -> Result<bool, StoreError> {
        let deleted = self.conn.execute(
            "UPDATE annotations SET deleted_at = ?2, updated_at = ?2, dirty = 1
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id, now],
        )?;
        Ok(deleted > 0)
    }

    /// Move a book to a new content hash (after an in-place edit), keeping its progress
    /// and annotations, and tombstone the old hash so other devices drop it.
    pub fn rekey_book(
        &mut self,
        old_hash: &str,
        new_hash: &str,
        size: u64,
        deleted_at: i64,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let (path, format): (String, String) = tx.query_row(
            "SELECT path, format FROM books WHERE hash = ?1",
            params![old_hash],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        // The edited book counts as newly added at re-key time so a stale tombstone
        // for the new hash on the sync server does not remove it again.
        tx.execute(
            "INSERT INTO books (hash, path, format, size, added_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_hash, path, format, size as i64, deleted_at],
        )?;
        tx.execute(
            "UPDATE progress SET hash = ?1, dirty = 1 WHERE hash = ?2",
            params![new_hash, old_hash],
        )?;
        tx.execute(
            "UPDATE annotations SET hash = ?1, dirty = 1 WHERE hash = ?2",
            params![new_hash, old_hash],
        )?;
        tx.execute(
            "INSERT INTO book_tombstones (hash, deleted_at) VALUES (?1, ?2)
             ON CONFLICT(hash) DO UPDATE SET deleted_at = excluded.deleted_at",
            params![old_hash, deleted_at],
        )?;
        tx.execute(
            "DELETE FROM book_tombstones WHERE hash = ?1",
            params![new_hash],
        )?;
        tx.execute("DELETE FROM books WHERE hash = ?1", params![old_hash])?;
        tx.commit()?;
        Ok(())
    }

    /// Read stored sync account/state (there is always one row after migration).
    pub fn sync_state(&self) -> Result<Option<SyncState>, StoreError> {
        self.conn
            .query_row(
                "SELECT server_url, username, token, cursor, last_sync_at
                 FROM sync_state WHERE id = 1",
                [],
                |row| {
                    Ok(SyncState {
                        server_url: row.get(0)?,
                        username: row.get(1)?,
                        token: row.get(2)?,
                        cursor: row.get(3)?,
                        last_sync_at: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn save_sync_account(
        &mut self,
        server_url: &str,
        username: &str,
        token: &str,
        cursor: i64,
        last_sync_at: Option<i64>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO sync_state (id, server_url, username, token, cursor, last_sync_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                 server_url = excluded.server_url,
                 username = excluded.username,
                 token = excluded.token,
                 cursor = excluded.cursor,
                 last_sync_at = excluded.last_sync_at",
            params![server_url, username, token, cursor, last_sync_at],
        )?;
        Ok(())
    }

    pub fn clear_sync_account(&mut self) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE sync_state SET server_url = '', username = '', token = '', cursor = 0,
                 last_sync_at = NULL WHERE id = 1",
            [],
        )?;
        Ok(())
    }

    /// Local rows waiting to be pushed to the sync server.
    pub fn pending_sync_count(&self) -> Result<usize, StoreError> {
        let progress: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM progress WHERE dirty = 1", [], |row| {
                    row.get(0)
                })?;
        let annotations: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM annotations WHERE dirty = 1",
            [],
            |row| row.get(0),
        )?;
        let tombstones: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM book_tombstones", [], |row| row.get(0))?;
        Ok((progress + annotations + tombstones) as usize)
    }

    pub fn dirty_progress(&self) -> Result<Vec<SyncProgressRow>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT hash, locator, percent, updated_at FROM progress WHERE dirty = 1
             ORDER BY updated_at ASC, hash ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SyncProgressRow {
                hash: row.get(0)?,
                locator: row.get(1)?,
                percent: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn dirty_annotations(&self) -> Result<Vec<SyncAnnotationRow>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, hash, locator, quote, note, created_at, updated_at, deleted_at
             FROM annotations WHERE dirty = 1 ORDER BY updated_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SyncAnnotationRow {
                id: row.get(0)?,
                hash: row.get(1)?,
                locator: row.get(2)?,
                quote: row.get(3)?,
                note: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
                deleted_at: row.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Merge a completed sync round: clear dirty flags on pushed rows (only when the
    /// local row still matches the pushed snapshot), apply remote rows (LWW by
    /// updated_at; an equal-timestamp conflict keeps a differing dirty local row),
    /// and advance the cursor.
    pub fn apply_sync(
        &mut self,
        pushed_progress: &[SyncProgressRow],
        pushed_annotations: &[SyncAnnotationRow],
        remote_progress: &[SyncProgressRow],
        remote_annotations: &[SyncAnnotationRow],
        cursor: i64,
        now: i64,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        for row in pushed_progress {
            tx.execute(
                "UPDATE progress SET dirty = 0
                 WHERE hash = ?1 AND locator = ?2 AND percent = ?3 AND updated_at = ?4",
                params![row.hash, row.locator, row.percent, row.updated_at],
            )?;
        }
        for row in pushed_annotations {
            tx.execute(
                "UPDATE annotations SET dirty = 0
                 WHERE id = ?1 AND hash = ?2 AND locator = ?3 AND quote = ?4 AND note = ?5
                   AND created_at = ?6 AND updated_at = ?7 AND deleted_at IS ?8",
                params![
                    row.id,
                    row.hash,
                    row.locator,
                    row.quote,
                    row.note,
                    row.created_at,
                    row.updated_at,
                    row.deleted_at
                ],
            )?;
        }
        for row in remote_progress {
            let percent = row.percent.clamp(0.0, 1.0);
            let local: Option<(String, f64, i64, bool)> = tx
                .query_row(
                    "SELECT locator, percent, updated_at, dirty FROM progress WHERE hash = ?1",
                    params![row.hash],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)),
                )
                .optional()?;
            match local {
                None => {
                    // Progress has a foreign key to books, so only keep rows for books
                    // already imported on this device. Importing a book resets the sync
                    // cursor, so skipped rows are re-pulled after import. (INSERT OR
                    // IGNORE does not ignore foreign-key violations in SQLite.)
                    let book_exists: Option<i64> = tx
                        .query_row(
                            "SELECT 1 FROM books WHERE hash = ?1",
                            params![row.hash],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if book_exists.is_some() {
                        tx.execute(
                            "INSERT INTO progress (hash, locator, percent, updated_at, dirty)
                             VALUES (?1, ?2, ?3, ?4, 0)",
                            params![row.hash, row.locator, percent, row.updated_at],
                        )?;
                    }
                }
                Some((locator, local_percent, local_updated, dirty)) => {
                    let same_payload = locator == row.locator && local_percent == percent;
                    let apply = row.updated_at > local_updated
                        || (row.updated_at == local_updated && (!dirty || same_payload));
                    if apply {
                        tx.execute(
                            "UPDATE progress SET locator = ?2, percent = ?3, updated_at = ?4, dirty = 0
                             WHERE hash = ?1",
                            params![row.hash, row.locator, percent, row.updated_at],
                        )?;
                    }
                }
            }
        }
        for row in remote_annotations {
            let local: Option<(SyncAnnotationRow, bool)> = tx
                .query_row(
                    "SELECT id, hash, locator, quote, note, created_at, updated_at, deleted_at, dirty
                     FROM annotations WHERE id = ?1",
                    params![row.id],
                    |r| {
                        Ok((
                            SyncAnnotationRow {
                                id: r.get(0)?,
                                hash: r.get(1)?,
                                locator: r.get(2)?,
                                quote: r.get(3)?,
                                note: r.get(4)?,
                                created_at: r.get(5)?,
                                updated_at: r.get(6)?,
                                deleted_at: r.get(7)?,
                            },
                            r.get::<_, i64>(8)? != 0,
                        ))
                    },
                )
                .optional()?;
            let apply = match local {
                None => true,
                Some((local, dirty)) => {
                    let same_payload = local.hash == row.hash
                        && local.locator == row.locator
                        && local.quote == row.quote
                        && local.note == row.note
                        && local.created_at == row.created_at
                        && local.deleted_at == row.deleted_at;
                    row.updated_at > local.updated_at
                        || (row.updated_at == local.updated_at && (!dirty || same_payload))
                }
            };
            if apply {
                tx.execute(
                    "INSERT INTO annotations
                         (id, hash, locator, quote, note, created_at, updated_at, deleted_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)
                     ON CONFLICT(id) DO UPDATE SET
                         hash = excluded.hash,
                         locator = excluded.locator,
                         quote = excluded.quote,
                         note = excluded.note,
                         created_at = excluded.created_at,
                         updated_at = excluded.updated_at,
                         deleted_at = excluded.deleted_at,
                         dirty = 0",
                    params![
                        row.id,
                        row.hash,
                        row.locator,
                        row.quote,
                        row.note,
                        row.created_at,
                        row.updated_at,
                        row.deleted_at
                    ],
                )?;
            }
        }
        tx.execute(
            "UPDATE sync_state SET cursor = ?1, last_sync_at = ?2 WHERE id = 1",
            params![cursor, now],
        )?;
        tx.commit()?;
        Ok(())
    }
}

fn annotation_from_row(row: &rusqlite::Row<'_>) -> Result<Annotation, rusqlite::Error> {
    Ok(Annotation {
        id: row.get(0)?,
        hash: row.get(1)?,
        locator: row.get(2)?,
        quote: row.get(3)?,
        note: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn progress_from_row(row: &rusqlite::Row<'_>) -> Result<Progress, rusqlite::Error> {
    Ok(Progress {
        hash: row.get(0)?,
        locator: row.get(1)?,
        percent: row.get(2)?,
        updated_at: row.get(3)?,
    })
}

fn book_from_row(
    hash: String,
    path: String,
    format: String,
    size: i64,
    added_at: i64,
) -> Result<StoredBook, StoreError> {
    let parsed = BookFormat::parse(&format).ok_or(StoreError::UnknownFormat(format))?;
    Ok(StoredBook {
        hash,
        path,
        format: parsed,
        size: size as u64,
        added_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::BookFormat;
    use std::path::PathBuf;

    fn scanned(hash: &str, path: &str) -> ScannedBook {
        ScannedBook {
            path: PathBuf::from(path),
            size: 42,
            hash: hash.to_string(),
            format: BookFormat::Epub,
        }
    }

    #[test]
    fn new_store_lists_no_books() {
        let store = LibraryStore::open_in_memory().unwrap();
        assert!(store.list_books().unwrap().is_empty());
    }

    #[test]
    fn import_inserts_books_and_lists_them() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        let books = vec![
            scanned("b-hash", "/books/b.epub"),
            scanned("a-hash", "/books/a.epub"),
        ];

        let summary = store.import_books(&books, 1_000).unwrap();

        assert_eq!(
            summary,
            ImportSummary {
                scanned: 2,
                imported: 2,
                already_present: 0
            }
        );
        let listed = store.list_books().unwrap();
        let hashes: Vec<&str> = listed.iter().map(|book| book.hash.as_str()).collect();
        assert_eq!(hashes, ["a-hash", "b-hash"]);
        assert_eq!(listed[0].path, "/books/a.epub");
        assert_eq!(listed[0].format, BookFormat::Epub);
        assert_eq!(listed[0].size, 42);
        assert_eq!(listed[0].added_at, 1_000);
    }

    #[test]
    fn reimport_is_idempotent() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        let books = vec![scanned("a-hash", "/books/a.epub")];
        store.import_books(&books, 1_000).unwrap();

        let summary = store.import_books(&books, 2_000).unwrap();

        assert_eq!(
            summary,
            ImportSummary {
                scanned: 1,
                imported: 0,
                already_present: 1
            }
        );
        let listed = store.list_books().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].added_at, 1_000,
            "existing row must not be rewritten"
        );
    }

    #[test]
    fn duplicate_hash_from_another_path_keeps_first_row() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store
            .import_books(&[scanned("same", "/first/a.epub")], 1)
            .unwrap();

        let summary = store
            .import_books(&[scanned("same", "/second/a.epub")], 2)
            .unwrap();

        assert_eq!(
            summary,
            ImportSummary {
                scanned: 1,
                imported: 0,
                already_present: 1
            }
        );
        assert_eq!(store.list_books().unwrap()[0].path, "/first/a.epub");
    }

    #[test]
    fn newer_imports_sort_first() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store
            .import_books(&[scanned("old", "/old.epub")], 1)
            .unwrap();
        store
            .import_books(&[scanned("new", "/new.epub")], 5)
            .unwrap();
        store
            .import_books(&[scanned("mid", "/mid.epub")], 3)
            .unwrap();

        let hashes: Vec<String> = store
            .list_books()
            .unwrap()
            .into_iter()
            .map(|book| book.hash)
            .collect();

        assert_eq!(hashes, ["new", "mid", "old"]);
    }

    #[test]
    fn database_persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let mut store = LibraryStore::open(&path).unwrap();
            store
                .import_books(&[scanned("persisted", "/a.epub")], 10)
                .unwrap();
        }

        let store = LibraryStore::open(&path).unwrap();

        let books = store.list_books().unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].hash, "persisted");
    }

    #[test]
    fn rejects_database_from_a_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", 99).unwrap();
        }

        let error = LibraryStore::open(&path).err().expect("open should fail");

        assert!(matches!(
            error,
            StoreError::UnsupportedSchema { found: 99, .. }
        ));
    }

    #[test]
    fn fetches_a_single_book_by_hash() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store
            .import_books(&[scanned("a", "/a.epub"), scanned("b", "/b.epub")], 10)
            .unwrap();

        let found = store.get_book("b").unwrap().expect("book b");

        assert_eq!(found.path, "/b.epub");
        assert!(store.get_book("missing").unwrap().is_none());
    }

    #[test]
    fn rejects_unknown_format_values() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();
        store
            .conn
            .execute("UPDATE books SET format = 'mobi' WHERE hash = 'a'", [])
            .unwrap();

        let error = store.list_books().unwrap_err();

        assert!(matches!(error, StoreError::UnknownFormat(ref value) if value == "mobi"));
    }

    #[test]
    fn saves_updates_and_lists_progress() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store
            .import_books(&[scanned("a", "/a.epub"), scanned("b", "/b.epub")], 1)
            .unwrap();

        assert!(store.get_progress("a").unwrap().is_none());
        store
            .save_progress("a", r#"{"kind":"scroll","ratio":0.4}"#, 0.4, 100)
            .unwrap();
        store.save_progress("b", "{}", 0.9, 200).unwrap();

        let first = store.get_progress("a").unwrap().expect("progress a");
        assert_eq!(first.percent, 0.4);
        assert_eq!(first.locator, r#"{"kind":"scroll","ratio":0.4}"#);
        assert_eq!(first.updated_at, 100);

        store.save_progress("a", "{}", 0.75, 300).unwrap();
        let updated = store.get_progress("a").unwrap().unwrap();
        assert_eq!(updated.percent, 0.75);
        assert_eq!(updated.updated_at, 300);

        let listed = store.list_progress().unwrap();
        let hashes: Vec<&str> = listed.iter().map(|entry| entry.hash.as_str()).collect();
        assert_eq!(hashes, ["a", "b"]);
    }

    #[test]
    fn clamps_progress_and_rejects_non_finite_values() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();

        store.save_progress("a", "{}", 1.5, 1).unwrap();
        assert_eq!(store.get_progress("a").unwrap().unwrap().percent, 1.0);
        store.save_progress("a", "{}", -0.2, 2).unwrap();
        assert_eq!(store.get_progress("a").unwrap().unwrap().percent, 0.0);
        assert!(matches!(
            store.save_progress("a", "{}", f64::NAN, 3),
            Err(StoreError::InvalidProgress)
        ));
        assert!(matches!(
            store.save_progress("a", "{}", f64::INFINITY, 3),
            Err(StoreError::InvalidProgress)
        ));
    }

    #[test]
    fn progress_for_unknown_book_is_rejected() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        assert!(store.save_progress("missing", "{}", 0.5, 1).is_err());
        assert!(store.get_progress("missing").unwrap().is_none());
    }

    #[test]
    fn migrates_a_version_1_database_to_progress() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE books (
                     hash TEXT PRIMARY KEY NOT NULL,
                     path TEXT NOT NULL,
                     format TEXT NOT NULL,
                     size INTEGER NOT NULL,
                     added_at INTEGER NOT NULL
                 );
                 CREATE INDEX books_added_at ON books (added_at DESC, hash ASC);
                 INSERT INTO books (hash, path, format, size, added_at)
                     VALUES ('legacy', '/legacy.epub', 'epub', 10, 1);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }

        let mut store = LibraryStore::open(&path).unwrap();

        assert_eq!(store.list_books().unwrap()[0].hash, "legacy");
        store.save_progress("legacy", "{}", 0.5, 10).unwrap();
        assert_eq!(store.get_progress("legacy").unwrap().unwrap().percent, 0.5);
        let annotation = store
            .add_annotation("legacy", "{}", "quoted text", "", 11)
            .unwrap();
        assert_eq!(store.list_annotations("legacy").unwrap(), [annotation]);
        assert_eq!(store.sync_state().unwrap().unwrap(), SyncState::default());
    }

    #[test]
    fn migrates_v3_annotations_and_progress_to_the_sync_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v3.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE books (
                     hash TEXT PRIMARY KEY NOT NULL,
                     path TEXT NOT NULL,
                     format TEXT NOT NULL,
                     size INTEGER NOT NULL,
                     added_at INTEGER NOT NULL
                 );
                 CREATE TABLE progress (
                     hash TEXT PRIMARY KEY NOT NULL REFERENCES books(hash) ON DELETE CASCADE,
                     locator TEXT NOT NULL,
                     percent REAL NOT NULL,
                     updated_at INTEGER NOT NULL
                 );
                 CREATE TABLE annotations (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     hash TEXT NOT NULL REFERENCES books(hash) ON DELETE CASCADE,
                     locator TEXT NOT NULL,
                     quote TEXT NOT NULL,
                     note TEXT NOT NULL DEFAULT '',
                     created_at INTEGER NOT NULL,
                     updated_at INTEGER NOT NULL
                 );
                 INSERT INTO books (hash, path, format, size, added_at)
                     VALUES ('book-a', '/book-a.epub', 'epub', 10, 1);
                 INSERT INTO progress (hash, locator, percent, updated_at)
                     VALUES ('book-a', '{}', 0.25, 5);
                 INSERT INTO annotations (hash, locator, quote, note, created_at, updated_at)
                     VALUES ('book-a', '{}', 'legacy quote', 'legacy note', 6, 7);
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        }

        let store = LibraryStore::open(&path).unwrap();

        let annotations = store.list_annotations("book-a").unwrap();
        assert_eq!(annotations.len(), 1);
        assert_eq!(annotations[0].id.len(), 36);
        assert!(annotations[0].id.chars().filter(|c| *c == '-').count() == 4);
        assert_eq!(annotations[0].quote, "legacy quote");
        assert_eq!(annotations[0].note, "legacy note");
        assert_eq!(annotations[0].created_at, 6);
        assert_eq!(store.get_progress("book-a").unwrap().unwrap().percent, 0.25);
        assert_eq!(store.pending_sync_count().unwrap(), 2);
        assert_eq!(store.dirty_annotations().unwrap()[0].deleted_at, None);
        assert_eq!(store.dirty_progress().unwrap().len(), 1);
    }

    #[test]
    fn apply_sync_clears_dirty_and_merges_remote_rows_last_write_wins() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();
        store.save_progress("a", "local", 0.4, 10).unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 1);

        let pushed = store.dirty_progress().unwrap();
        store.apply_sync(&pushed, &[], &[], &[], 5, 100).unwrap();
        let state = store.sync_state().unwrap().unwrap();
        assert_eq!(state.cursor, 5);
        assert_eq!(state.last_sync_at, Some(100));
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        // Remote row newer than local wins and is stored clean.
        store
            .apply_sync(
                &[],
                &[],
                &[SyncProgressRow {
                    hash: "a".into(),
                    locator: "remote".into(),
                    percent: 0.6,
                    updated_at: 15,
                }],
                &[],
                6,
                101,
            )
            .unwrap();
        let progress = store.get_progress("a").unwrap().unwrap();
        assert_eq!(progress.locator, "remote");
        assert_eq!(progress.percent, 0.6);
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        // An older remote row does not overwrite the newer local row.
        store
            .apply_sync(
                &[],
                &[],
                &[SyncProgressRow {
                    hash: "a".into(),
                    locator: "stale".into(),
                    percent: 0.1,
                    updated_at: 12,
                }],
                &[],
                7,
                102,
            )
            .unwrap();
        assert_eq!(store.get_progress("a").unwrap().unwrap().locator, "remote");

        // Remote annotation rows upsert, update, and tombstone cleanly.
        let local = store.add_annotation("a", "{}", "quote", "", 20).unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 1);
        let remote = SyncAnnotationRow {
            id: local.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            quote: "quote".into(),
            note: "from elsewhere".into(),
            created_at: 20,
            updated_at: 30,
            deleted_at: None,
        };
        store.apply_sync(&[], &[], &[], &[remote], 8, 103).unwrap();
        assert_eq!(
            store.list_annotations("a").unwrap()[0].note,
            "from elsewhere"
        );
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        let tombstone = SyncAnnotationRow {
            id: local.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            quote: "quote".into(),
            note: "from elsewhere".into(),
            created_at: 20,
            updated_at: 40,
            deleted_at: Some(40),
        };
        store
            .apply_sync(&[], &[], &[], &[tombstone], 9, 104)
            .unwrap();
        assert!(store.list_annotations("a").unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        // Local delete becomes a dirty tombstone waiting to be pushed.
        let second = store.add_annotation("a", "{}", "q2", "", 50).unwrap();
        assert!(store.delete_annotation(&second.id, 55).unwrap());
        assert!(!store.delete_annotation(&second.id, 56).unwrap());
        assert!(store.list_annotations("a").unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 1);
        let dirty = store.dirty_annotations().unwrap();
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].deleted_at, Some(55));
    }

    #[test]
    fn apply_sync_keeps_same_second_progress_edit_dirty() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();
        store.save_progress("a", "old", 0.4, 10).unwrap();
        let pushed = store.dirty_progress().unwrap();

        // The reader saves again within the same second while sync is in flight.
        store.save_progress("a", "new", 0.8, 10).unwrap();
        let echo = pushed.clone();
        store.apply_sync(&pushed, &[], &echo, &[], 5, 100).unwrap();

        let progress = store.get_progress("a").unwrap().unwrap();
        assert_eq!(progress.locator, "new");
        assert_eq!(progress.percent, 0.8);
        assert_eq!(store.pending_sync_count().unwrap(), 1);
        assert_eq!(store.dirty_progress().unwrap()[0].locator, "new");
    }

    #[test]
    fn apply_sync_keeps_same_second_annotation_edit_dirty() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();
        let annotation = store
            .add_annotation("a", "{}", "quote", "old note", 10)
            .unwrap();
        let pushed = store.dirty_annotations().unwrap();

        store
            .update_annotation(&annotation.id, "new note", 10)
            .unwrap();
        let echo = pushed.clone();
        store.apply_sync(&[], &pushed, &[], &echo, 5, 100).unwrap();

        let annotations = store.list_annotations("a").unwrap();
        assert_eq!(annotations[0].note, "new note");
        assert_eq!(store.pending_sync_count().unwrap(), 1);
        assert_eq!(store.dirty_annotations().unwrap()[0].note, "new note");
    }

    #[test]
    fn apply_sync_equal_timestamp_remote_keeps_dirty_local_but_updates_clean_local() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();
        store.save_progress("a", "local", 0.4, 10).unwrap();
        let annotation = store
            .add_annotation("a", "{}", "quote", "local note", 10)
            .unwrap();
        let remote_progress = SyncProgressRow {
            hash: "a".into(),
            locator: "remote".into(),
            percent: 0.6,
            updated_at: 10,
        };
        let remote_annotation = SyncAnnotationRow {
            id: annotation.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            quote: "quote".into(),
            note: "remote note".into(),
            created_at: 10,
            updated_at: 10,
            deleted_at: None,
        };
        store
            .apply_sync(
                &[],
                &[],
                std::slice::from_ref(&remote_progress),
                std::slice::from_ref(&remote_annotation),
                5,
                100,
            )
            .unwrap();
        assert_eq!(store.get_progress("a").unwrap().unwrap().locator, "local");
        assert_eq!(store.list_annotations("a").unwrap()[0].note, "local note");
        assert_eq!(store.pending_sync_count().unwrap(), 2);

        // Once pushed clean, an equal-timestamp differing remote payload wins.
        let pushed_progress = store.dirty_progress().unwrap();
        let pushed_annotations = store.dirty_annotations().unwrap();
        store
            .apply_sync(&pushed_progress, &pushed_annotations, &[], &[], 6, 101)
            .unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 0);
        store
            .apply_sync(&[], &[], &[remote_progress], &[remote_annotation], 7, 102)
            .unwrap();
        let progress = store.get_progress("a").unwrap().unwrap();
        assert_eq!(progress.locator, "remote");
        assert_eq!(progress.percent, 0.6);
        assert_eq!(store.list_annotations("a").unwrap()[0].note, "remote note");
        assert_eq!(store.pending_sync_count().unwrap(), 0);
    }

    #[test]
    fn apply_sync_clears_dirty_for_unchanged_pushed_rows() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();
        store.save_progress("a", "local", 0.4, 10).unwrap();
        let annotation = store
            .add_annotation("a", "{}", "quote", "note", 10)
            .unwrap();
        assert!(store.delete_annotation(&annotation.id, 11).unwrap());
        let pushed_progress = store.dirty_progress().unwrap();
        let pushed_annotations = store.dirty_annotations().unwrap();

        store
            .apply_sync(&pushed_progress, &pushed_annotations, &[], &[], 1, 100)
            .unwrap();

        assert_eq!(store.pending_sync_count().unwrap(), 0);
        assert!(store.dirty_progress().unwrap().is_empty());
        assert!(store.dirty_annotations().unwrap().is_empty());
    }

    #[test]
    fn rekeys_a_book_and_keeps_progress() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("old", "/a.md")], 10).unwrap();
        store.save_progress("old", "{}", 0.5, 20).unwrap();
        store
            .add_annotation("old", "{}", "moved quote", "note", 21)
            .unwrap();
        let pushed_progress = store.dirty_progress().unwrap();
        let pushed_annotations = store.dirty_annotations().unwrap();
        store
            .apply_sync(&pushed_progress, &pushed_annotations, &[], &[], 1, 30)
            .unwrap();
        // A stale tombstone on the new hash must be cleared by the rekey.
        store
            .conn
            .execute(
                "INSERT INTO book_tombstones (hash, deleted_at) VALUES ('new', 5)",
                [],
            )
            .unwrap();

        store.rekey_book("old", "new", 99, 40).unwrap();

        assert!(store.get_book("old").unwrap().is_none());
        let book = store.get_book("new").unwrap().expect("rekeyed book");
        assert_eq!(book.path, "/a.md");
        assert_eq!(book.size, 99);
        assert_eq!(
            book.added_at, 40,
            "re-keyed book counts as added at re-key time, not the original added_at"
        );
        assert!(store.get_progress("old").unwrap().is_none());
        assert_eq!(store.get_progress("new").unwrap().unwrap().percent, 0.5);
        assert!(store.list_annotations("old").unwrap().is_empty());
        let moved = store.list_annotations("new").unwrap();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].quote, "moved quote");
        assert_eq!(moved[0].hash, "new");
        assert_eq!(
            store.pending_book_tombstones().unwrap(),
            vec![("old".to_string(), 40)]
        );
        let dirty_progress = store.dirty_progress().unwrap();
        assert_eq!(dirty_progress.len(), 1);
        assert_eq!(dirty_progress[0].hash, "new");
        let dirty_annotations = store.dirty_annotations().unwrap();
        assert_eq!(dirty_annotations.len(), 1);
        assert_eq!(dirty_annotations[0].hash, "new");
        assert!(store.rekey_book("missing", "x", 1, 40).is_err());
    }

    #[test]
    fn remove_book_rolls_back_when_tombstone_write_fails() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 10).unwrap();
        store
            .conn
            .execute_batch(
                "CREATE TRIGGER fail_tombstone BEFORE INSERT ON book_tombstones
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )
            .unwrap();

        assert!(store.remove_book("a", 30).is_err());

        assert!(store.get_book("a").unwrap().is_some());
        assert!(store.pending_book_tombstones().unwrap().is_empty());
    }

    #[test]
    fn removes_a_book_and_its_progress() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store
            .import_books(&[scanned("a", "/a.epub"), scanned("b", "/b.epub")], 10)
            .unwrap();
        store.save_progress("a", "{}", 0.4, 20).unwrap();
        store.add_annotation("a", "{}", "quote", "", 21).unwrap();

        assert!(store.remove_book("a", 30).unwrap());
        assert!(!store.remove_book("missing", 30).unwrap());
        assert_eq!(
            store.pending_book_tombstones().unwrap(),
            vec![("a".to_string(), 30)]
        );

        assert!(store.get_book("a").unwrap().is_none());
        assert!(store.get_progress("a").unwrap().is_none());
        // Annotations are content-addressed and survive removing the book row.
        assert_eq!(store.list_annotations("a").unwrap().len(), 1);
        assert_eq!(store.list_books().unwrap().len(), 1);
        assert_eq!(store.get_book("b").unwrap().unwrap().path, "/b.epub");
    }

    #[test]
    fn annotations_are_stored_listed_updated_and_deleted() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();

        let first = store
            .add_annotation("a", r#"{"kind":"epub","cfi":"x"}"#, "quote one", "", 10)
            .unwrap();
        let second = store
            .add_annotation("a", "{}", "quote two", "note", 11)
            .unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(first.id.len(), 36);

        let listed = store.list_annotations("a").unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].quote, "quote one");
        assert_eq!(listed[1].note, "note");
        assert!(store.list_annotations("missing").unwrap().is_empty());

        let updated = store
            .update_annotation(&first.id, "my note", 20)
            .unwrap()
            .expect("updated annotation");
        assert_eq!(updated.note, "my note");
        assert_eq!(updated.updated_at, 20);
        assert_eq!(updated.created_at, 10);
        assert!(
            store
                .update_annotation("missing", "x", 1)
                .unwrap()
                .is_none()
        );

        assert!(store.delete_annotation(&second.id, 30).unwrap());
        assert!(!store.delete_annotation(&second.id, 31).unwrap());
        assert_eq!(store.list_annotations("a").unwrap().len(), 1);
        // Annotations are content-addressed: a row for a book not in this library is allowed (sync pull).
        assert!(store.add_annotation("missing", "{}", "q", "", 1).is_ok());
    }

    #[test]
    fn apply_sync_skips_remote_progress_for_books_not_in_the_library() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        // Empty library: pulling a progress row for an unknown book must not fail
        // with a foreign-key error; annotations are independent and still merge.
        let remote_progress = SyncProgressRow {
            hash: "not-here".into(),
            locator: "remote".into(),
            percent: 0.5,
            updated_at: 10,
        };
        let remote_annotation = SyncAnnotationRow {
            id: "ann-remote".into(),
            hash: "not-here".into(),
            locator: "{}".into(),
            quote: "from laptop".into(),
            note: "saved".into(),
            created_at: 10,
            updated_at: 10,
            deleted_at: None,
        };
        store
            .apply_sync(&[], &[], &[remote_progress], &[remote_annotation], 3, 100)
            .unwrap();
        assert!(store.list_progress().unwrap().is_empty());
        assert_eq!(store.list_annotations("not-here").unwrap().len(), 1);
        assert_eq!(store.sync_state().unwrap().unwrap().cursor, 3);

        // Once the book is imported, the cursor resets so the next sync re-pulls progress.
        store
            .import_books(&[scanned("not-here", "/not-here.epub")], 5)
            .unwrap();
        assert_eq!(store.sync_state().unwrap().unwrap().cursor, 0);
        store
            .apply_sync(
                &[],
                &[],
                &[SyncProgressRow {
                    hash: "not-here".into(),
                    locator: "remote".into(),
                    percent: 0.5,
                    updated_at: 10,
                }],
                &[],
                4,
                101,
            )
            .unwrap();
        let progress = store.get_progress("not-here").unwrap().unwrap();
        assert_eq!(progress.locator, "remote");
        assert_eq!(progress.percent, 0.5);
    }
}
