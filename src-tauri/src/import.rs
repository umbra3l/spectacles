use std::fmt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::library::{ScanError, scan_library};
use crate::store::{ImportSummary, LibraryStore, StoreError, StoredBook};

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
    import_directory_at(db_path, root, now_unix())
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

pub fn list_library(db_path: &Path) -> Result<Vec<StoredBook>, ImportError> {
    Ok(LibraryStore::open(db_path)?.list_books()?)
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}
