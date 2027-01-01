use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::library::{BookFormat, ScannedBook};

const SCHEMA_VERSION: i64 = 7;

const MAX_BOOKMARK_LOCATOR_BYTES: usize = 10_000;
const MAX_BOOKMARK_LABEL_BYTES: usize = 500;
const MAX_COLLECTION_NAME_CHARS: usize = 200;

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    UnsupportedSchema { found: i64, supported: i64 },
    NonUtf8Path(PathBuf),
    UnknownFormat(String),
    InvalidProgress,
    InvalidInput(String),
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
            StoreError::InvalidInput(message) => write!(f, "{message}"),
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
    /// False for a cloud-only row listed by sync; its file is fetched on demand.
    pub downloaded: bool,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    /// Globally unique UUID so bookmarks can sync between devices.
    pub id: String,
    pub hash: String,
    /// Format-specific locator JSON (same format as progress/annotations).
    pub locator: String,
    pub label: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionBook {
    pub collection_id: String,
    pub hash: String,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBookmarkRow {
    pub id: String,
    pub hash: String,
    pub locator: String,
    pub label: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCollectionRow {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCollectionBookRow {
    pub collection_id: String,
    pub hash: String,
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
                5 => tx.execute_batch(
                    "CREATE TABLE bookmarks (
                         id TEXT PRIMARY KEY NOT NULL,
                         hash TEXT NOT NULL,
                         locator TEXT NOT NULL,
                         label TEXT NOT NULL DEFAULT '',
                         created_at INTEGER NOT NULL,
                         updated_at INTEGER NOT NULL,
                         deleted_at INTEGER,
                         dirty INTEGER NOT NULL DEFAULT 1
                     );
                     CREATE INDEX bookmarks_by_book ON bookmarks (hash);
                     CREATE TABLE collections (
                         id TEXT PRIMARY KEY NOT NULL,
                         name TEXT NOT NULL,
                         parent_id TEXT,
                         created_at INTEGER NOT NULL,
                         updated_at INTEGER NOT NULL,
                         deleted_at INTEGER,
                         dirty INTEGER NOT NULL DEFAULT 1
                     );
                     CREATE INDEX collections_by_parent ON collections (parent_id);
                     CREATE TABLE collection_books (
                         collection_id TEXT NOT NULL,
                         hash TEXT NOT NULL,
                         created_at INTEGER NOT NULL,
                         updated_at INTEGER NOT NULL,
                         deleted_at INTEGER,
                         dirty INTEGER NOT NULL DEFAULT 1,
                         PRIMARY KEY (collection_id, hash)
                     );",
                )?,
                6 => tx.execute_batch(
                    "ALTER TABLE books ADD COLUMN downloaded INTEGER NOT NULL DEFAULT 1;",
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
            "SELECT hash, path, format, size, added_at, downloaded FROM books
             ORDER BY added_at DESC, hash ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)? != 0,
            ))
        })?;
        let mut books = Vec::new();
        for row in rows {
            let (hash, path, format, size, added_at, downloaded) = row?;
            books.push(book_from_row(
                hash, path, format, size, added_at, downloaded,
            )?);
        }
        Ok(books)
    }

    pub fn get_book(&self, hash: &str) -> Result<Option<StoredBook>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT hash, path, format, size, added_at, downloaded FROM books WHERE hash = ?1",
        )?;
        let mut rows = statement.query_map(params![hash], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)? != 0,
            ))
        })?;
        match rows.next() {
            Some(row) => {
                let (hash, path, format, size, added_at, downloaded) = row?;
                Ok(Some(book_from_row(
                    hash, path, format, size, added_at, downloaded,
                )?))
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
        self.insert_synced_book(hash, path, format, size, added_at, true)
    }

    /// Insert a cloud-only row listed by sync (no local file yet). Resets the sync
    /// cursor so progress/annotations for it are pulled too.
    pub fn add_cloud_book(
        &mut self,
        hash: &str,
        format: &str,
        size: u64,
        added_at: i64,
    ) -> Result<bool, StoreError> {
        self.insert_synced_book(hash, "", format, size, added_at, false)
    }

    fn insert_synced_book(
        &mut self,
        hash: &str,
        path: &str,
        format: &str,
        size: u64,
        added_at: i64,
        downloaded: bool,
    ) -> Result<bool, StoreError> {
        let parsed = BookFormat::parse(format)
            .ok_or_else(|| StoreError::UnknownFormat(format.to_string()))?;
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO books (hash, path, format, size, added_at, downloaded)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                hash,
                path,
                parsed.as_str(),
                size as i64,
                added_at,
                downloaded as i64
            ],
        )?;
        if inserted > 0 {
            self.conn
                .execute("DELETE FROM book_tombstones WHERE hash = ?1", params![hash])?;
            self.conn
                .execute("UPDATE sync_state SET cursor = 0 WHERE id = 1", [])?;
        }
        Ok(inserted > 0)
    }

    /// Point a book row at its freshly downloaded file, keeping `added_at`.
    pub fn mark_book_downloaded(
        &mut self,
        hash: &str,
        path: &str,
        size: u64,
    ) -> Result<Option<StoredBook>, StoreError> {
        self.conn.execute(
            "UPDATE books SET downloaded = 1, path = ?2, size = ?3 WHERE hash = ?1",
            params![hash, path, size as i64],
        )?;
        self.get_book(hash)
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

    /// Save a bookmark under a fresh UUID; returns the stored row.
    pub fn add_bookmark(
        &mut self,
        hash: &str,
        locator: &str,
        label: &str,
        now: i64,
    ) -> Result<Bookmark, StoreError> {
        if locator.trim().is_empty() || locator.len() > MAX_BOOKMARK_LOCATOR_BYTES {
            return Err(StoreError::InvalidInput(
                "invalid bookmark locator".to_string(),
            ));
        }
        if label.len() > MAX_BOOKMARK_LABEL_BYTES {
            return Err(StoreError::InvalidInput(
                "bookmark label is too long".to_string(),
            ));
        }
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO bookmarks (id, hash, locator, label, created_at, updated_at, dirty)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, 1)",
            params![id, hash, locator, label, now],
        )?;
        Ok(Bookmark {
            id,
            hash: hash.to_string(),
            locator: locator.to_string(),
            label: label.to_string(),
            created_at: now,
            updated_at: now,
        })
    }

    /// Live bookmarks for one book, newest first.
    pub fn list_bookmarks(&self, hash: &str) -> Result<Vec<Bookmark>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, hash, locator, label, created_at, updated_at
             FROM bookmarks WHERE hash = ?1 AND deleted_at IS NULL
             ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = statement.query_map(params![hash], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                hash: row.get(1)?,
                locator: row.get(2)?,
                label: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Tombstone a bookmark (it stays for sync); returns whether it was live.
    pub fn delete_bookmark(&mut self, id: &str, now: i64) -> Result<bool, StoreError> {
        let deleted = self.conn.execute(
            "UPDATE bookmarks SET deleted_at = ?2, updated_at = ?2, dirty = 1
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id, now],
        )?;
        Ok(deleted > 0)
    }

    pub fn dirty_bookmarks(&self) -> Result<Vec<SyncBookmarkRow>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, hash, locator, label, created_at, updated_at, deleted_at
             FROM bookmarks WHERE dirty = 1 ORDER BY updated_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SyncBookmarkRow {
                id: row.get(0)?,
                hash: row.get(1)?,
                locator: row.get(2)?,
                label: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
                deleted_at: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    fn validate_collection_name(name: &str) -> Result<String, StoreError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(StoreError::InvalidInput(
                "collection name must not be empty".to_string(),
            ));
        }
        if trimmed.chars().count() > MAX_COLLECTION_NAME_CHARS {
            return Err(StoreError::InvalidInput(
                "collection name is too long".to_string(),
            ));
        }
        Ok(trimmed.to_string())
    }

    /// Live collections, oldest first.
    pub fn list_collections(&self) -> Result<Vec<Collection>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, name, parent_id, created_at, updated_at
             FROM collections WHERE deleted_at IS NULL
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Collection {
                id: row.get(0)?,
                name: row.get(1)?,
                parent_id: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Live book-to-collection memberships.
    pub fn list_collection_books(&self) -> Result<Vec<CollectionBook>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT collection_id, hash, created_at, updated_at
             FROM collection_books WHERE deleted_at IS NULL
             ORDER BY collection_id ASC, created_at ASC, hash ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(CollectionBook {
                collection_id: row.get(0)?,
                hash: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn create_collection(
        &mut self,
        name: &str,
        parent_id: Option<String>,
        now: i64,
    ) -> Result<Collection, StoreError> {
        let name = Self::validate_collection_name(name)?;
        if let Some(parent_id) = &parent_id {
            let parent_live: Option<i64> = self
                .conn
                .query_row(
                    "SELECT 1 FROM collections WHERE id = ?1 AND deleted_at IS NULL",
                    params![parent_id],
                    |row| row.get(0),
                )
                .optional()?;
            if parent_live.is_none() {
                return Err(StoreError::InvalidInput(
                    "parent collection not found".to_string(),
                ));
            }
        }
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO collections (id, name, parent_id, created_at, updated_at, dirty)
             VALUES (?1, ?2, ?3, ?4, ?4, 1)",
            params![id, name, parent_id, now],
        )?;
        Ok(Collection {
            id,
            name,
            parent_id,
            created_at: now,
            updated_at: now,
        })
    }

    /// Rename a live collection; returns whether it existed and was live.
    pub fn rename_collection(
        &mut self,
        id: &str,
        name: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let name = Self::validate_collection_name(name)?;
        let changed = self.conn.execute(
            "UPDATE collections SET name = ?1, updated_at = ?2, dirty = 1
             WHERE id = ?3 AND deleted_at IS NULL",
            params![name, now, id],
        )?;
        Ok(changed > 0)
    }

    /// Soft-delete a collection, all live descendant collections and their live
    /// memberships (all dirty so the tombstones sync). Returns whether the target was live.
    pub fn delete_collection(&mut self, id: &str, now: i64) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let live: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM collections WHERE id = ?1 AND deleted_at IS NULL",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if live.is_none() {
            return Ok(false);
        }
        const DESCENDANTS: &str = "WITH RECURSIVE descendants(id) AS (
                 SELECT id FROM collections WHERE id = ?1 AND deleted_at IS NULL
                 UNION ALL
                 SELECT c.id FROM collections c
                 JOIN descendants d ON c.parent_id = d.id
                 WHERE c.deleted_at IS NULL
             )";
        tx.execute(
            &format!(
                "{DESCENDANTS}
                 UPDATE collection_books SET deleted_at = ?2, updated_at = ?2, dirty = 1
                 WHERE deleted_at IS NULL AND collection_id IN (SELECT id FROM descendants)"
            ),
            params![id, now],
        )?;
        tx.execute(
            &format!(
                "{DESCENDANTS}
                 UPDATE collections SET deleted_at = ?2, updated_at = ?2, dirty = 1
                 WHERE id IN (SELECT id FROM descendants)"
            ),
            params![id, now],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Add a book to a live collection. Resurrects a tombstoned membership keeping its
    /// original created_at; a live membership is left untouched.
    pub fn add_book_to_collection(
        &mut self,
        collection_id: &str,
        hash: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        let collection_live: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM collections WHERE id = ?1 AND deleted_at IS NULL",
                params![collection_id],
                |row| row.get(0),
            )
            .optional()?;
        if collection_live.is_none() {
            return Err(StoreError::InvalidInput("collection not found".to_string()));
        }
        let existing: Option<Option<i64>> = self
            .conn
            .query_row(
                "SELECT deleted_at FROM collection_books WHERE collection_id = ?1 AND hash = ?2",
                params![collection_id, hash],
                |row| row.get(0),
            )
            .optional()?;
        match existing {
            None => {
                self.conn.execute(
                    "INSERT INTO collection_books
                         (collection_id, hash, created_at, updated_at, dirty)
                     VALUES (?1, ?2, ?3, ?3, 1)",
                    params![collection_id, hash, now],
                )?;
            }
            Some(Some(_)) => {
                self.conn.execute(
                    "UPDATE collection_books SET deleted_at = NULL, updated_at = ?3, dirty = 1
                     WHERE collection_id = ?1 AND hash = ?2",
                    params![collection_id, hash, now],
                )?;
            }
            Some(None) => {}
        }
        Ok(())
    }

    /// Soft-delete a membership; returns whether it was live.
    pub fn remove_book_from_collection(
        &mut self,
        collection_id: &str,
        hash: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let deleted = self.conn.execute(
            "UPDATE collection_books SET deleted_at = ?3, updated_at = ?3, dirty = 1
             WHERE collection_id = ?1 AND hash = ?2 AND deleted_at IS NULL",
            params![collection_id, hash, now],
        )?;
        Ok(deleted > 0)
    }

    pub fn dirty_collections(&self) -> Result<Vec<SyncCollectionRow>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, name, parent_id, created_at, updated_at, deleted_at
             FROM collections WHERE dirty = 1 ORDER BY updated_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SyncCollectionRow {
                id: row.get(0)?,
                name: row.get(1)?,
                parent_id: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
                deleted_at: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn dirty_collection_books(&self) -> Result<Vec<SyncCollectionBookRow>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT collection_id, hash, created_at, updated_at, deleted_at
             FROM collection_books WHERE dirty = 1
             ORDER BY updated_at ASC, collection_id ASC, hash ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SyncCollectionBookRow {
                collection_id: row.get(0)?,
                hash: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
                deleted_at: row.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Move a book to a new content hash (after an in-place edit), keeping its progress,
    /// annotations, bookmarks and collection memberships, and tombstone the old hash so
    /// other devices drop it.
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
        // The move itself is a mutation: bump updated_at so strict last-write-wins
        // servers accept the rows under their new hash.
        tx.execute(
            "UPDATE progress SET hash = ?1, updated_at = ?3, dirty = 1 WHERE hash = ?2",
            params![new_hash, old_hash, deleted_at],
        )?;
        tx.execute(
            "UPDATE annotations SET hash = ?1, updated_at = ?3, dirty = 1 WHERE hash = ?2",
            params![new_hash, old_hash, deleted_at],
        )?;
        tx.execute(
            "UPDATE bookmarks SET hash = ?1, updated_at = ?3, dirty = 1 WHERE hash = ?2",
            params![new_hash, old_hash, deleted_at],
        )?;
        tx.execute(
            "UPDATE collection_books SET hash = ?1, updated_at = ?3, dirty = 1 WHERE hash = ?2",
            params![new_hash, old_hash, deleted_at],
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
        let bookmarks: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM bookmarks WHERE dirty = 1",
            [],
            |row| row.get(0),
        )?;
        let collections: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM collections WHERE dirty = 1",
            [],
            |row| row.get(0),
        )?;
        let collection_books: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM collection_books WHERE dirty = 1",
            [],
            |row| row.get(0),
        )?;
        Ok(
            (progress + annotations + tombstones + bookmarks + collections + collection_books)
                as usize,
        )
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
    #[allow(clippy::too_many_arguments)]
    pub fn apply_sync(
        &mut self,
        pushed_progress: &[SyncProgressRow],
        pushed_annotations: &[SyncAnnotationRow],
        pushed_bookmarks: &[SyncBookmarkRow],
        pushed_collections: &[SyncCollectionRow],
        pushed_collection_books: &[SyncCollectionBookRow],
        remote_progress: &[SyncProgressRow],
        remote_annotations: &[SyncAnnotationRow],
        remote_bookmarks: &[SyncBookmarkRow],
        remote_collections: &[SyncCollectionRow],
        remote_collection_books: &[SyncCollectionBookRow],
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
        for row in pushed_bookmarks {
            tx.execute(
                "UPDATE bookmarks SET dirty = 0
                 WHERE id = ?1 AND hash = ?2 AND locator = ?3 AND label = ?4
                   AND created_at = ?5 AND updated_at = ?6 AND deleted_at IS ?7",
                params![
                    row.id,
                    row.hash,
                    row.locator,
                    row.label,
                    row.created_at,
                    row.updated_at,
                    row.deleted_at
                ],
            )?;
        }
        for row in pushed_collections {
            tx.execute(
                "UPDATE collections SET dirty = 0
                 WHERE id = ?1 AND name = ?2 AND parent_id IS ?3
                   AND created_at = ?4 AND updated_at = ?5 AND deleted_at IS ?6",
                params![
                    row.id,
                    row.name,
                    row.parent_id,
                    row.created_at,
                    row.updated_at,
                    row.deleted_at
                ],
            )?;
        }
        for row in pushed_collection_books {
            tx.execute(
                "UPDATE collection_books SET dirty = 0
                 WHERE collection_id = ?1 AND hash = ?2 AND created_at = ?3
                   AND updated_at = ?4 AND deleted_at IS ?5",
                params![
                    row.collection_id,
                    row.hash,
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
        for row in remote_bookmarks {
            let local: Option<(SyncBookmarkRow, bool)> = tx
                .query_row(
                    "SELECT id, hash, locator, label, created_at, updated_at, deleted_at, dirty
                     FROM bookmarks WHERE id = ?1",
                    params![row.id],
                    |r| {
                        Ok((
                            SyncBookmarkRow {
                                id: r.get(0)?,
                                hash: r.get(1)?,
                                locator: r.get(2)?,
                                label: r.get(3)?,
                                created_at: r.get(4)?,
                                updated_at: r.get(5)?,
                                deleted_at: r.get(6)?,
                            },
                            r.get::<_, i64>(7)? != 0,
                        ))
                    },
                )
                .optional()?;
            let apply = match local {
                None => true,
                Some((local, dirty)) => {
                    let same_payload = local.hash == row.hash
                        && local.locator == row.locator
                        && local.label == row.label
                        && local.created_at == row.created_at
                        && local.deleted_at == row.deleted_at;
                    row.updated_at > local.updated_at
                        || (row.updated_at == local.updated_at && (!dirty || same_payload))
                }
            };
            if apply {
                tx.execute(
                    "INSERT INTO bookmarks
                         (id, hash, locator, label, created_at, updated_at, deleted_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
                     ON CONFLICT(id) DO UPDATE SET
                         hash = excluded.hash,
                         locator = excluded.locator,
                         label = excluded.label,
                         created_at = excluded.created_at,
                         updated_at = excluded.updated_at,
                         deleted_at = excluded.deleted_at,
                         dirty = 0",
                    params![
                        row.id,
                        row.hash,
                        row.locator,
                        row.label,
                        row.created_at,
                        row.updated_at,
                        row.deleted_at
                    ],
                )?;
            }
        }
        for row in remote_collections {
            let local: Option<(SyncCollectionRow, bool)> = tx
                .query_row(
                    "SELECT id, name, parent_id, created_at, updated_at, deleted_at, dirty
                     FROM collections WHERE id = ?1",
                    params![row.id],
                    |r| {
                        Ok((
                            SyncCollectionRow {
                                id: r.get(0)?,
                                name: r.get(1)?,
                                parent_id: r.get(2)?,
                                created_at: r.get(3)?,
                                updated_at: r.get(4)?,
                                deleted_at: r.get(5)?,
                            },
                            r.get::<_, i64>(6)? != 0,
                        ))
                    },
                )
                .optional()?;
            let apply = match local {
                None => true,
                Some((local, dirty)) => {
                    let same_payload = local.name == row.name
                        && local.parent_id == row.parent_id
                        && local.created_at == row.created_at
                        && local.deleted_at == row.deleted_at;
                    row.updated_at > local.updated_at
                        || (row.updated_at == local.updated_at && (!dirty || same_payload))
                }
            };
            if apply {
                tx.execute(
                    "INSERT INTO collections
                         (id, name, parent_id, created_at, updated_at, deleted_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
                     ON CONFLICT(id) DO UPDATE SET
                         name = excluded.name,
                         parent_id = excluded.parent_id,
                         created_at = excluded.created_at,
                         updated_at = excluded.updated_at,
                         deleted_at = excluded.deleted_at,
                         dirty = 0",
                    params![
                        row.id,
                        row.name,
                        row.parent_id,
                        row.created_at,
                        row.updated_at,
                        row.deleted_at
                    ],
                )?;
            }
        }
        for row in remote_collection_books {
            let local: Option<(SyncCollectionBookRow, bool)> = tx
                .query_row(
                    "SELECT collection_id, hash, created_at, updated_at, deleted_at, dirty
                     FROM collection_books WHERE collection_id = ?1 AND hash = ?2",
                    params![row.collection_id, row.hash],
                    |r| {
                        Ok((
                            SyncCollectionBookRow {
                                collection_id: r.get(0)?,
                                hash: r.get(1)?,
                                created_at: r.get(2)?,
                                updated_at: r.get(3)?,
                                deleted_at: r.get(4)?,
                            },
                            r.get::<_, i64>(5)? != 0,
                        ))
                    },
                )
                .optional()?;
            let apply = match local {
                None => true,
                Some((local, dirty)) => {
                    let same_payload =
                        local.created_at == row.created_at && local.deleted_at == row.deleted_at;
                    row.updated_at > local.updated_at
                        || (row.updated_at == local.updated_at && (!dirty || same_payload))
                }
            };
            if apply {
                tx.execute(
                    "INSERT INTO collection_books
                         (collection_id, hash, created_at, updated_at, deleted_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, ?5, 0)
                     ON CONFLICT(collection_id, hash) DO UPDATE SET
                         created_at = excluded.created_at,
                         updated_at = excluded.updated_at,
                         deleted_at = excluded.deleted_at,
                         dirty = 0",
                    params![
                        row.collection_id,
                        row.hash,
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
    downloaded: bool,
) -> Result<StoredBook, StoreError> {
    let parsed = BookFormat::parse(&format).ok_or(StoreError::UnknownFormat(format))?;
    Ok(StoredBook {
        hash,
        path,
        format: parsed,
        size: size as u64,
        added_at,
        downloaded,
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
        store
            .apply_sync(&pushed, &[], &[], &[], &[], &[], &[], &[], &[], &[], 5, 100)
            .unwrap();
        let state = store.sync_state().unwrap().unwrap();
        assert_eq!(state.cursor, 5);
        assert_eq!(state.last_sync_at, Some(100));
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        // Remote row newer than local wins and is stored clean.
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[SyncProgressRow {
                    hash: "a".into(),
                    locator: "remote".into(),
                    percent: 0.6,
                    updated_at: 15,
                }],
                &[],
                &[],
                &[],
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
                &[],
                &[],
                &[],
                &[SyncProgressRow {
                    hash: "a".into(),
                    locator: "stale".into(),
                    percent: 0.1,
                    updated_at: 12,
                }],
                &[],
                &[],
                &[],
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
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[remote],
                &[],
                &[],
                &[],
                8,
                103,
            )
            .unwrap();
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
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[tombstone],
                &[],
                &[],
                &[],
                9,
                104,
            )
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
        store
            .apply_sync(
                &pushed,
                &[],
                &[],
                &[],
                &[],
                &echo,
                &[],
                &[],
                &[],
                &[],
                5,
                100,
            )
            .unwrap();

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
        store
            .apply_sync(
                &[],
                &pushed,
                &[],
                &[],
                &[],
                &[],
                &echo,
                &[],
                &[],
                &[],
                5,
                100,
            )
            .unwrap();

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
                &[],
                &[],
                &[],
                std::slice::from_ref(&remote_progress),
                std::slice::from_ref(&remote_annotation),
                &[],
                &[],
                &[],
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
            .apply_sync(
                &pushed_progress,
                &pushed_annotations,
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                6,
                101,
            )
            .unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 0);
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[remote_progress],
                &[remote_annotation],
                &[],
                &[],
                &[],
                7,
                102,
            )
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
            .apply_sync(
                &pushed_progress,
                &pushed_annotations,
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                1,
                100,
            )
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
            .apply_sync(
                &pushed_progress,
                &pushed_annotations,
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                1,
                30,
            )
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
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[remote_progress],
                &[remote_annotation],
                &[],
                &[],
                &[],
                3,
                100,
            )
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
                &[],
                &[],
                &[],
                &[SyncProgressRow {
                    hash: "not-here".into(),
                    locator: "remote".into(),
                    percent: 0.5,
                    updated_at: 10,
                }],
                &[],
                &[],
                &[],
                &[],
                4,
                101,
            )
            .unwrap();
        let progress = store.get_progress("not-here").unwrap().unwrap();
        assert_eq!(progress.locator, "remote");
        assert_eq!(progress.percent, 0.5);
    }

    #[test]
    fn fresh_database_is_schema_version_7() {
        let store = LibraryStore::open_in_memory().unwrap();
        let version: i64 = store
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 7);
        assert!(store.list_bookmarks("missing").unwrap().is_empty());
        assert!(store.list_collections().unwrap().is_empty());
        assert!(store.list_collection_books().unwrap().is_empty());
    }

    #[test]
    fn migrates_v5_database_to_the_latest_schema_keeping_existing_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v5.db");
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
                 CREATE TABLE progress (
                     hash TEXT PRIMARY KEY NOT NULL REFERENCES books(hash) ON DELETE CASCADE,
                     locator TEXT NOT NULL,
                     percent REAL NOT NULL,
                     updated_at INTEGER NOT NULL,
                     dirty INTEGER NOT NULL DEFAULT 1
                 );
                 CREATE TABLE annotations (
                     id TEXT PRIMARY KEY NOT NULL,
                     hash TEXT NOT NULL,
                     locator TEXT NOT NULL,
                     quote TEXT NOT NULL,
                     note TEXT NOT NULL DEFAULT '',
                     created_at INTEGER NOT NULL,
                     updated_at INTEGER NOT NULL,
                     deleted_at INTEGER,
                     dirty INTEGER NOT NULL DEFAULT 1
                 );
                 CREATE INDEX annotations_by_book ON annotations (hash, created_at ASC, id ASC);
                 CREATE TABLE sync_state (
                     id INTEGER PRIMARY KEY CHECK (id = 1),
                     server_url TEXT NOT NULL DEFAULT '',
                     username TEXT NOT NULL DEFAULT '',
                     token TEXT NOT NULL DEFAULT '',
                     cursor INTEGER NOT NULL DEFAULT 0,
                     last_sync_at INTEGER
                 );
                 INSERT INTO sync_state (id) VALUES (1);
                 CREATE TABLE book_tombstones (
                     hash TEXT PRIMARY KEY NOT NULL,
                     deleted_at INTEGER NOT NULL
                 );
                 INSERT INTO books (hash, path, format, size, added_at)
                     VALUES ('book-a', '/book-a.epub', 'epub', 10, 1);
                 INSERT INTO progress (hash, locator, percent, updated_at)
                     VALUES ('book-a', '{}', 0.25, 5);
                 INSERT INTO annotations
                     (id, hash, locator, quote, note, created_at, updated_at, deleted_at, dirty)
                     VALUES ('ann-1', 'book-a', '{}', 'legacy quote', 'legacy note', 6, 7, NULL, 1);
                 PRAGMA user_version = 5;",
            )
            .unwrap();
        }

        let mut store = LibraryStore::open(&path).unwrap();

        let version: i64 = store
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 7);
        assert_eq!(store.list_books().unwrap()[0].hash, "book-a");
        assert!(store.list_books().unwrap()[0].downloaded);
        assert_eq!(store.get_progress("book-a").unwrap().unwrap().percent, 0.25);
        assert_eq!(
            store.list_annotations("book-a").unwrap()[0].quote,
            "legacy quote"
        );
        assert_eq!(store.pending_sync_count().unwrap(), 2);

        let bookmark = store
            .add_bookmark("book-a", r#"{"kind":"text","offset":3}"#, "Saved", 10)
            .unwrap();
        assert_eq!(store.list_bookmarks("book-a").unwrap(), [bookmark]);
        let collection = store.create_collection("Fiction", None, 11).unwrap();
        assert_eq!(store.list_collections().unwrap(), [collection]);
        assert_eq!(store.pending_sync_count().unwrap(), 4);
    }

    #[test]
    fn migrates_v6_database_to_v7_defaulting_existing_books_to_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v6.db");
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
                 INSERT INTO books (hash, path, format, size, added_at)
                     VALUES ('book-a', '/book-a.epub', 'epub', 10, 1);
                 PRAGMA user_version = 6;",
            )
            .unwrap();
        }

        let store = LibraryStore::open(&path).unwrap();
        let version: i64 = store
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 7);
        let book = store.get_book("book-a").unwrap().unwrap();
        assert_eq!(book.path, "/book-a.epub");
        assert!(book.downloaded);
    }

    #[test]
    fn cloud_book_rows_are_listed_without_files_and_marked_downloaded_later() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store
            .import_books(&[scanned("local", "/a.epub")], 1)
            .unwrap();
        store
            .save_sync_account("http://server", "alice", "token", 7, None)
            .unwrap();

        assert!(store.add_cloud_book("cloud", "epub", 99, 10).unwrap());
        let cloud = store.get_book("cloud").unwrap().unwrap();
        assert!(!cloud.downloaded);
        assert_eq!(cloud.path, "");
        assert_eq!(cloud.size, 99);
        assert_eq!(cloud.added_at, 10);
        assert_eq!(
            store.sync_state().unwrap().unwrap().cursor,
            0,
            "listing a cloud row resets the cursor so its data is pulled"
        );
        assert!(
            !store.add_cloud_book("cloud", "epub", 99, 11).unwrap(),
            "existing rows are left untouched"
        );
        assert!(store.get_book("local").unwrap().unwrap().downloaded);

        let marked = store
            .mark_book_downloaded("cloud", "/books/u/b.epub", 99)
            .unwrap()
            .unwrap();
        assert!(marked.downloaded);
        assert_eq!(marked.path, "/books/u/b.epub");
        assert_eq!(marked.added_at, 10, "added_at is kept when downloading");
        assert!(
            store
                .mark_book_downloaded("missing", "/x", 1)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn apply_sync_equal_timestamp_pushed_echo_settles_on_server_row() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();
        store.save_progress("a", "local", 0.4, 10).unwrap();
        let annotation = store
            .add_annotation("a", "{}", "quote", "local note", 10)
            .unwrap();
        let pushed_progress = store.dirty_progress().unwrap();
        let pushed_annotations = store.dirty_annotations().unwrap();
        let server_progress = SyncProgressRow {
            hash: "a".into(),
            locator: "server".into(),
            percent: 0.6,
            updated_at: 10,
        };
        let server_annotation = SyncAnnotationRow {
            id: annotation.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            quote: "quote".into(),
            note: "server note".into(),
            created_at: 10,
            updated_at: 10,
            deleted_at: None,
        };

        store
            .apply_sync(
                &pushed_progress,
                &pushed_annotations,
                &[],
                &[],
                &[],
                std::slice::from_ref(&server_progress),
                std::slice::from_ref(&server_annotation),
                &[],
                &[],
                &[],
                5,
                100,
            )
            .unwrap();

        let progress = store.get_progress("a").unwrap().unwrap();
        assert_eq!(progress.locator, "server");
        assert!((progress.percent - 0.6).abs() < 1e-9);
        assert_eq!(store.list_annotations("a").unwrap()[0].note, "server note");
        assert_eq!(store.pending_sync_count().unwrap(), 0);
    }

    #[test]
    fn bookmarks_are_added_listed_deleted_and_validated() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("a", "/a.epub")], 1).unwrap();

        let first = store
            .add_bookmark("a", r#"{"kind":"text","offset":10}"#, "Chapter 1", 10)
            .unwrap();
        let second = store.add_bookmark("a", "{}", "", 11).unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(first.id.len(), 36);
        assert_eq!(first.label, "Chapter 1");
        assert_eq!(first.created_at, 10);
        assert_eq!(first.updated_at, 10);

        let listed = store.list_bookmarks("a").unwrap();
        assert_eq!(listed, vec![second.clone(), first.clone()]);
        assert!(store.list_bookmarks("missing").unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 2);
        // Bookmarks are independent of the books table (sync pull for unknown books).
        assert!(store.add_bookmark("missing", "{}", "", 12).is_ok());

        assert!(store.delete_bookmark(&first.id, 20).unwrap());
        assert!(!store.delete_bookmark(&first.id, 21).unwrap());
        assert_eq!(store.list_bookmarks("a").unwrap(), vec![second.clone()]);
        assert_eq!(store.pending_sync_count().unwrap(), 3);

        let dirty = store.dirty_bookmarks().unwrap();
        assert_eq!(dirty.len(), 3);
        let tombstone = dirty.iter().find(|row| row.id == first.id).unwrap();
        assert_eq!(tombstone.deleted_at, Some(20));
        assert_eq!(tombstone.updated_at, 20);
        assert_eq!(tombstone.locator, r#"{"kind":"text","offset":10}"#);
        assert_eq!(tombstone.label, "Chapter 1");

        assert!(matches!(
            store.add_bookmark("a", "   ", "x", 30),
            Err(StoreError::InvalidInput(message)) if message.contains("locator")
        ));
        assert!(matches!(
            store.add_bookmark("a", "{}", &"x".repeat(501), 30),
            Err(StoreError::InvalidInput(message)) if message.contains("label is too long")
        ));
    }

    #[test]
    fn collections_nest_rename_and_delete_recursively() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        let root = store.create_collection("  Fiction  ", None, 10).unwrap();
        assert_eq!(root.name, "Fiction");
        assert_eq!(root.parent_id, None);
        assert_eq!(root.id.len(), 36);
        let child = store
            .create_collection("Space", Some(root.id.clone()), 11)
            .unwrap();
        let grandchild = store
            .create_collection("Hard Sci-Fi", Some(child.id.clone()), 12)
            .unwrap();
        let other = store.create_collection("Reference", None, 13).unwrap();

        assert!(matches!(
            store.create_collection("   ", None, 14),
            Err(StoreError::InvalidInput(message)) if message.contains("must not be empty")
        ));
        assert!(matches!(
            store.create_collection(&"x".repeat(201), None, 14),
            Err(StoreError::InvalidInput(message)) if message.contains("too long")
        ));
        assert!(matches!(
            store.create_collection("Orphan", Some("missing".to_string()), 14),
            Err(StoreError::InvalidInput(message)) if message.contains("parent collection")
        ));

        assert!(
            store
                .rename_collection(&child.id, "  Sci-Fi  ", 20)
                .unwrap()
        );
        assert!(!store.rename_collection("missing", "Nope", 21).unwrap());
        assert!(matches!(
            store.rename_collection(&child.id, "  ", 22),
            Err(StoreError::InvalidInput(message)) if message.contains("must not be empty")
        ));
        assert!(matches!(
            store.rename_collection(&child.id, &"x".repeat(201), 22),
            Err(StoreError::InvalidInput(message)) if message.contains("too long")
        ));
        let renamed = store
            .list_collections()
            .unwrap()
            .into_iter()
            .find(|collection| collection.id == child.id)
            .unwrap();
        assert_eq!(renamed.name, "Sci-Fi");
        assert_eq!(renamed.updated_at, 20);

        store
            .add_book_to_collection(&root.id, "book-a", 30)
            .unwrap();
        store
            .add_book_to_collection(&child.id, "book-b", 31)
            .unwrap();
        store
            .add_book_to_collection(&grandchild.id, "book-c", 32)
            .unwrap();
        store
            .add_book_to_collection(&other.id, "book-d", 33)
            .unwrap();

        assert!(store.delete_collection(&root.id, 40).unwrap());
        assert!(!store.delete_collection(&root.id, 41).unwrap());

        let live: Vec<_> = store.list_collections().unwrap();
        assert_eq!(live, vec![other.clone()]);
        let live_books = store.list_collection_books().unwrap();
        assert_eq!(live_books.len(), 1);
        assert_eq!(live_books[0].collection_id, other.id);
        assert_eq!(live_books[0].hash, "book-d");

        let dirty_collections = store.dirty_collections().unwrap();
        for id in [&root.id, &child.id, &grandchild.id] {
            let row = dirty_collections.iter().find(|row| &row.id == id).unwrap();
            assert_eq!(row.deleted_at, Some(40), "descendant tombstoned");
            assert_eq!(row.updated_at, 40);
        }
        let dirty_books = store.dirty_collection_books().unwrap();
        let mut tombstoned: Vec<_> = dirty_books
            .iter()
            .filter(|row| row.deleted_at == Some(40))
            .map(|row| (row.collection_id.as_str(), row.hash.as_str()))
            .collect();
        tombstoned.sort();
        let mut expected = vec![
            (&root.id[..], "book-a"),
            (&child.id[..], "book-b"),
            (&grandchild.id[..], "book-c"),
        ];
        expected.sort();
        assert_eq!(tombstoned, expected);
        // Deleted collections are not valid parents or membership targets.
        assert!(matches!(
            store.create_collection("Nested", Some(root.id.clone()), 50),
            Err(StoreError::InvalidInput(message)) if message.contains("parent collection")
        ));
        assert!(matches!(
            store.add_book_to_collection(&child.id, "book-z", 50),
            Err(StoreError::InvalidInput(message)) if message.contains("collection not found")
        ));
    }

    #[test]
    fn collection_memberships_add_remove_resurrect_and_are_idempotent() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        let collection = store.create_collection("Fiction", None, 10).unwrap();

        store
            .add_book_to_collection(&collection.id, "book-a", 11)
            .unwrap();
        let pushed_collections = store.dirty_collections().unwrap();
        let pushed_books = store.dirty_collection_books().unwrap();
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &pushed_collections,
                &pushed_books,
                &[],
                &[],
                &[],
                &[],
                &[],
                1,
                100,
            )
            .unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        // Adding a live membership again is a no-op and does not mark it dirty.
        store
            .add_book_to_collection(&collection.id, "book-a", 12)
            .unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 0);
        let listed = store.list_collection_books().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].created_at, 11);
        assert_eq!(listed[0].updated_at, 11);

        assert!(
            store
                .remove_book_from_collection(&collection.id, "book-a", 20)
                .unwrap()
        );
        assert!(
            !store
                .remove_book_from_collection(&collection.id, "book-a", 21)
                .unwrap()
        );
        assert!(store.list_collection_books().unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 1);
        let dirty = store.dirty_collection_books().unwrap();
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].deleted_at, Some(20));
        assert_eq!(dirty[0].created_at, 11);

        // Resurrecting keeps the original created_at and clears the tombstone.
        store
            .add_book_to_collection(&collection.id, "book-a", 30)
            .unwrap();
        let listed = store.list_collection_books().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].created_at, 11);
        assert_eq!(listed[0].updated_at, 30);
        let dirty = store.dirty_collection_books().unwrap();
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].deleted_at, None);
        assert_eq!(dirty[0].updated_at, 30);

        assert!(matches!(
            store.add_book_to_collection("missing", "book-a", 40),
            Err(StoreError::InvalidInput(message)) if message.contains("collection not found")
        ));
    }

    #[test]
    fn rekey_moves_bookmarks_and_collection_memberships() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("old", "/a.md")], 10).unwrap();
        store.add_bookmark("old", "{}", "Keep", 11).unwrap();
        let collection = store.create_collection("Fiction", None, 12).unwrap();
        store
            .add_book_to_collection(&collection.id, "old", 13)
            .unwrap();

        store.rekey_book("old", "new", 42, 20).unwrap();

        assert!(store.list_bookmarks("old").unwrap().is_empty());
        let bookmarks = store.list_bookmarks("new").unwrap();
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].label, "Keep");
        let memberships = store.list_collection_books().unwrap();
        assert_eq!(memberships.len(), 1);
        assert_eq!(memberships[0].hash, "new");
        assert_eq!(store.dirty_bookmarks().unwrap()[0].hash, "new");
        assert_eq!(store.dirty_collection_books().unwrap()[0].hash, "new");
    }

    #[test]
    fn apply_sync_merges_bookmarks_collections_and_memberships() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        let bookmark = store.add_bookmark("a", "{}", "label", 10).unwrap();
        let root = store.create_collection("Fiction", None, 10).unwrap();
        let sub = store
            .create_collection("Sub", Some(root.id.clone()), 11)
            .unwrap();
        store.add_book_to_collection(&sub.id, "a", 12).unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 4);
        let pushed_bookmarks = store.dirty_bookmarks().unwrap();
        let pushed_collections = store.dirty_collections().unwrap();
        let pushed_books = store.dirty_collection_books().unwrap();

        // Echo of our own push clears the dirty flags.
        store
            .apply_sync(
                &[],
                &[],
                &pushed_bookmarks,
                &pushed_collections,
                &pushed_books,
                &[],
                &[],
                &pushed_bookmarks,
                &pushed_collections,
                &pushed_books,
                4,
                100,
            )
            .unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 0);
        assert!(store.dirty_bookmarks().unwrap().is_empty());
        assert!(store.dirty_collections().unwrap().is_empty());
        assert!(store.dirty_collection_books().unwrap().is_empty());

        // Newer remote writes win and are stored clean.
        let remote_bookmark = SyncBookmarkRow {
            id: bookmark.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            label: "remote label".into(),
            created_at: 10,
            updated_at: 20,
            deleted_at: None,
        };
        let remote_root = SyncCollectionRow {
            id: root.id.clone(),
            name: "Remote Fiction".into(),
            parent_id: None,
            created_at: 10,
            updated_at: 20,
            deleted_at: None,
        };
        let remote_membership = SyncCollectionBookRow {
            collection_id: sub.id.clone(),
            hash: "a".into(),
            created_at: 12,
            updated_at: 25,
            deleted_at: Some(25),
        };
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[remote_bookmark],
                &[remote_root],
                &[remote_membership],
                5,
                101,
            )
            .unwrap();
        assert_eq!(store.list_bookmarks("a").unwrap()[0].label, "remote label");
        assert_eq!(
            store
                .list_collections()
                .unwrap()
                .into_iter()
                .find(|collection| collection.id == root.id)
                .unwrap()
                .name,
            "Remote Fiction"
        );
        assert!(store.list_collection_books().unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        // Older remote rows are ignored.
        let stale = SyncBookmarkRow {
            id: bookmark.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            label: "stale".into(),
            created_at: 10,
            updated_at: 15,
            deleted_at: None,
        };
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[stale],
                &[],
                &[],
                6,
                102,
            )
            .unwrap();
        assert_eq!(store.list_bookmarks("a").unwrap()[0].label, "remote label");

        // Remote tombstones apply as soft deletes; memberships upsert on the primary key.
        let tombstone = SyncBookmarkRow {
            id: bookmark.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            label: "remote label".into(),
            created_at: 10,
            updated_at: 30,
            deleted_at: Some(30),
        };
        let resurrected = SyncCollectionBookRow {
            collection_id: sub.id.clone(),
            hash: "a".into(),
            created_at: 12,
            updated_at: 31,
            deleted_at: None,
        };
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[tombstone],
                &[],
                &[resurrected],
                7,
                103,
            )
            .unwrap();
        assert!(store.list_bookmarks("a").unwrap().is_empty());
        assert_eq!(store.list_collection_books().unwrap().len(), 1);
        assert_eq!(store.pending_sync_count().unwrap(), 0);

        // Remote rows for unknown entities still insert clean (content-addressed).
        let unknown_collection = SyncCollectionRow {
            id: "coll-remote".into(),
            name: "From laptop".into(),
            parent_id: Some("coll-unknown-parent".into()),
            created_at: 40,
            updated_at: 40,
            deleted_at: None,
        };
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[unknown_collection],
                &[],
                8,
                104,
            )
            .unwrap();
        assert_eq!(store.list_collections().unwrap().len(), 3);
        assert_eq!(store.pending_sync_count().unwrap(), 0);
    }

    #[test]
    fn apply_sync_keeps_same_second_edits_to_new_tables_dirty() {
        let mut store = LibraryStore::open_in_memory().unwrap();

        // Bookmark: created and deleted in the same second while sync is in flight.
        let bookmark = store.add_bookmark("a", "{}", "old", 10).unwrap();
        let pushed_bookmarks = store.dirty_bookmarks().unwrap();
        assert!(store.delete_bookmark(&bookmark.id, 10).unwrap());
        store
            .apply_sync(
                &[],
                &[],
                &pushed_bookmarks,
                &[],
                &[],
                &[],
                &[],
                &pushed_bookmarks,
                &[],
                &[],
                1,
                100,
            )
            .unwrap();
        assert!(store.list_bookmarks("a").unwrap().is_empty());
        let dirty = store.dirty_bookmarks().unwrap();
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].deleted_at, Some(10));
        assert_eq!(store.pending_sync_count().unwrap(), 1);

        // Collection: created then renamed in the same second.
        let collection = store.create_collection("old", None, 20).unwrap();
        let pushed_collections = store.dirty_collections().unwrap();
        assert!(store.rename_collection(&collection.id, "new", 20).unwrap());
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &pushed_collections,
                &[],
                &[],
                &[],
                &[],
                &pushed_collections,
                &[],
                2,
                101,
            )
            .unwrap();
        let collections = store.list_collections().unwrap();
        assert_eq!(collections.len(), 1);
        assert_eq!(collections[0].name, "new");
        assert_eq!(store.dirty_collections().unwrap()[0].name, "new");

        // Membership: added then removed in the same second.
        store
            .add_book_to_collection(&collection.id, "a", 30)
            .unwrap();
        let pushed_books = store.dirty_collection_books().unwrap();
        assert!(
            store
                .remove_book_from_collection(&collection.id, "a", 30)
                .unwrap()
        );
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &pushed_books,
                &[],
                &[],
                &[],
                &[],
                &pushed_books,
                3,
                102,
            )
            .unwrap();
        assert!(store.list_collection_books().unwrap().is_empty());
        let dirty = store.dirty_collection_books().unwrap();
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].deleted_at, Some(30));
        assert_eq!(store.pending_sync_count().unwrap(), 3);
    }

    #[test]
    fn apply_sync_equal_timestamp_keeps_dirty_local_but_updates_clean_local() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        let bookmark = store.add_bookmark("a", "{}", "local label", 10).unwrap();
        let collection = store.create_collection("local name", None, 10).unwrap();
        store
            .add_book_to_collection(&collection.id, "a", 10)
            .unwrap();

        let remote_bookmark = SyncBookmarkRow {
            id: bookmark.id.clone(),
            hash: "a".into(),
            locator: "{}".into(),
            label: "remote label".into(),
            created_at: 10,
            updated_at: 10,
            deleted_at: None,
        };
        let remote_collection = SyncCollectionRow {
            id: collection.id.clone(),
            name: "remote name".into(),
            parent_id: None,
            created_at: 10,
            updated_at: 10,
            deleted_at: None,
        };
        let remote_membership = SyncCollectionBookRow {
            collection_id: collection.id.clone(),
            hash: "a".into(),
            created_at: 10,
            updated_at: 10,
            deleted_at: Some(10),
        };
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                std::slice::from_ref(&remote_bookmark),
                std::slice::from_ref(&remote_collection),
                std::slice::from_ref(&remote_membership),
                1,
                100,
            )
            .unwrap();
        assert_eq!(store.list_bookmarks("a").unwrap()[0].label, "local label");
        assert_eq!(store.list_collections().unwrap()[0].name, "local name");
        assert_eq!(store.list_collection_books().unwrap().len(), 1);
        assert_eq!(store.pending_sync_count().unwrap(), 3);

        // Once pushed clean, an equal-timestamp differing remote payload wins.
        let pushed_bookmarks = store.dirty_bookmarks().unwrap();
        let pushed_collections = store.dirty_collections().unwrap();
        let pushed_books = store.dirty_collection_books().unwrap();
        store
            .apply_sync(
                &[],
                &[],
                &pushed_bookmarks,
                &pushed_collections,
                &pushed_books,
                &[],
                &[],
                &[],
                &[],
                &[],
                2,
                101,
            )
            .unwrap();
        assert_eq!(store.pending_sync_count().unwrap(), 0);
        store
            .apply_sync(
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[],
                &[remote_bookmark],
                &[remote_collection],
                &[remote_membership],
                3,
                102,
            )
            .unwrap();
        assert_eq!(store.list_bookmarks("a").unwrap()[0].label, "remote label");
        assert_eq!(store.list_collections().unwrap()[0].name, "remote name");
        assert!(store.list_collection_books().unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 0);
    }
}
