use std::collections::HashSet;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BookFormat {
    Epub,
    Pdf,
    Markdown,
    Txt,
}

impl BookFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            BookFormat::Epub => "epub",
            BookFormat::Pdf => "pdf",
            BookFormat::Markdown => "markdown",
            BookFormat::Txt => "txt",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "epub" => Some(BookFormat::Epub),
            "pdf" => Some(BookFormat::Pdf),
            "markdown" => Some(BookFormat::Markdown),
            "txt" => Some(BookFormat::Txt),
            _ => None,
        }
    }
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
pub fn scan_library(root: &Path) -> Result<Vec<ScannedBook>, ScanError> {
    if !root.is_dir() {
        return Err(ScanError::RootNotDirectory(root.to_path_buf()));
    }

    let mut candidates = Vec::new();

    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(|entry| entry.depth() == 0 || !is_hidden(entry.file_name()))
    {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                let path = error.path().unwrap_or(root).to_path_buf();
                return Err(ScanError::Io {
                    path,
                    source: io::Error::other(error.to_string()),
                });
            }
        };

        if !entry.file_type().is_file() {
            continue;
        }

        if let Some(format) = format_of(entry.path()) {
            candidates.push((entry.into_path(), format));
        }
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    collect_books(candidates)
}

/// Hash the supported book files among `paths`.
///
/// Unsupported extensions and non-files are skipped; identical contents are
/// deduplicated by hash, keeping the lexicographically first path.
pub fn scan_files(paths: &[PathBuf]) -> Result<Vec<ScannedBook>, ScanError> {
    let mut candidates: Vec<(PathBuf, BookFormat)> = paths
        .iter()
        .filter(|path| path.is_file())
        .filter_map(|path| format_of(path).map(|format| (path.clone(), format)))
        .collect();

    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    collect_books(candidates)
}

fn collect_books(candidates: Vec<(PathBuf, BookFormat)>) -> Result<Vec<ScannedBook>, ScanError> {
    let mut seen = HashSet::new();
    let mut books = Vec::new();

    for (path, format) in candidates {
        let bytes = std::fs::read(&path).map_err(|source| ScanError::Io {
            path: path.clone(),
            source,
        })?;
        let hash = blake3::hash(&bytes).to_hex().to_string();

        if !seen.insert(hash.clone()) {
            continue;
        }

        books.push(ScannedBook {
            path,
            size: bytes.len() as u64,
            hash,
            format,
        });
    }

    Ok(books)
}

fn is_hidden(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

fn format_of(path: &Path) -> Option<BookFormat> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "epub" => Some(BookFormat::Epub),
        "pdf" => Some(BookFormat::Pdf),
        "md" | "markdown" => Some(BookFormat::Markdown),
        "txt" => Some(BookFormat::Txt),
        _ => None,
    }
}
