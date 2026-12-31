use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::store::{LibraryStore, SyncAnnotationRow, SyncProgressRow};

const SYNC_TIMEOUT: Duration = Duration::from_secs(10);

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
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncResponse {
    cursor: i64,
    #[serde(default)]
    progress: Vec<SyncProgressRow>,
    #[serde(default)]
    annotations: Vec<SyncAnnotationRow>,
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

pub fn sync_now(db_path: &Path) -> Result<SyncSummary, String> {
    let mut store = LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    let state = store
        .sync_state()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    if state.server_url.is_empty() || state.token.is_empty() {
        return Err("Sync is not set up yet".to_string());
    }
    let push_progress = store.dirty_progress().map_err(|error| error.to_string())?;
    let push_annotations = store
        .dirty_annotations()
        .map_err(|error| error.to_string())?;
    let pushed = push_progress.len() + push_annotations.len();
    let request = SyncRequest {
        cursor: state.cursor,
        progress: push_progress.clone(),
        annotations: push_annotations.clone(),
    };
    let response: SyncResponse = post_json(
        &format!("{}/api/v1/sync", state.server_url.trim_end_matches('/')),
        Some(&state.token),
        &request,
    )?;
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
    let pulled = response
        .progress
        .iter()
        .filter(|row| !pushed_progress_keys.contains(&(row.hash.as_str(), row.updated_at)))
        .count()
        + response
            .annotations
            .iter()
            .filter(|row| !pushed_annotation_keys.contains(&(row.id.as_str(), row.updated_at)))
            .count();
    let now = now_unix();
    store
        .apply_sync(
            &push_progress,
            &push_annotations,
            &response.progress,
            &response.annotations,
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
    })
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

fn post_json<B: Serialize, T: serde::de::DeserializeOwned>(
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
        Err(ureq::Error::Status(code, response)) => {
            let message = response
                .into_json::<ApiError>()
                .ok()
                .map(|error| error.error)
                .filter(|message| !message.is_empty())
                .unwrap_or_else(|| format!("Sync server returned HTTP {code}"));
            Err(message)
        }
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
    use super::normalize_server_url;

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
}
