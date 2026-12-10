use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BookFormat {
    Epub,
    Pdf,
    Markdown,
    Txt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScannedBook {
    pub path: PathBuf,
    pub size: u64,
    /// Lowercase hex BLAKE3 digest of the file contents.
    pub hash: String,
    pub format: BookFormat,
}

#[derive(Debug)]
pub enum ScanError {
    RootNotDirectory(PathBuf),
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScanError::RootNotDirectory(path) => {
                write!(f, "library root is not a directory: {}", path.display())
            }
            ScanError::Io { path, source } => {
                write!(f, "failed to read {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ScanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ScanError::Io { source, .. } => Some(source),
            ScanError::RootNotDirectory(_) => None,
        }
    }
}

/// Walk `root` recursively and return every supported book file.
///
/// Contract:
/// - Only `.epub`, `.pdf`, `.md`/`.markdown`, and `.txt` files (case-insensitive).
/// - Hidden files and directories (name starts with `.`) are skipped.
/// - Symlinks are not followed.
/// - Files with identical contents are deduplicated by hash, keeping the
///   lexicographically first path.
/// - Results are sorted by path.
pub fn scan_library(_root: &Path) -> Result<Vec<ScannedBook>, ScanError> {
    unimplemented!("scan_library")
}
