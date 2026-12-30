use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::library::{BookFormat, ScannedBook};

const SCHEMA_VERSION: i64 = 3;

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
    pub id: i64,
    pub hash: String,
    /// Format-specific anchor JSON (text offsets, PDF page/rects, EPUB CFI).
    pub locator: String,
    pub quote: String,
    pub note: String,
    pub created_at: i64,
    pub updated_at: i64,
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
            "INSERT INTO progress (hash, locator, percent, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(hash) DO UPDATE SET
                 locator = excluded.locator,
                 percent = excluded.percent,
                 updated_at = excluded.updated_at",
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

    /// Remove a book row; its progress and annotations cascade. Returns whether the book existed.
    pub fn remove_book(&mut self, hash: &str) -> Result<bool, StoreError> {
        let removed = self
            .conn
            .execute("DELETE FROM books WHERE hash = ?1", params![hash])?;
        Ok(removed > 0)
    }

    /// Save a highlight; returns the stored row with its assigned id.
    pub fn add_annotation(
        &mut self,
        hash: &str,
        locator: &str,
        quote: &str,
        note: &str,
        now: i64,
    ) -> Result<Annotation, StoreError> {
        self.conn.execute(
            "INSERT INTO annotations (hash, locator, quote, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![hash, locator, quote, note, now],
        )?;
        let id = self.conn.last_insert_rowid();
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

    /// Annotations for one book, oldest first.
    pub fn list_annotations(&self, hash: &str) -> Result<Vec<Annotation>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, hash, locator, quote, note, created_at, updated_at
             FROM annotations WHERE hash = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map(params![hash], annotation_from_row)?;
        let mut annotations = Vec::new();
        for row in rows {
            annotations.push(row?);
        }
        Ok(annotations)
    }

    /// Replace an annotation's note; returns the updated row, or `None` if the id is unknown.
    pub fn update_annotation(
        &mut self,
        id: i64,
        note: &str,
        now: i64,
    ) -> Result<Option<Annotation>, StoreError> {
        let changed = self.conn.execute(
            "UPDATE annotations SET note = ?1, updated_at = ?2 WHERE id = ?3",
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

    /// Delete an annotation; returns whether it existed.
    pub fn delete_annotation(&mut self, id: i64) -> Result<bool, StoreError> {
        let deleted = self
            .conn
            .execute("DELETE FROM annotations WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    /// Move a book to a new content hash (after an in-place edit), keeping its progress.
    pub fn rekey_book(
        &mut self,
        old_hash: &str,
        new_hash: &str,
        size: u64,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let (path, format, added_at): (String, String, i64) = tx.query_row(
            "SELECT path, format, added_at FROM books WHERE hash = ?1",
            params![old_hash],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        tx.execute(
            "INSERT INTO books (hash, path, format, size, added_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_hash, path, format, size as i64, added_at],
        )?;
        tx.execute(
            "UPDATE progress SET hash = ?1 WHERE hash = ?2",
            params![new_hash, old_hash],
        )?;
        tx.execute(
            "UPDATE annotations SET hash = ?1 WHERE hash = ?2",
            params![new_hash, old_hash],
        )?;
        tx.execute("DELETE FROM books WHERE hash = ?1", params![old_hash])?;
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
    }

    #[test]
    fn rekeys_a_book_and_keeps_progress() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store.import_books(&[scanned("old", "/a.md")], 10).unwrap();
        store.save_progress("old", "{}", 0.5, 20).unwrap();
        store
            .add_annotation("old", "{}", "moved quote", "note", 21)
            .unwrap();

        store.rekey_book("old", "new", 99).unwrap();

        assert!(store.get_book("old").unwrap().is_none());
        let book = store.get_book("new").unwrap().expect("rekeyed book");
        assert_eq!(book.path, "/a.md");
        assert_eq!(book.size, 99);
        assert!(store.get_progress("old").unwrap().is_none());
        assert_eq!(store.get_progress("new").unwrap().unwrap().percent, 0.5);
        assert!(store.list_annotations("old").unwrap().is_empty());
        let moved = store.list_annotations("new").unwrap();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].quote, "moved quote");
        assert_eq!(moved[0].hash, "new");
        assert!(store.rekey_book("missing", "x", 1).is_err());
    }

    #[test]
    fn removes_a_book_and_its_progress() {
        let mut store = LibraryStore::open_in_memory().unwrap();
        store
            .import_books(&[scanned("a", "/a.epub"), scanned("b", "/b.epub")], 10)
            .unwrap();
        store.save_progress("a", "{}", 0.4, 20).unwrap();
        store.add_annotation("a", "{}", "quote", "", 21).unwrap();

        assert!(store.remove_book("a").unwrap());
        assert!(!store.remove_book("missing").unwrap());

        assert!(store.get_book("a").unwrap().is_none());
        assert!(store.get_progress("a").unwrap().is_none());
        assert!(store.list_annotations("a").unwrap().is_empty());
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
        assert!(first.id > 0 && second.id > first.id);

        let listed = store.list_annotations("a").unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].quote, "quote one");
        assert_eq!(listed[1].note, "note");
        assert!(store.list_annotations("missing").unwrap().is_empty());

        let updated = store
            .update_annotation(first.id, "my note", 20)
            .unwrap()
            .expect("updated annotation");
        assert_eq!(updated.note, "my note");
        assert_eq!(updated.updated_at, 20);
        assert_eq!(updated.created_at, 10);
        assert!(store.update_annotation(9999, "x", 1).unwrap().is_none());

        assert!(store.delete_annotation(second.id).unwrap());
        assert!(!store.delete_annotation(second.id).unwrap());
        assert_eq!(store.list_annotations("a").unwrap().len(), 1);
        assert!(store.add_annotation("missing", "{}", "q", "", 1).is_err());
    }
}
