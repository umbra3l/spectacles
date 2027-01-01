//! UniFFI-facing API for the native mobile apps.
//!
//! Mirrors the Tauri commands in `src-tauri/src/lib.rs`: same semantics, plain records
//! instead of serde JSON, errors as a flat message enum.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::{import, preview, store, sync};

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum SpectaclesError {
    #[error("{message}")]
    Message { message: String },
}

fn err(error: impl std::fmt::Display) -> SpectaclesError {
    SpectaclesError::Message {
        message: error.to_string(),
    }
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Book {
    pub hash: String,
    pub path: String,
    pub format: String,
    pub size: u64,
    pub added_at: i64,
    pub downloaded: bool,
}

impl From<store::StoredBook> for Book {
    fn from(book: store::StoredBook) -> Self {
        Self {
            hash: book.hash,
            path: book.path,
            format: book.format.as_str().to_string(),
            size: book.size,
            added_at: book.added_at,
            downloaded: book.downloaded,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Progress {
    pub hash: String,
    pub locator: String,
    pub percent: f64,
    pub updated_at: i64,
}

impl From<store::Progress> for Progress {
    fn from(progress: store::Progress) -> Self {
        Self {
            hash: progress.hash,
            locator: progress.locator,
            percent: progress.percent,
            updated_at: progress.updated_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Annotation {
    pub id: String,
    pub hash: String,
    pub locator: String,
    pub quote: String,
    pub note: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

impl From<store::Annotation> for Annotation {
    fn from(annotation: store::Annotation) -> Self {
        Self {
            id: annotation.id,
            hash: annotation.hash,
            locator: annotation.locator,
            quote: annotation.quote,
            note: annotation.note,
            created_at: annotation.created_at,
            updated_at: annotation.updated_at,
            deleted_at: None,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Bookmark {
    pub id: String,
    pub hash: String,
    pub locator: String,
    pub label: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<store::Bookmark> for Bookmark {
    fn from(bookmark: store::Bookmark) -> Self {
        Self {
            id: bookmark.id,
            hash: bookmark.hash,
            locator: bookmark.locator,
            label: bookmark.label,
            created_at: bookmark.created_at,
            updated_at: bookmark.updated_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<store::Collection> for Collection {
    fn from(collection: store::Collection) -> Self {
        Self {
            id: collection.id,
            name: collection.name,
            parent_id: collection.parent_id,
            created_at: collection.created_at,
            updated_at: collection.updated_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CollectionBook {
    pub collection_id: String,
    pub hash: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<store::CollectionBook> for CollectionBook {
    fn from(entry: store::CollectionBook) -> Self {
        Self {
            collection_id: entry.collection_id,
            hash: entry.hash,
            created_at: entry.created_at,
            updated_at: entry.updated_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ImportSummary {
    pub scanned: u32,
    pub imported: u32,
    pub already_present: u32,
}

impl From<store::ImportSummary> for ImportSummary {
    fn from(summary: store::ImportSummary) -> Self {
        Self {
            scanned: count(summary.scanned),
            imported: count(summary.imported),
            already_present: count(summary.already_present),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncInfo {
    pub configured: bool,
    pub server_url: String,
    pub username: String,
    pub last_sync_at: Option<i64>,
    pub pending: u32,
}

impl From<sync::SyncInfo> for SyncInfo {
    fn from(info: sync::SyncInfo) -> Self {
        Self {
            configured: info.configured,
            server_url: info.server_url,
            username: info.username,
            last_sync_at: info.last_sync_at,
            pending: count(info.pending),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncSummary {
    pub pushed: u32,
    pub pulled: u32,
    pub last_sync_at: i64,
    pub pending: u32,
    pub books_uploaded: u32,
    pub books_downloaded: u32,
    pub books_removed: u32,
    pub books_listed: u32,
}

impl From<sync::SyncSummary> for SyncSummary {
    fn from(summary: sync::SyncSummary) -> Self {
        Self {
            pushed: count(summary.pushed),
            pulled: count(summary.pulled),
            last_sync_at: summary.last_sync_at,
            pending: count(summary.pending),
            books_uploaded: count(summary.books_uploaded),
            books_downloaded: count(summary.books_downloaded),
            books_removed: count(summary.books_removed),
            books_listed: count(summary.books_listed),
        }
    }
}

/// Stateful handle on a Spectacles data directory. Methods block on I/O; call
/// them from a background dispatcher (e.g. `Dispatchers.IO`).
#[derive(uniffi::Object)]
pub struct SpectaclesCore {
    db_path: PathBuf,
    books_dir: PathBuf,
    preview_dir: PathBuf,
}

#[uniffi::export]
impl SpectaclesCore {
    /// Same layout as the Tauri setup: `<data_dir>/library.db`, `previews/`, `books/`.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, SpectaclesError> {
        let data_dir = PathBuf::from(data_dir);
        std::fs::create_dir_all(&data_dir).map_err(err)?;
        let db_path = data_dir.join("library.db");
        let preview_dir = data_dir.join("previews");
        let books_dir = data_dir.join("books");
        std::fs::create_dir_all(&preview_dir).map_err(err)?;
        std::fs::create_dir_all(&books_dir).map_err(err)?;
        store::LibraryStore::open(&db_path).map_err(err)?;
        Ok(Arc::new(Self {
            db_path,
            books_dir,
            preview_dir,
        }))
    }

    pub fn list_books(&self) -> Result<Vec<Book>, SpectaclesError> {
        import::list_library(&self.db_path)
            .map(|books| books.into_iter().map(Book::from).collect())
            .map_err(err)
    }

    pub fn import_files(&self, paths: Vec<String>) -> Result<ImportSummary, SpectaclesError> {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        import::import_files(&self.db_path, &paths)
            .map(ImportSummary::from)
            .map_err(err)
    }

    pub fn import_directory(&self, root: String) -> Result<ImportSummary, SpectaclesError> {
        import::import_directory(&self.db_path, Path::new(&root))
            .map(ImportSummary::from)
            .map_err(err)
    }

    pub fn remove_book(&self, hash: String) -> Result<bool, SpectaclesError> {
        let book = store::LibraryStore::open(&self.db_path)
            .map_err(err)?
            .get_book(&hash)
            .map_err(err)?;
        let removed = import::remove_book(&self.db_path, &hash).map_err(err)?;
        if removed && let Some(book) = book {
            import::remove_owned_copy(&self.books_dir, &book.path);
        }
        preview::clear_preview(&self.preview_dir, &hash);
        Ok(removed)
    }

    pub fn read_book_bytes(&self, hash: String) -> Result<Vec<u8>, SpectaclesError> {
        import::read_book_bytes(&self.db_path, &hash).map_err(err)
    }

    pub fn read_text(&self, hash: String) -> Result<String, SpectaclesError> {
        import::read_book_text(&self.db_path, &hash).map_err(err)
    }

    pub fn save_book_text(&self, hash: String, content: String) -> Result<String, SpectaclesError> {
        import::save_book_text(&self.db_path, &hash, &content).map_err(err)
    }

    pub fn ensure_preview(&self, hash: String) -> Result<Option<String>, SpectaclesError> {
        if !preview::is_valid_hash(&hash) {
            return Err(err("invalid book hash"));
        }
        let book = store::LibraryStore::open(&self.db_path)
            .map_err(err)?
            .get_book(&hash)
            .map_err(err)?;
        let Some(book) = book else {
            return Ok(None);
        };
        import::ensure_downloaded(&book).map_err(err)?;
        let preview =
            preview::ensure_preview(&hash, Path::new(&book.path), book.format, &self.preview_dir)
                .map_err(err)?;
        Ok(preview.map(|jpeg| preview::to_data_url(&jpeg)))
    }

    pub fn download_book(&self, hash: String) -> Result<Book, SpectaclesError> {
        sync::download_remote_book(&self.db_path, &self.books_dir, &hash)
            .map(Book::from)
            .map_err(err)
    }

    pub fn list_progress(&self) -> Result<Vec<Progress>, SpectaclesError> {
        store::LibraryStore::open(&self.db_path)
            .map_err(err)?
            .list_progress()
            .map(|items| items.into_iter().map(Progress::from).collect())
            .map_err(err)
    }

    pub fn save_progress(
        &self,
        hash: String,
        locator: String,
        percent: f64,
    ) -> Result<(), SpectaclesError> {
        if !preview::is_valid_hash(&hash) {
            return Err(err("invalid book hash"));
        }
        let updated_at = import::now_unix_ms();
        store::LibraryStore::open(&self.db_path)
            .map_err(err)?
            .save_progress(&hash, &locator, percent, updated_at)
            .map_err(err)
    }

    pub fn list_annotations(&self, hash: String) -> Result<Vec<Annotation>, SpectaclesError> {
        import::list_annotations(&self.db_path, &hash)
            .map(|items| items.into_iter().map(Annotation::from).collect())
            .map_err(err)
    }

    pub fn add_annotation(
        &self,
        hash: String,
        locator: String,
        quote: String,
        note: String,
    ) -> Result<Annotation, SpectaclesError> {
        import::add_annotation(&self.db_path, &hash, &locator, &quote, &note)
            .map(Annotation::from)
            .map_err(err)
    }

    pub fn update_annotation(
        &self,
        id: String,
        note: String,
    ) -> Result<Option<Annotation>, SpectaclesError> {
        import::update_annotation(&self.db_path, &id, &note)
            .map(|updated| updated.map(Annotation::from))
            .map_err(err)
    }

    pub fn delete_annotation(&self, id: String) -> Result<bool, SpectaclesError> {
        import::delete_annotation(&self.db_path, &id).map_err(err)
    }

    pub fn list_bookmarks(&self, hash: String) -> Result<Vec<Bookmark>, SpectaclesError> {
        import::list_bookmarks(&self.db_path, &hash)
            .map(|items| items.into_iter().map(Bookmark::from).collect())
            .map_err(err)
    }

    pub fn add_bookmark(
        &self,
        hash: String,
        locator: String,
        label: String,
    ) -> Result<Bookmark, SpectaclesError> {
        import::add_bookmark(&self.db_path, &hash, &locator, &label)
            .map(Bookmark::from)
            .map_err(err)
    }

    pub fn delete_bookmark(&self, id: String) -> Result<bool, SpectaclesError> {
        import::delete_bookmark(&self.db_path, &id).map_err(err)
    }

    pub fn list_collections(&self) -> Result<Vec<Collection>, SpectaclesError> {
        import::list_collections(&self.db_path)
            .map(|items| items.into_iter().map(Collection::from).collect())
            .map_err(err)
    }

    pub fn list_collection_books(&self) -> Result<Vec<CollectionBook>, SpectaclesError> {
        import::list_collection_books(&self.db_path)
            .map(|items| items.into_iter().map(CollectionBook::from).collect())
            .map_err(err)
    }

    pub fn create_collection(
        &self,
        name: String,
        parent_id: Option<String>,
    ) -> Result<Collection, SpectaclesError> {
        import::create_collection(&self.db_path, &name, parent_id)
            .map(Collection::from)
            .map_err(err)
    }

    pub fn rename_collection(&self, id: String, name: String) -> Result<bool, SpectaclesError> {
        import::rename_collection(&self.db_path, &id, &name).map_err(err)
    }

    pub fn delete_collection(&self, id: String) -> Result<bool, SpectaclesError> {
        import::delete_collection(&self.db_path, &id).map_err(err)
    }

    pub fn add_book_to_collection(
        &self,
        collection_id: String,
        hash: String,
    ) -> Result<(), SpectaclesError> {
        import::add_book_to_collection(&self.db_path, &collection_id, &hash).map_err(err)
    }

    pub fn remove_book_from_collection(
        &self,
        collection_id: String,
        hash: String,
    ) -> Result<bool, SpectaclesError> {
        import::remove_book_from_collection(&self.db_path, &collection_id, &hash).map_err(err)
    }

    pub fn sync_status(&self) -> Result<SyncInfo, SpectaclesError> {
        sync::status(&self.db_path).map(SyncInfo::from).map_err(err)
    }

    pub fn sync_register(
        &self,
        server_url: String,
        username: String,
        password: String,
    ) -> Result<SyncInfo, SpectaclesError> {
        sync::register(&self.db_path, &server_url, &username, &password)
            .map(SyncInfo::from)
            .map_err(err)
    }

    pub fn sync_login(
        &self,
        server_url: String,
        username: String,
        password: String,
    ) -> Result<SyncInfo, SpectaclesError> {
        sync::login(&self.db_path, &server_url, &username, &password)
            .map(SyncInfo::from)
            .map_err(err)
    }

    pub fn sync_logout(&self) -> Result<SyncInfo, SpectaclesError> {
        sync::logout(&self.db_path).map(SyncInfo::from).map_err(err)
    }

    pub fn sync_now(&self) -> Result<SyncSummary, SpectaclesError> {
        sync::sync_now(&self.db_path, &self.books_dir)
            .map(SyncSummary::from)
            .map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn ffi_round_trip_covers_books_progress_notes_and_collections() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let core = SpectaclesCore::new(data_dir.to_string_lossy().into_owned()).unwrap();

        // Import a Markdown file and check the book DTO.
        let source = dir.path().join("note.md");
        write(&source, "# Title\n\nBody.");
        let summary = core
            .import_files(vec![source.to_string_lossy().into_owned()])
            .unwrap();
        assert_eq!(summary.scanned, 1);
        assert_eq!(summary.imported, 1);
        assert_eq!(summary.already_present, 0);
        let books = core.list_books().unwrap();
        assert_eq!(books.len(), 1);
        let book = books[0].clone();
        assert_eq!(book.format, "markdown");
        assert!(book.downloaded);
        assert_eq!(
            core.read_text(book.hash.clone()).unwrap(),
            "# Title\n\nBody."
        );

        // Progress.
        core.save_progress(book.hash.clone(), "{\"offset\":3}".into(), 0.25)
            .unwrap();
        let progress = core.list_progress().unwrap();
        assert_eq!(progress.len(), 1);
        assert_eq!(progress[0].hash, book.hash);
        assert_eq!(progress[0].percent, 0.25);
        assert!(core.save_progress("bad".into(), "x".into(), 0.1).is_err());

        // Annotations.
        let annotation = core
            .add_annotation(
                book.hash.clone(),
                "{\"start\":0}".into(),
                "# Title".into(),
                "first".into(),
            )
            .unwrap();
        assert_eq!(annotation.deleted_at, None);
        let updated = core
            .update_annotation(annotation.id.clone(), "edited".into())
            .unwrap()
            .unwrap();
        assert_eq!(updated.note, "edited");
        assert_eq!(core.list_annotations(book.hash.clone()).unwrap().len(), 1);
        assert!(core.delete_annotation(annotation.id.clone()).unwrap());
        assert!(core.list_annotations(book.hash.clone()).unwrap().is_empty());

        // Bookmarks.
        let bookmark = core
            .add_bookmark(book.hash.clone(), "{\"offset\":5}".into(), "here".into())
            .unwrap();
        assert_eq!(bookmark.label, "here");
        assert_eq!(core.list_bookmarks(book.hash.clone()).unwrap().len(), 1);
        assert!(core.delete_bookmark(bookmark.id).unwrap());
        assert!(core.list_bookmarks(book.hash.clone()).unwrap().is_empty());

        // Collections: nested create, rename, membership, remove, delete.
        let parent = core.create_collection("Fiction".into(), None).unwrap();
        assert_eq!(parent.parent_id, None);
        let child = core
            .create_collection("Sci-Fi".into(), Some(parent.id.clone()))
            .unwrap();
        assert_eq!(child.parent_id.as_deref(), Some(parent.id.as_str()));
        assert!(
            core.rename_collection(child.id.clone(), "Space".into())
                .unwrap()
        );
        core.add_book_to_collection(child.id.clone(), book.hash.clone())
            .unwrap();
        let members = core.list_collection_books().unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].collection_id, child.id);
        assert_eq!(members[0].hash, book.hash);
        assert_eq!(core.list_collections().unwrap().len(), 2);
        assert!(
            core.remove_book_from_collection(child.id.clone(), book.hash.clone())
                .unwrap()
        );
        assert!(core.delete_collection(child.id).unwrap());
        assert!(core.delete_collection(parent.id).unwrap());
        assert!(core.list_collections().unwrap().is_empty());

        // Editing text rekeys the book and keeps progress/annotations.
        core.save_progress(book.hash.clone(), "{\"offset\":3}".into(), 0.5)
            .unwrap();
        let rekeyed = core
            .save_book_text(book.hash.clone(), "# Changed\n\nBody.".into())
            .unwrap();
        assert_ne!(rekeyed, book.hash);
        let books = core.list_books().unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].hash, rekeyed);
        assert_eq!(core.list_progress().unwrap()[0].hash, rekeyed);

        // Removing the book deletes the app-owned copy.
        assert!(core.remove_book(rekeyed.clone()).unwrap());
        assert!(core.list_books().unwrap().is_empty());
        assert!(core.read_text(rekeyed).is_err());
    }

    #[test]
    fn ffi_sync_status_defaults_and_preview_of_unknown_book() {
        let dir = tempfile::tempdir().unwrap();
        let core =
            SpectaclesCore::new(dir.path().join("data").to_string_lossy().into_owned()).unwrap();
        let info = core.sync_status().unwrap();
        assert!(!info.configured);
        assert_eq!(info.pending, 0);
        assert!(core.ensure_preview("nope".into()).is_err());
        let missing = "0".repeat(64);
        assert_eq!(core.ensure_preview(missing).unwrap(), None);
    }
}
