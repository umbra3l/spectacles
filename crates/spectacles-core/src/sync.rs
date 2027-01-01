use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::import::{now_unix_ms, remove_owned_copy};
use crate::store::{
    LibraryStore, StoredBook, SyncAnnotationRow, SyncBookmarkRow, SyncCollectionBookRow,
    SyncCollectionRow, SyncProgressRow,
};

const SYNC_TIMEOUT: Duration = Duration::from_secs(15);
const BOOK_TIMEOUT: Duration = Duration::from_secs(600);
const SUPPORTED_FORMATS: [&str; 4] = ["epub", "pdf", "markdown", "txt"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncInfo {
    pub configured: bool,
    pub server_url: String,
    pub username: String,
    pub last_sync_at: Option<i64>,
    pub pending: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub pushed: usize,
    pub pulled: usize,
    pub last_sync_at: i64,
    pub pending: usize,
    pub books_uploaded: usize,
    pub books_downloaded: usize,
    /// Cloud rows added to the library for remote books not present on this device.
    pub books_listed: usize,
    pub books_removed: usize,
}

#[derive(Debug, Serialize)]
struct AuthRequest<'a> {
    username: &'a str,
    password: &'a str,
}

#[derive(Debug, Deserialize)]
struct AuthResponse {
    token: String,
    username: String,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    #[serde(default)]
    error: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncRequest {
    cursor: i64,
    progress: Vec<SyncProgressRow>,
    annotations: Vec<SyncAnnotationRow>,
    bookmarks: Vec<SyncBookmarkRow>,
    collections: Vec<SyncCollectionRow>,
    collection_books: Vec<SyncCollectionBookRow>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncResponse {
    cursor: i64,
    #[serde(default)]
    progress: Vec<SyncProgressRow>,
    #[serde(default)]
    annotations: Vec<SyncAnnotationRow>,
    #[serde(default)]
    bookmarks: Vec<SyncBookmarkRow>,
    #[serde(default)]
    collections: Vec<SyncCollectionRow>,
    #[serde(default)]
    collection_books: Vec<SyncCollectionBookRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteBook {
    hash: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    format: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    deleted_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct BooksResponse {
    #[serde(default)]
    books: Vec<RemoteBook>,
}

#[derive(Debug, Default)]
struct BookSyncOutcome {
    uploaded: usize,
    listed: usize,
    removed: usize,
}

/// Trim, validate and normalise a sync server base URL (no trailing slash).
pub fn normalize_server_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Enter the sync server URL".to_string());
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Server URL must start with http:// or https://".to_string());
    }
    if trimmed.contains(char::is_whitespace) {
        return Err("Server URL must not contain spaces".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn status(db_path: &Path) -> Result<SyncInfo, String> {
    let mut store = LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    info(&mut store)
}

pub fn register(
    db_path: &Path,
    server_url: &str,
    username: &str,
    password: &str,
) -> Result<SyncInfo, String> {
    authenticate(db_path, server_url, username, password, "register")
}

pub fn login(
    db_path: &Path,
    server_url: &str,
    username: &str,
    password: &str,
) -> Result<SyncInfo, String> {
    authenticate(db_path, server_url, username, password, "login")
}

fn authenticate(
    db_path: &Path,
    server_url: &str,
    username: &str,
    password: &str,
    route: &str,
) -> Result<SyncInfo, String> {
    let base = normalize_server_url(server_url)?;
    let username = username.trim();
    if username.is_empty() {
        return Err("Username is required".to_string());
    }
    if password.is_empty() {
        return Err("Password is required".to_string());
    }
    let response: AuthResponse = post_json(
        &format!("{base}/api/v1/{route}"),
        None,
        &AuthRequest { username, password },
    )?;
    if response.token.is_empty() || response.username.is_empty() {
        return Err("Sync server returned an incomplete account response".to_string());
    }
    let mut store = LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    store
        .save_sync_account(&base, &response.username, &response.token, 0, None)
        .map_err(|error| error.to_string())?;
    info(&mut store)
}

pub fn logout(db_path: &Path) -> Result<SyncInfo, String> {
    let mut store = LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    let state = store
        .sync_state()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    if !state.server_url.is_empty() && !state.token.is_empty() {
        let url = format!("{}/api/v1/logout", state.server_url.trim_end_matches('/'));
        let _: Result<serde_json::Value, String> =
            post_json(&url, Some(&state.token), &serde_json::json!({}));
    }
    store
        .clear_sync_account()
        .map_err(|error| error.to_string())?;
    info(&mut store)
}

pub fn sync_now(db_path: &Path, books_dir: &Path) -> Result<SyncSummary, String> {
    let mut store = LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    let state = store
        .sync_state()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    if state.server_url.is_empty() || state.token.is_empty() {
        return Err("Sync is not set up yet".to_string());
    }
    let base = normalize_server_url(&state.server_url)?;
    let books = sync_books(&mut store, &base, &state.token, books_dir)?;

    // Re-read the state: syncing books may have reset the cursor (new local books) or
    // cleared pushed tombstones.
    let state = store
        .sync_state()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    let push_progress = store.dirty_progress().map_err(|error| error.to_string())?;
    let push_annotations = store
        .dirty_annotations()
        .map_err(|error| error.to_string())?;
    let push_bookmarks = store.dirty_bookmarks().map_err(|error| error.to_string())?;
    let push_collections = store
        .dirty_collections()
        .map_err(|error| error.to_string())?;
    let push_collection_books = store
        .dirty_collection_books()
        .map_err(|error| error.to_string())?;
    let pushed = push_progress.len()
        + push_annotations.len()
        + push_bookmarks.len()
        + push_collections.len()
        + push_collection_books.len();
    let request = SyncRequest {
        cursor: state.cursor,
        progress: push_progress.clone(),
        annotations: push_annotations.clone(),
        bookmarks: push_bookmarks.clone(),
        collections: push_collections.clone(),
        collection_books: push_collection_books.clone(),
    };
    let response: SyncResponse =
        post_json(&format!("{base}/api/v1/sync"), Some(&state.token), &request)?;
    // The server echoes rows we just pushed when the cursor moves past them; count
    // only rows that were not part of our own push as received.
    let pushed_progress_keys: HashSet<(&str, i64)> = push_progress
        .iter()
        .map(|row| (row.hash.as_str(), row.updated_at))
        .collect();
    let pushed_annotation_keys: HashSet<(&str, i64)> = push_annotations
        .iter()
        .map(|row| (row.id.as_str(), row.updated_at))
        .collect();
    let pushed_bookmark_keys: HashSet<(&str, i64)> = push_bookmarks
        .iter()
        .map(|row| (row.id.as_str(), row.updated_at))
        .collect();
    let pushed_collection_keys: HashSet<(&str, i64)> = push_collections
        .iter()
        .map(|row| (row.id.as_str(), row.updated_at))
        .collect();
    let pushed_collection_book_keys: HashSet<(&str, &str, i64)> = push_collection_books
        .iter()
        .map(|row| {
            (
                row.collection_id.as_str(),
                row.hash.as_str(),
                row.updated_at,
            )
        })
        .collect();
    let pulled = response
        .progress
        .iter()
        .filter(|row| !pushed_progress_keys.contains(&(row.hash.as_str(), row.updated_at)))
        .count()
        + response
            .annotations
            .iter()
            .filter(|row| !pushed_annotation_keys.contains(&(row.id.as_str(), row.updated_at)))
            .count()
        + response
            .bookmarks
            .iter()
            .filter(|row| !pushed_bookmark_keys.contains(&(row.id.as_str(), row.updated_at)))
            .count()
        + response
            .collections
            .iter()
            .filter(|row| !pushed_collection_keys.contains(&(row.id.as_str(), row.updated_at)))
            .count()
        + response
            .collection_books
            .iter()
            .filter(|row| {
                !pushed_collection_book_keys.contains(&(
                    row.collection_id.as_str(),
                    row.hash.as_str(),
                    row.updated_at,
                ))
            })
            .count();
    let now = now_unix();
    store
        .apply_sync(
            &push_progress,
            &push_annotations,
            &push_bookmarks,
            &push_collections,
            &push_collection_books,
            &response.progress,
            &response.annotations,
            &response.bookmarks,
            &response.collections,
            &response.collection_books,
            response.cursor,
            now,
        )
        .map_err(|error| error.to_string())?;
    let pending = store
        .pending_sync_count()
        .map_err(|error| error.to_string())?;
    Ok(SyncSummary {
        pushed,
        pulled,
        last_sync_at: now,
        pending,
        books_uploaded: books.uploaded,
        books_downloaded: 0,
        books_listed: books.listed,
        books_removed: books.removed,
    })
}

/// Download one cloud-listed book on demand into this device's library.
pub fn download_remote_book(
    db_path: &Path,
    books_dir: &Path,
    hash: &str,
) -> Result<StoredBook, String> {
    if !crate::preview::is_valid_hash(hash) {
        return Err("invalid book hash".to_string());
    }
    let mut store = LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    let state = store
        .sync_state()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    if state.server_url.is_empty() || state.token.is_empty() {
        return Err("Set up sync in Settings before downloading books.".to_string());
    }
    let base = normalize_server_url(&state.server_url)?;
    let remote: BooksResponse = get_json(&format!("{base}/api/v1/books"), &state.token)?;
    let Some(entry) = remote
        .books
        .into_iter()
        .find(|book| book.hash == hash && book.deleted_at.is_none())
    else {
        return Err("Book is no longer available on the server.".to_string());
    };
    if !SUPPORTED_FORMATS.contains(&entry.format.as_str()) {
        return Err("This book's format cannot be downloaded.".to_string());
    }
    let downloaded = download_book(&base, &state.token, &entry, books_dir)?;
    let path = downloaded.path.to_string_lossy().into_owned();
    // Inserting first marks the new row downloaded; for an existing cloud row the
    // insert is ignored and mark_book_downloaded points it at the file.
    store
        .add_synced_book(hash, &path, &entry.format, downloaded.size, now_unix_ms())
        .map_err(|error| error.to_string())?;
    store
        .mark_book_downloaded(hash, &path, downloaded.size)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Could not save the downloaded book.".to_string())
}

fn sync_books(
    store: &mut LibraryStore,
    base: &str,
    token: &str,
    books_dir: &Path,
) -> Result<BookSyncOutcome, String> {
    let mut outcome = BookSyncOutcome::default();

    // 1. Push local removals as server tombstones.
    let pending_tombstones = store
        .pending_book_tombstones()
        .map_err(|error| error.to_string())?;
    let tombstoned: HashSet<String> = pending_tombstones
        .iter()
        .map(|(hash, _)| hash.clone())
        .collect();
    for (hash, _) in pending_tombstones {
        delete_remote_book(base, token, &hash)?;
        store
            .clear_book_tombstone(&hash)
            .map_err(|error| error.to_string())?;
    }

    // 2. Fetch the account's book list (live + tombstones).
    let remote: BooksResponse = get_json(&format!("{base}/api/v1/books"), token)?;
    let remote_by_hash: HashMap<String, RemoteBook> = remote
        .books
        .into_iter()
        .map(|book| (book.hash.clone(), book))
        .collect();

    // 3. Apply remote tombstones to books added before the deletion.
    for book in store.list_books().map_err(|error| error.to_string())? {
        if let Some(entry) = remote_by_hash.get(&book.hash)
            && let Some(deleted_at) = entry.deleted_at
            && book.added_at <= deleted_at
            && store
                .remove_book_from_remote(&book.hash)
                .map_err(|error| error.to_string())?
        {
            remove_owned_copy(books_dir, &book.path);
            outcome.removed += 1;
        }
    }

    // 4. Upload local books the server does not have (or that were re-imported after
    //    a remote tombstone).
    for book in store.list_books().map_err(|error| error.to_string())? {
        if !book.downloaded || book.path.is_empty() {
            // Cloud-only row: no file on this device yet.
            continue;
        }
        let should_upload = match remote_by_hash.get(&book.hash) {
            None => true,
            Some(entry) => entry
                .deleted_at
                .is_some_and(|deleted_at| book.added_at > deleted_at),
        };
        if !should_upload {
            continue;
        }
        let path = Path::new(&book.path);
        if !path.is_file() {
            // File moved or deleted outside the app; don't block the rest of sync.
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("book");
        upload_book(base, token, &book.hash, name, book.format.as_str(), path)?;
        outcome.uploaded += 1;
    }

    // 5. List live remote books that are not in this device's library yet as
    //    cloud-only rows; files are fetched on demand via `download_remote_book`.
    let local_hashes: HashSet<String> = store
        .list_books()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|book| book.hash)
        .collect();
    let now = now_unix_ms();
    for entry in remote_by_hash.values() {
        if entry.deleted_at.is_some()
            || local_hashes.contains(&entry.hash)
            || tombstoned.contains(&entry.hash)
        {
            continue;
        }
        if !SUPPORTED_FORMATS.contains(&entry.format.as_str()) {
            continue;
        }
        if store
            .add_cloud_book(&entry.hash, &entry.format, entry.size, now)
            .map_err(|error| error.to_string())?
        {
            outcome.listed += 1;
        }
    }

    Ok(outcome)
}

fn upload_book(
    base: &str,
    token: &str,
    hash: &str,
    name: &str,
    format: &str,
    path: &Path,
) -> Result<(), String> {
    let file = File::open(path).map_err(|error| format!("could not read {name}: {error}"))?;
    let encoded_name =
        percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC).to_string();
    let url = format!("{base}/api/v1/books/{hash}");
    let request = ureq::put(&url)
        .timeout(BOOK_TIMEOUT)
        .set("Authorization", &format!("Bearer {token}"))
        .set("X-Book-Name", &encoded_name)
        .set("X-Book-Format", format)
        .set("Content-Type", "application/octet-stream");
    match request.send(file) {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(code, response)) => Err(read_api_error(code, response)),
        Err(ureq::Error::Transport(error)) => Err(format!("Could not upload {name}: {error}")),
    }
}

struct DownloadedBook {
    path: PathBuf,
    size: u64,
}

fn download_book(
    base: &str,
    token: &str,
    entry: &RemoteBook,
    books_dir: &Path,
) -> Result<DownloadedBook, String> {
    let display = safe_book_file_name(&entry.name, &entry.hash, &entry.format);
    let response = match ureq::get(&format!("{base}/api/v1/books/{}", entry.hash))
        .timeout(BOOK_TIMEOUT)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => return Err(read_api_error(code, response)),
        Err(ureq::Error::Transport(error)) => {
            return Err(format!("Could not download {display}: {error}"));
        }
    };
    let folder = books_dir.join(Uuid::new_v4().to_string());
    fs::create_dir_all(&folder)
        .map_err(|error| format!("could not create books folder: {error}"))?;
    let final_path = folder.join(&display);
    let temp_path = folder.join(format!(".{display}.part"));
    match stream_download(response, &temp_path, &final_path, &entry.hash, &display) {
        Ok(size) => Ok(DownloadedBook {
            path: final_path,
            size,
        }),
        Err(error) => {
            let _ = fs::remove_file(&temp_path);
            let _ = fs::remove_dir(&folder);
            Err(error)
        }
    }
}

fn stream_download(
    response: ureq::Response,
    temp_path: &Path,
    final_path: &Path,
    hash: &str,
    display: &str,
) -> Result<u64, String> {
    let mut file =
        File::create(temp_path).map_err(|error| format!("could not save {display}: {error}"))?;
    let mut reader = response.into_reader();
    let mut hasher = blake3::Hasher::new();
    let mut size: u64 = 0;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("download of {display} interrupted: {error}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|error| format!("could not save {display}: {error}"))?;
        size += read as u64;
    }
    file.flush()
        .map_err(|error| format!("could not save {display}: {error}"))?;
    drop(file);
    if hasher.finalize().to_hex().as_str() != hash {
        return Err(format!(
            "Downloaded {display} failed its checksum; try syncing again"
        ));
    }
    fs::rename(temp_path, final_path)
        .map_err(|error| format!("could not store {display}: {error}"))?;
    Ok(size)
}

fn safe_book_file_name(name: &str, hash: &str, format: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ' ') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.').trim();
    if !trimmed.is_empty() && trimmed.len() <= 200 {
        trimmed.to_string()
    } else {
        let extension = match format {
            "epub" => "epub",
            "pdf" => "pdf",
            "markdown" => "md",
            _ => "txt",
        };
        format!("{}.{extension}", &hash[..12.min(hash.len())])
    }
}

fn delete_remote_book(base: &str, token: &str, hash: &str) -> Result<(), String> {
    match ureq::delete(&format!("{base}/api/v1/books/{hash}"))
        .timeout(SYNC_TIMEOUT)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
    {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(404, _)) => Ok(()),
        Err(ureq::Error::Status(code, response)) => Err(read_api_error(code, response)),
        Err(ureq::Error::Transport(error)) => Err(format!("Could not reach sync server: {error}")),
    }
}

fn info(store: &mut LibraryStore) -> Result<SyncInfo, String> {
    let state = store
        .sync_state()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    let pending = store
        .pending_sync_count()
        .map_err(|error| error.to_string())?;
    Ok(SyncInfo {
        configured: !state.server_url.is_empty() && !state.token.is_empty(),
        server_url: state.server_url,
        username: state.username,
        last_sync_at: state.last_sync_at,
        pending,
    })
}

fn read_api_error(code: u16, response: ureq::Response) -> String {
    response
        .into_json::<ApiError>()
        .ok()
        .map(|error| error.error)
        .filter(|message| !message.is_empty())
        .unwrap_or_else(|| format!("Sync server returned HTTP {code}"))
}

fn get_json<T: DeserializeOwned>(url: &str, token: &str) -> Result<T, String> {
    let response = ureq::get(url)
        .timeout(SYNC_TIMEOUT)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Accept", "application/json")
        .call();
    match response {
        Ok(response) => response
            .into_json::<T>()
            .map_err(|error| format!("Invalid response from sync server: {error}")),
        Err(ureq::Error::Status(code, response)) => Err(read_api_error(code, response)),
        Err(ureq::Error::Transport(error)) => Err(format!("Could not reach sync server: {error}")),
    }
}

fn post_json<B: Serialize, T: DeserializeOwned>(
    url: &str,
    token: Option<&str>,
    body: &B,
) -> Result<T, String> {
    let mut request = ureq::post(url)
        .timeout(SYNC_TIMEOUT)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json");
    if let Some(token) = token {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    match request.send_json(body) {
        Ok(response) => response
            .into_json::<T>()
            .map_err(|error| format!("Invalid response from sync server: {error}")),
        Err(ureq::Error::Status(code, response)) => Err(read_api_error(code, response)),
        Err(ureq::Error::Transport(error)) => Err(format!("Could not reach sync server: {error}")),
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{normalize_server_url, safe_book_file_name};

    #[test]
    fn normalises_and_validates_server_urls() {
        assert_eq!(
            normalize_server_url("  http://192.168.1.5:8787/ ").unwrap(),
            "http://192.168.1.5:8787"
        );
        assert_eq!(
            normalize_server_url("https://sync.example.com///").unwrap(),
            "https://sync.example.com"
        );
        assert!(normalize_server_url("").is_err());
        assert!(normalize_server_url("192.168.1.5:8787").is_err());
        assert!(normalize_server_url("ftp://host").is_err());
        assert!(normalize_server_url("http://bad host").is_err());
    }

    #[test]
    fn sanitises_downloaded_book_names() {
        assert_eq!(
            safe_book_file_name("My Book.epub", "abc", "epub"),
            "My Book.epub"
        );
        assert_eq!(
            safe_book_file_name("../../etc/passwd", "abcdef0123456789", "txt"),
            "passwd"
        );
        assert_eq!(
            safe_book_file_name("", "abcdef0123456789", "pdf"),
            "abcdef012345.pdf"
        );
        assert_eq!(
            safe_book_file_name("..", "abcdef0123456789", "markdown"),
            "abcdef012345.md"
        );
    }
}
