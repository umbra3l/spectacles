use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use crate::library::{BookFormat, ScanError, scan_files, scan_library};
use crate::store::{
    Annotation, Bookmark, Collection, CollectionBook, ImportSummary, LibraryStore, StoreError,
    StoredBook,
};

#[derive(Debug)]
pub enum ImportError {
    Scan(ScanError),
    Store(StoreError),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Scan(error) => error.fmt(f),
            ImportError::Store(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ImportError::Scan(error) => Some(error),
            ImportError::Store(error) => Some(error),
        }
    }
}

impl From<ScanError> for ImportError {
    fn from(error: ScanError) -> Self {
        ImportError::Scan(error)
    }
}

impl From<StoreError> for ImportError {
    fn from(error: StoreError) -> Self {
        ImportError::Store(error)
    }
}

/// Scan `root` and add unseen books to the library database at `db_path`.
pub fn import_directory(db_path: &Path, root: &Path) -> Result<ImportSummary, ImportError> {
    import_directory_at(db_path, root, now_unix_ms())
}

pub fn import_directory_at(
    db_path: &Path,
    root: &Path,
    added_at: i64,
) -> Result<ImportSummary, ImportError> {
    let books = scan_library(root)?;
    let mut store = LibraryStore::open(db_path)?;
    Ok(store.import_books(&books, added_at)?)
}

/// Hash the chosen files and add unseen books to the library database at `db_path`.
pub fn import_files(db_path: &Path, paths: &[PathBuf]) -> Result<ImportSummary, ImportError> {
    import_files_at(db_path, paths, now_unix_ms())
}

pub fn import_files_at(
    db_path: &Path,
    paths: &[PathBuf],
    added_at: i64,
) -> Result<ImportSummary, ImportError> {
    let books = scan_files(paths)?;
    let mut store = LibraryStore::open(db_path)?;
    Ok(store.import_books(&books, added_at)?)
}

/// Remove a book (and its progress) from the library. The file on disk is untouched.
pub fn remove_book(db_path: &Path, hash: &str) -> Result<bool, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .remove_book(hash, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn list_library(db_path: &Path) -> Result<Vec<StoredBook>, ImportError> {
    Ok(LibraryStore::open(db_path)?.list_books()?)
}

/// Cloud-only rows listed by sync have no file on this device yet.
pub(crate) fn ensure_downloaded(book: &StoredBook) -> Result<(), String> {
    if book.downloaded && !book.path.is_empty() {
        Ok(())
    } else {
        Err("This book is not downloaded yet.".to_string())
    }
}

/// Delete a downloaded copy that lives inside the app's own `books_dir`, plus its
/// per-book folder when empty. Files outside `books_dir` belong to the user.
pub(crate) fn remove_owned_copy(books_dir: &Path, book_path: &str) {
    let path = Path::new(book_path);
    let Ok(relative) = path.strip_prefix(books_dir) else {
        return;
    };
    if relative.components().count() < 2 {
        return;
    }
    let _ = std::fs::remove_file(path);
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_dir(folder);
    }
}

const MAX_TEXT_BYTES: u64 = 8 * 1024 * 1024;

/// Read a Markdown or plain-text book's contents as UTF-8 (lossy for invalid bytes).
pub fn read_book_text(db_path: &Path, hash: &str) -> Result<String, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    let book = LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .get_book(hash)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "book not found".to_string())?;
    ensure_downloaded(&book)?;
    if !matches!(book.format, BookFormat::Markdown | BookFormat::Txt) {
        return Err("text reader only supports Markdown and plain text".to_string());
    }
    let metadata = std::fs::metadata(&book.path).map_err(|error| error.to_string())?;
    if metadata.len() > MAX_TEXT_BYTES {
        return Err("book is too large for the text reader".to_string());
    }
    let bytes = std::fs::read(&book.path).map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

const MAX_BOOK_BYTES: u64 = 1024 * 1024 * 1024;

/// Read the raw bytes of a PDF or EPUB book for its renderer.
pub fn read_book_bytes(db_path: &Path, hash: &str) -> Result<Vec<u8>, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    let book = LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .get_book(hash)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "book not found".to_string())?;
    ensure_downloaded(&book)?;
    if !matches!(book.format, BookFormat::Pdf | BookFormat::Epub) {
        return Err("binary reader only supports PDF and EPUB".to_string());
    }
    let metadata = std::fs::metadata(&book.path).map_err(|error| error.to_string())?;
    if metadata.len() > MAX_BOOK_BYTES {
        return Err("book is too large for the in-memory reader".to_string());
    }
    std::fs::read(&book.path).map_err(|error| error.to_string())
}

/// Overwrite a Markdown/text book's file with new content, re-keying it by its new hash.
pub fn save_book_text(db_path: &Path, hash: &str, content: &str) -> Result<String, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    if content.len() as u64 > MAX_TEXT_BYTES {
        return Err("book is too large for the text editor".to_string());
    }
    let mut store = LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    let book = store
        .get_book(hash)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "book not found".to_string())?;
    ensure_downloaded(&book)?;
    if !matches!(book.format, BookFormat::Markdown | BookFormat::Txt) {
        return Err("only Markdown and text books can be edited".to_string());
    }
    let new_hash = blake3::hash(content.as_bytes()).to_hex().to_string();
    if new_hash == hash {
        replace_file_atomically(Path::new(&book.path), content.as_bytes())
            .map_err(|error| format!("could not save {}: {error}", book.path))?;
        return Ok(new_hash);
    }
    if store
        .get_book(&new_hash)
        .map_err(|error| error.to_string())?
        .is_some()
    {
        return Err("another book with identical content already exists".to_string());
    }
    // Keep the previous bytes so a failed rekey can restore the file.
    let metadata = std::fs::metadata(&book.path)
        .map_err(|error| format!("could not read {}: {error}", book.path))?;
    if metadata.len() > MAX_TEXT_BYTES {
        return Err("book is too large for the text editor".to_string());
    }
    let old_bytes = std::fs::read(&book.path)
        .map_err(|error| format!("could not read {}: {error}", book.path))?;
    replace_file_atomically(Path::new(&book.path), content.as_bytes())
        .map_err(|error| format!("could not save {}: {error}", book.path))?;
    if let Err(error) = store.rekey_book(hash, &new_hash, content.len() as u64, now_unix_ms()) {
        return Err(
            match replace_file_atomically(Path::new(&book.path), &old_bytes) {
                Ok(()) => format!(
                    "could not update the library after saving {}: {error}; restored the original file",
                    book.path
                ),
                Err(restore_error) => format!(
                    "could not update the library after saving {}: {error}; restoring the original file failed: {restore_error}",
                    book.path
                ),
            },
        );
    }
    Ok(new_hash)
}

/// Replace `path` via a temp file in the same directory so a failed write never
/// leaves partial content under the original name.
fn replace_file_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "book path has no valid file name".to_string())?;
    let temp_path = parent.join(format!(".{name}.{}.tmp", Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        {
            let mut file = std::fs::File::create(&temp_path)?;
            file.write_all(bytes)?;
            if let Ok(metadata) = std::fs::metadata(path) {
                let _ = file.set_permissions(metadata.permissions());
            }
            file.sync_all()?;
        }
        std::fs::rename(&temp_path, path)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(error.to_string());
    }
    Ok(())
}

const MAX_ANNOTATION_QUOTE_BYTES: usize = 4_000;
const MAX_ANNOTATION_NOTE_BYTES: usize = 20_000;
const MAX_ANNOTATION_LOCATOR_BYTES: usize = 10_000;

pub fn list_annotations(db_path: &Path, hash: &str) -> Result<Vec<Annotation>, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .list_annotations(hash)
        .map_err(|error| error.to_string())
}

pub fn add_annotation(
    db_path: &Path,
    hash: &str,
    locator: &str,
    quote: &str,
    note: &str,
) -> Result<Annotation, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    if quote.trim().is_empty() {
        return Err("annotation quote must not be empty".to_string());
    }
    if quote.len() > MAX_ANNOTATION_QUOTE_BYTES {
        return Err("annotation quote is too long".to_string());
    }
    if note.len() > MAX_ANNOTATION_NOTE_BYTES {
        return Err("annotation note is too long".to_string());
    }
    if locator.trim().is_empty() || locator.len() > MAX_ANNOTATION_LOCATOR_BYTES {
        return Err("invalid annotation locator".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .add_annotation(hash, locator, quote, note, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn update_annotation(
    db_path: &Path,
    id: &str,
    note: &str,
) -> Result<Option<Annotation>, String> {
    if note.len() > MAX_ANNOTATION_NOTE_BYTES {
        return Err("annotation note is too long".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .update_annotation(id, note, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn delete_annotation(db_path: &Path, id: &str) -> Result<bool, String> {
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .delete_annotation(id, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn list_bookmarks(db_path: &Path, hash: &str) -> Result<Vec<Bookmark>, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .list_bookmarks(hash)
        .map_err(|error| error.to_string())
}

pub fn add_bookmark(
    db_path: &Path,
    hash: &str,
    locator: &str,
    label: &str,
) -> Result<Bookmark, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .add_bookmark(hash, locator, label, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn delete_bookmark(db_path: &Path, id: &str) -> Result<bool, String> {
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .delete_bookmark(id, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn list_collections(db_path: &Path) -> Result<Vec<Collection>, String> {
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .list_collections()
        .map_err(|error| error.to_string())
}

pub fn list_collection_books(db_path: &Path) -> Result<Vec<CollectionBook>, String> {
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .list_collection_books()
        .map_err(|error| error.to_string())
}

pub fn create_collection(
    db_path: &Path,
    name: &str,
    parent_id: Option<String>,
) -> Result<Collection, String> {
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .create_collection(name, parent_id, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn rename_collection(db_path: &Path, id: &str, name: &str) -> Result<bool, String> {
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .rename_collection(id, name, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn delete_collection(db_path: &Path, id: &str) -> Result<bool, String> {
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .delete_collection(id, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn add_book_to_collection(
    db_path: &Path,
    collection_id: &str,
    hash: &str,
) -> Result<(), String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .add_book_to_collection(collection_id, hash, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub fn remove_book_from_collection(
    db_path: &Path,
    collection_id: &str,
    hash: &str,
) -> Result<bool, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    LibraryStore::open(db_path)
        .map_err(|error| error.to_string())?
        .remove_book_from_collection(collection_id, hash, now_unix_ms())
        .map_err(|error| error.to_string())
}

pub(crate) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}
