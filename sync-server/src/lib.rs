//! Spectacles sync server.
//!
//! A small HTTP API for syncing reading progress, highlights and notes between a
//! user's devices. Local-first: clients keep their own SQLite database and use
//! this server as an optional meeting point. Data is strictly scoped to the
//! authenticated account.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use argon2::password_hash::SaltString;
use argon2::password_hash::rand_core::OsRng;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{
    ConnectInfo, DefaultBodyLimit, Path as AxumPath, Request as AxumRequest, State,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http_body_util::BodyExt;
use percent_encoding::percent_decode_str;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio_util::io::ReaderStream;

pub const DEFAULT_PORT: u16 = 8787;
const SESSION_TTL_SECS: i64 = 30 * 24 * 3600;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_SYNC_ROWS: usize = 5_000;
const MAX_LOCATOR_BYTES: usize = 10_000;
const MAX_QUOTE_BYTES: usize = 4_000;
const MAX_NOTE_BYTES: usize = 20_000;
const MAX_LABEL_BYTES: usize = 500;
const MAX_COLLECTION_NAME_CHARS: usize = 200;
const MAX_BOOK_BYTES: u64 = 512 * 1024 * 1024;
const MAX_BOOK_NAME_BYTES: usize = 240;
const AUTH_WINDOW: Duration = Duration::from_secs(300);
const AUTH_LIMIT: usize = 60;

#[derive(Debug, Clone)]
pub struct Config {
    pub db_path: PathBuf,
    pub host: String,
    pub port: u16,
}

impl Config {
    pub fn new(db_path: impl Into<PathBuf>) -> Self {
        Self {
            db_path: db_path.into(),
            host: "127.0.0.1".to_string(),
            port: DEFAULT_PORT,
        }
    }
}

/// A running server. The accept loop lives in its own thread/runtime; the
/// process owns its lifetime.
pub struct RunningServer {
    pub addr: SocketAddr,
}

#[derive(Clone)]
struct AppState {
    db_path: Arc<PathBuf>,
    books_dir: Arc<PathBuf>,
    auth_attempts: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct AuthRequest {
    username: String,
    password: String,
}

#[derive(Debug, Serialize)]
struct AuthResponse {
    token: String,
    username: String,
}

#[derive(Debug, Serialize)]
struct MeResponse {
    username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgressRow {
    pub hash: String,
    pub locator: String,
    pub percent: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncCollectionBookRow {
    pub collection_id: String,
    pub hash: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncRequest {
    #[serde(default)]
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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncResponseBody {
    cursor: i64,
    progress: Vec<SyncProgressRow>,
    annotations: Vec<SyncAnnotationRow>,
    bookmarks: Vec<SyncBookmarkRow>,
    collections: Vec<SyncCollectionRow>,
    collection_books: Vec<SyncCollectionBookRow>,
}

/// Bind and start serving. Returns once the listener is ready.
pub fn start(config: Config) -> Result<RunningServer, String> {
    init_db(&config.db_path)?;
    let books_dir = config
        .db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("books");
    std::fs::create_dir_all(&books_dir)
        .map_err(|error| format!("could not create books folder: {error}"))?;
    let state = AppState {
        db_path: Arc::new(config.db_path.clone()),
        books_dir: Arc::new(books_dir),
        auth_attempts: Arc::new(Mutex::new(HashMap::new())),
    };
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<SocketAddr, String>>();
    let host = config.host.clone();
    let port = config.port;
    std::thread::Builder::new()
        .name("spectacles-sync".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = ready_tx.send(Err(format!("could not start async runtime: {error}")));
                    return;
                }
            };
            runtime.block_on(async move {
                let listener = match TcpListener::bind((host.as_str(), port)).await {
                    Ok(listener) => listener,
                    Err(error) => {
                        let _ =
                            ready_tx.send(Err(format!("could not bind {host}:{port}: {error}")));
                        return;
                    }
                };
                let addr = match listener.local_addr() {
                    Ok(addr) => addr,
                    Err(error) => {
                        let _ = ready_tx
                            .send(Err(format!("could not determine listen address: {error}")));
                        return;
                    }
                };
                if ready_tx.send(Ok(addr)).is_err() {
                    return;
                }
                let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
                if let Err(error) = axum::serve(listener, app).await {
                    eprintln!("sync server stopped: {error}");
                }
            });
        })
        .map_err(|error| format!("could not spawn server thread: {error}"))?;
    let addr = ready_rx
        .recv()
        .map_err(|_| "server thread stopped before it was ready".to_string())??;
    Ok(RunningServer { addr })
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/v1/register", post(handle_register))
        .route("/api/v1/login", post(handle_login))
        .route("/api/v1/logout", post(handle_logout))
        .route("/api/v1/me", get(handle_me))
        .route("/api/v1/sync", post(handle_sync))
        .route("/api/v1/books", get(handle_books_list))
        .route(
            "/api/v1/books/{hash}",
            get(handle_book_download)
                .put(handle_book_upload)
                .delete(handle_book_delete),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn(log_request))
        .with_state(state)
}

/// One stderr line per request (method, path, status) — never bodies, tokens or passwords.
async fn log_request(request: AxumRequest, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let response = next.run(request).await;
    eprintln!("[sync] {method} {path} -> {}", response.status().as_u16());
    response
}

async fn health() -> Response {
    json_response(StatusCode::OK, &serde_json::json!({ "status": "ok" }))
}

async fn handle_register(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Response {
    let Some(auth) = parse_json::<AuthRequest>(&body) else {
        return api_error(StatusCode::BAD_REQUEST, "invalid JSON body");
    };
    if let Some(response) = check_rate_limit(&state, addr, "register") {
        return response;
    }
    let username = auth.username.trim().to_string();
    if let Err(message) = validate_username(&username) {
        return api_error(StatusCode::BAD_REQUEST, message);
    }
    if let Err(message) = validate_password(&auth.password) {
        return api_error(StatusCode::BAD_REQUEST, message);
    }
    let hash = match hash_password(&auth.password) {
        Ok(hash) => hash,
        Err(message) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, message),
    };
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let existing: Option<i64> = match conn
        .query_row(
            "SELECT id FROM users WHERE username = ?1",
            params![username],
            |row| row.get(0),
        )
        .optional()
    {
        Ok(existing) => existing,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    if existing.is_some() {
        return api_error(StatusCode::CONFLICT, "username is already taken");
    }
    let now = now_unix();
    if let Err(error) = conn.execute(
        "INSERT INTO users (username, password_hash, created_at) VALUES (?1, ?2, ?3)",
        params![username, hash, now],
    ) {
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
            return api_error(StatusCode::CONFLICT, "username is already taken");
        }
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("database error: {error}"),
        );
    }
    let user_id = conn.last_insert_rowid();
    let token = match create_session(&conn, user_id, now) {
        Ok(token) => token,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    json_response(StatusCode::OK, &AuthResponse { token, username })
}

async fn handle_login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Response {
    let Some(auth) = parse_json::<AuthRequest>(&body) else {
        return api_error(StatusCode::BAD_REQUEST, "invalid JSON body");
    };
    if let Some(response) = check_rate_limit(&state, addr, "login") {
        return response;
    }
    let username = auth.username.trim().to_string();
    if username.is_empty() || auth.password.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "username and password are required",
        );
    }
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let row: Option<(i64, String, String)> = match conn
        .query_row(
            "SELECT id, username, password_hash FROM users WHERE username = ?1",
            params![username],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
    {
        Ok(row) => row,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let Some((user_id, stored_username, password_hash)) = row else {
        verify_password(&auth.password, dummy_hash());
        return api_error(StatusCode::UNAUTHORIZED, "invalid username or password");
    };
    if !verify_password(&auth.password, &password_hash) {
        return api_error(StatusCode::UNAUTHORIZED, "invalid username or password");
    }
    let now = now_unix();
    let token = match create_session(&conn, user_id, now) {
        Ok(token) => token,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    json_response(
        StatusCode::OK,
        &AuthResponse {
            token,
            username: stored_username,
        },
    )
}

async fn handle_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token) = bearer_token(&headers) else {
        return api_error(StatusCode::UNAUTHORIZED, "authentication required");
    };
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let _ = conn.execute(
        "DELETE FROM sessions WHERE token_hash = ?1",
        params![hash_token(&token)],
    );
    json_response(StatusCode::OK, &serde_json::json!({ "ok": true }))
}

async fn handle_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    match authenticate(&conn, &headers) {
        Ok((_, username)) => json_response(StatusCode::OK, &MeResponse { username }),
        Err(response) => response,
    }
}

async fn handle_sync(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let (user_id, _) = match authenticate(&conn, &headers) {
        Ok(user) => user,
        Err(response) => return response,
    };
    let Some(body) = parse_json::<SyncRequest>(&body) else {
        return api_error(StatusCode::BAD_REQUEST, "invalid JSON body");
    };
    if body.cursor < 0 {
        return api_error(StatusCode::BAD_REQUEST, "cursor must not be negative");
    }
    let total_rows = body.progress.len()
        + body.annotations.len()
        + body.bookmarks.len()
        + body.collections.len()
        + body.collection_books.len();
    if total_rows > MAX_SYNC_ROWS {
        return api_error(StatusCode::BAD_REQUEST, "too many rows in one sync request");
    }
    for row in &body.progress {
        if let Err(message) = validate_progress_row(row) {
            return api_error(StatusCode::BAD_REQUEST, message);
        }
    }
    for row in &body.annotations {
        if let Err(message) = validate_annotation_row(row) {
            return api_error(StatusCode::BAD_REQUEST, message);
        }
    }
    for row in &body.bookmarks {
        if let Err(message) = validate_bookmark_row(row) {
            return api_error(StatusCode::BAD_REQUEST, message);
        }
    }
    for row in &body.collections {
        if let Err(message) = validate_collection_row(row) {
            return api_error(StatusCode::BAD_REQUEST, message);
        }
    }
    for row in &body.collection_books {
        if let Err(message) = validate_collection_book_row(row) {
            return api_error(StatusCode::BAD_REQUEST, message);
        }
    }
    match apply_sync(&conn, user_id, &body) {
        Ok(response) => json_response(StatusCode::OK, &response),
        Err(error) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("database error: {error}"),
        ),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BookEntry {
    hash: String,
    name: String,
    format: String,
    size: u64,
    deleted_at: Option<i64>,
}

async fn handle_books_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let (user_id, _) = match authenticate(&conn, &headers) {
        Ok(user) => user,
        Err(response) => return response,
    };
    let mut statement = match conn.prepare(
        "SELECT hash, name, format, size, deleted_at FROM books
         WHERE user_id = ?1 ORDER BY hash ASC",
    ) {
        Ok(statement) => statement,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let rows = match statement.query_map(params![user_id], |row| {
        Ok(BookEntry {
            hash: row.get(0)?,
            name: row.get(1)?,
            format: row.get(2)?,
            size: row.get::<_, i64>(3)? as u64,
            deleted_at: row.get(4)?,
        })
    }) {
        Ok(rows) => rows,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let mut books = Vec::new();
    for row in rows {
        match row {
            Ok(book) => books.push(book),
            Err(error) => {
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("database error: {error}"),
                );
            }
        }
    }
    json_response(StatusCode::OK, &serde_json::json!({ "books": books }))
}

async fn handle_book_upload(
    State(state): State<AppState>,
    AxumPath(hash): AxumPath<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if !is_valid_hash(&hash) {
        return api_error(StatusCode::BAD_REQUEST, "invalid book hash");
    }
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let (user_id, _) = match authenticate(&conn, &headers) {
        Ok(user) => user,
        Err(response) => return response,
    };
    let format = header_str(&headers, "x-book-format")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(format.as_str(), "epub" | "pdf" | "markdown" | "txt") {
        return api_error(StatusCode::BAD_REQUEST, "invalid book format");
    }
    let name = match percent_decode_str(header_str(&headers, "x-book-name").unwrap_or_default())
        .decode_utf8()
    {
        Ok(name) => name.trim().to_string(),
        Err(_) => return api_error(StatusCode::BAD_REQUEST, "invalid book name"),
    };
    if name.is_empty() || name.len() > MAX_BOOK_NAME_BYTES || name.contains(['/', '\\', '\0']) {
        return api_error(StatusCode::BAD_REQUEST, "invalid book name");
    }
    let dir = state.books_dir.join(user_id.to_string());
    if let Err(error) = tokio::fs::create_dir_all(&dir).await {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not create book folder: {error}"),
        );
    }
    let temp_path = dir.join(format!("{hash}.part-{}", now_unix()));
    let final_path = dir.join(&hash);
    let mut file = match tokio::fs::File::create(&temp_path).await {
        Ok(file) => file,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not create upload file: {error}"),
            );
        }
    };
    let mut hasher = blake3::Hasher::new();
    let mut size: u64 = 0;
    let mut body = body;
    while let Some(frame) = body.frame().await {
        let frame = match frame {
            Ok(frame) => frame,
            Err(error) => {
                let _ = tokio::fs::remove_file(&temp_path).await;
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!("upload interrupted: {error}"),
                );
            }
        };
        if let Ok(data) = frame.into_data() {
            size += data.len() as u64;
            if size > MAX_BOOK_BYTES {
                let _ = tokio::fs::remove_file(&temp_path).await;
                return api_error(StatusCode::PAYLOAD_TOO_LARGE, "book is too large");
            }
            hasher.update(&data);
            if let Err(error) = file.write_all(&data).await {
                let _ = tokio::fs::remove_file(&temp_path).await;
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not save upload: {error}"),
                );
            }
        }
    }
    if let Err(error) = file.flush().await {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not save upload: {error}"),
        );
    }
    drop(file);
    if hasher.finalize().to_hex().as_str() != hash {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return api_error(
            StatusCode::BAD_REQUEST,
            "uploaded content does not match its hash",
        );
    }
    if let Err(error) = tokio::fs::rename(&temp_path, &final_path).await {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not store upload: {error}"),
        );
    }
    if let Err(error) = conn.execute(
        "INSERT INTO books (user_id, hash, name, format, size, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, NULL)
         ON CONFLICT(user_id, hash) DO UPDATE SET
             name = excluded.name,
             format = excluded.format,
             size = excluded.size,
             deleted_at = NULL",
        params![user_id, hash, name, format, size as i64],
    ) {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("database error: {error}"),
        );
    }
    json_response(
        StatusCode::OK,
        &serde_json::json!({ "ok": true, "hash": hash }),
    )
}

async fn handle_book_download(
    State(state): State<AppState>,
    AxumPath(hash): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    if !is_valid_hash(&hash) {
        return api_error(StatusCode::BAD_REQUEST, "invalid book hash");
    }
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let (user_id, _) = match authenticate(&conn, &headers) {
        Ok(user) => user,
        Err(response) => return response,
    };
    let size: Option<i64> = match conn
        .query_row(
            "SELECT size FROM books WHERE user_id = ?1 AND hash = ?2 AND deleted_at IS NULL",
            params![user_id, hash],
            |row| row.get(0),
        )
        .optional()
    {
        Ok(size) => size,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let Some(size) = size else {
        return api_error(StatusCode::NOT_FOUND, "book not found");
    };
    let path = state.books_dir.join(user_id.to_string()).join(&hash);
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(_) => return api_error(StatusCode::NOT_FOUND, "book file is missing on the server"),
    };
    let body = Body::from_stream(ReaderStream::new(file));
    let mut response = Response::new(body);
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Ok(value) = HeaderValue::from_str(&size.max(0).to_string()) {
        response.headers_mut().insert(header::CONTENT_LENGTH, value);
    }
    response
}

async fn handle_book_delete(
    State(state): State<AppState>,
    AxumPath(hash): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    if !is_valid_hash(&hash) {
        return api_error(StatusCode::BAD_REQUEST, "invalid book hash");
    }
    let conn = match open_db(&state.db_path) {
        Ok(conn) => conn,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let (user_id, _) = match authenticate(&conn, &headers) {
        Ok(user) => user,
        Err(response) => return response,
    };
    let _ = tokio::fs::remove_file(state.books_dir.join(user_id.to_string()).join(&hash)).await;
    let existing: Option<i64> = match conn
        .query_row(
            "SELECT 1 FROM books WHERE user_id = ?1 AND hash = ?2",
            params![user_id, hash],
            |row| row.get(0),
        )
        .optional()
    {
        Ok(existing) => existing,
        Err(error) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database error: {error}"),
            );
        }
    };
    let now = now_unix_ms();
    let result = if existing.is_some() {
        conn.execute(
            "UPDATE books SET deleted_at = ?1 WHERE user_id = ?2 AND hash = ?3",
            params![now, user_id, hash],
        )
    } else {
        conn.execute(
            "INSERT INTO books (user_id, hash, name, format, size, deleted_at)
             VALUES (?1, ?2, '', '', 0, ?3)",
            params![user_id, hash, now],
        )
    };
    if let Err(error) = result {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("database error: {error}"),
        );
    }
    json_response(StatusCode::OK, &serde_json::json!({ "ok": true }))
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn is_valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn apply_sync(
    conn: &Connection,
    user_id: i64,
    body: &SyncRequest,
) -> Result<SyncResponseBody, rusqlite::Error> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT OR IGNORE INTO user_sync (user_id, next_seq) VALUES (?1, 1)",
        params![user_id],
    )?;
    let mut next_seq: i64 = tx.query_row(
        "SELECT next_seq FROM user_sync WHERE user_id = ?1",
        params![user_id],
        |row| row.get(0),
    )?;

    let mut rejected_progress: Vec<String> = Vec::new();
    let mut rejected_annotations: Vec<String> = Vec::new();
    let mut rejected_bookmarks: Vec<String> = Vec::new();
    let mut rejected_collections: Vec<String> = Vec::new();
    let mut rejected_collection_books: Vec<(String, String)> = Vec::new();

    for row in &body.progress {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM progress WHERE user_id = ?1 AND hash = ?2",
                params![user_id, row.hash],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_none_or(|updated_at| row.updated_at > updated_at) {
            tx.execute(
                "INSERT INTO progress (user_id, hash, locator, percent, updated_at, server_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(user_id, hash) DO UPDATE SET
                     locator = excluded.locator,
                     percent = excluded.percent,
                     updated_at = excluded.updated_at,
                     server_seq = excluded.server_seq",
                params![
                    user_id,
                    row.hash,
                    row.locator,
                    row.percent.clamp(0.0, 1.0),
                    row.updated_at,
                    next_seq
                ],
            )?;
            next_seq += 1;
        } else {
            rejected_progress.push(row.hash.clone());
        }
    }

    for row in &body.annotations {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM annotations WHERE user_id = ?1 AND id = ?2",
                params![user_id, row.id],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_none_or(|updated_at| row.updated_at > updated_at) {
            tx.execute(
                "INSERT INTO annotations
                     (user_id, id, hash, locator, quote, note, created_at, updated_at, deleted_at, server_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(user_id, id) DO UPDATE SET
                     hash = excluded.hash,
                     locator = excluded.locator,
                     quote = excluded.quote,
                     note = excluded.note,
                     created_at = excluded.created_at,
                     updated_at = excluded.updated_at,
                     deleted_at = excluded.deleted_at,
                     server_seq = excluded.server_seq",
                params![
                    user_id,
                    row.id,
                    row.hash,
                    row.locator,
                    row.quote,
                    row.note,
                    row.created_at,
                    row.updated_at,
                    row.deleted_at,
                    next_seq
                ],
            )?;
            next_seq += 1;
        } else {
            rejected_annotations.push(row.id.clone());
        }
    }

    for row in &body.bookmarks {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM bookmarks WHERE user_id = ?1 AND id = ?2",
                params![user_id, row.id],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_none_or(|updated_at| row.updated_at > updated_at) {
            tx.execute(
                "INSERT INTO bookmarks
                     (user_id, id, hash, locator, label, created_at, updated_at, deleted_at, server_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(user_id, id) DO UPDATE SET
                     hash = excluded.hash,
                     locator = excluded.locator,
                     label = excluded.label,
                     created_at = excluded.created_at,
                     updated_at = excluded.updated_at,
                     deleted_at = excluded.deleted_at,
                     server_seq = excluded.server_seq",
                params![
                    user_id,
                    row.id,
                    row.hash,
                    row.locator,
                    row.label,
                    row.created_at,
                    row.updated_at,
                    row.deleted_at,
                    next_seq
                ],
            )?;
            next_seq += 1;
        } else {
            rejected_bookmarks.push(row.id.clone());
        }
    }

    for row in &body.collections {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM collections WHERE user_id = ?1 AND id = ?2",
                params![user_id, row.id],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_none_or(|updated_at| row.updated_at > updated_at) {
            tx.execute(
                "INSERT INTO collections
                     (user_id, id, name, parent_id, created_at, updated_at, deleted_at, server_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(user_id, id) DO UPDATE SET
                     name = excluded.name,
                     parent_id = excluded.parent_id,
                     created_at = excluded.created_at,
                     updated_at = excluded.updated_at,
                     deleted_at = excluded.deleted_at,
                     server_seq = excluded.server_seq",
                params![
                    user_id,
                    row.id,
                    row.name,
                    row.parent_id,
                    row.created_at,
                    row.updated_at,
                    row.deleted_at,
                    next_seq
                ],
            )?;
            next_seq += 1;
        } else {
            rejected_collections.push(row.id.clone());
        }
    }

    for row in &body.collection_books {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM collection_books
                 WHERE user_id = ?1 AND collection_id = ?2 AND hash = ?3",
                params![user_id, row.collection_id, row.hash],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_none_or(|updated_at| row.updated_at > updated_at) {
            tx.execute(
                "INSERT INTO collection_books
                     (user_id, collection_id, hash, created_at, updated_at, deleted_at, server_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(user_id, collection_id, hash) DO UPDATE SET
                     created_at = excluded.created_at,
                     updated_at = excluded.updated_at,
                     deleted_at = excluded.deleted_at,
                     server_seq = excluded.server_seq",
                params![
                    user_id,
                    row.collection_id,
                    row.hash,
                    row.created_at,
                    row.updated_at,
                    row.deleted_at,
                    next_seq
                ],
            )?;
            next_seq += 1;
        } else {
            rejected_collection_books.push((row.collection_id.clone(), row.hash.clone()));
        }
    }

    tx.execute(
        "UPDATE user_sync SET next_seq = ?1 WHERE user_id = ?2",
        params![next_seq, user_id],
    )?;

    let last_seq = next_seq - 1;
    // A cursor beyond the server's history means the server was reset: re-send everything.
    let since = if body.cursor > last_seq {
        0
    } else {
        body.cursor.max(0)
    };

    let mut progress = {
        let mut statement = tx.prepare(
            "SELECT hash, locator, percent, updated_at FROM progress
             WHERE user_id = ?1 AND server_seq > ?2 ORDER BY server_seq ASC",
        )?;
        let rows = statement.query_map(params![user_id, since], |row| {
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
        out
    };

    let mut annotations = {
        let mut statement = tx.prepare(
            "SELECT id, hash, locator, quote, note, created_at, updated_at, deleted_at
             FROM annotations WHERE user_id = ?1 AND server_seq > ?2 ORDER BY server_seq ASC",
        )?;
        let rows = statement.query_map(params![user_id, since], |row| {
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
        out
    };

    let mut bookmarks = {
        let mut statement = tx.prepare(
            "SELECT id, hash, locator, label, created_at, updated_at, deleted_at
             FROM bookmarks WHERE user_id = ?1 AND server_seq > ?2 ORDER BY server_seq ASC",
        )?;
        let rows = statement.query_map(params![user_id, since], |row| {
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
        out
    };

    let mut collections = {
        let mut statement = tx.prepare(
            "SELECT id, name, parent_id, created_at, updated_at, deleted_at
             FROM collections WHERE user_id = ?1 AND server_seq > ?2 ORDER BY server_seq ASC",
        )?;
        let rows = statement.query_map(params![user_id, since], |row| {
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
        out
    };

    let mut collection_books = {
        let mut statement = tx.prepare(
            "SELECT collection_id, hash, created_at, updated_at, deleted_at
             FROM collection_books WHERE user_id = ?1 AND server_seq > ?2 ORDER BY server_seq ASC",
        )?;
        let rows = statement.query_map(params![user_id, since], |row| {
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
        out
    };

    // A rejected push means the stored row is newer or equal: echo it back so the
    // pushing device can settle on the authoritative value and clear its dirty flag.
    for hash in rejected_progress {
        if progress.iter().any(|row| row.hash == hash) {
            continue;
        }
        progress.push(tx.query_row(
            "SELECT hash, locator, percent, updated_at FROM progress
             WHERE user_id = ?1 AND hash = ?2",
            params![user_id, hash],
            |row| {
                Ok(SyncProgressRow {
                    hash: row.get(0)?,
                    locator: row.get(1)?,
                    percent: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            },
        )?);
    }
    for id in rejected_annotations {
        if annotations.iter().any(|row| row.id == id) {
            continue;
        }
        annotations.push(tx.query_row(
            "SELECT id, hash, locator, quote, note, created_at, updated_at, deleted_at
             FROM annotations WHERE user_id = ?1 AND id = ?2",
            params![user_id, id],
            |row| {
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
            },
        )?);
    }
    for id in rejected_bookmarks {
        if bookmarks.iter().any(|row| row.id == id) {
            continue;
        }
        bookmarks.push(tx.query_row(
            "SELECT id, hash, locator, label, created_at, updated_at, deleted_at
             FROM bookmarks WHERE user_id = ?1 AND id = ?2",
            params![user_id, id],
            |row| {
                Ok(SyncBookmarkRow {
                    id: row.get(0)?,
                    hash: row.get(1)?,
                    locator: row.get(2)?,
                    label: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                    deleted_at: row.get(6)?,
                })
            },
        )?);
    }
    for id in rejected_collections {
        if collections.iter().any(|row| row.id == id) {
            continue;
        }
        collections.push(tx.query_row(
            "SELECT id, name, parent_id, created_at, updated_at, deleted_at
             FROM collections WHERE user_id = ?1 AND id = ?2",
            params![user_id, id],
            |row| {
                Ok(SyncCollectionRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    parent_id: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                    deleted_at: row.get(5)?,
                })
            },
        )?);
    }
    for (collection_id, hash) in rejected_collection_books {
        if collection_books
            .iter()
            .any(|row| row.collection_id == collection_id && row.hash == hash)
        {
            continue;
        }
        collection_books.push(tx.query_row(
            "SELECT collection_id, hash, created_at, updated_at, deleted_at
             FROM collection_books WHERE user_id = ?1 AND collection_id = ?2 AND hash = ?3",
            params![user_id, collection_id, hash],
            |row| {
                Ok(SyncCollectionBookRow {
                    collection_id: row.get(0)?,
                    hash: row.get(1)?,
                    created_at: row.get(2)?,
                    updated_at: row.get(3)?,
                    deleted_at: row.get(4)?,
                })
            },
        )?);
    }

    tx.commit()?;
    Ok(SyncResponseBody {
        cursor: last_seq,
        progress,
        annotations,
        bookmarks,
        collections,
        collection_books,
    })
}

fn authenticate(conn: &Connection, headers: &HeaderMap) -> Result<(i64, String), Response> {
    let Some(token) = bearer_token(headers) else {
        return Err(api_error(
            StatusCode::UNAUTHORIZED,
            "authentication required",
        ));
    };
    let now = now_unix();
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT users.id, users.username
             FROM sessions JOIN users ON users.id = sessions.user_id
             WHERE sessions.token_hash = ?1 AND sessions.expires_at > ?2",
            params![hash_token(&token), now],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "database error"))?;
    row.ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "session expired or invalid"))
}

fn create_session(conn: &Connection, user_id: i64, now: i64) -> Result<String, rusqlite::Error> {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let token = hex::encode(bytes);
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![hash_token(&token), user_id, now, now + SESSION_TTL_SECS],
    )?;
    Ok(token)
}

fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| format!("could not hash password: {error}"))
}

fn verify_password(password: &str, stored: &str) -> bool {
    PasswordHash::new(stored)
        .map(|hash| {
            Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok()
        })
        .unwrap_or(false)
}

// A real Argon2 hash computed once, so failed lookups cost roughly as much as a wrong password.
fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| hash_password("spectacles-dummy-password").unwrap_or_default())
}

fn validate_username(username: &str) -> Result<(), &'static str> {
    if !(3..=32).contains(&username.len()) {
        return Err("username must be 3 to 32 characters");
    }
    if !username
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        return Err("username may only contain letters, numbers, '.', '_' and '-'");
    }
    Ok(())
}

fn validate_password(password: &str) -> Result<(), &'static str> {
    if !(8..=128).contains(&password.len()) {
        return Err("password must be 8 to 128 characters");
    }
    Ok(())
}

fn validate_progress_row(row: &SyncProgressRow) -> Result<(), &'static str> {
    if row.hash.is_empty() || row.hash.len() > 128 {
        return Err("invalid book hash");
    }
    if row.locator.len() > MAX_LOCATOR_BYTES {
        return Err("locator is too long");
    }
    if !row.percent.is_finite() {
        return Err("percent must be a finite number");
    }
    if row.updated_at < 0 {
        return Err("updated_at must not be negative");
    }
    Ok(())
}

fn validate_annotation_row(row: &SyncAnnotationRow) -> Result<(), &'static str> {
    if row.id.is_empty() || row.id.len() > 64 {
        return Err("invalid annotation id");
    }
    if row.hash.is_empty() || row.hash.len() > 128 {
        return Err("invalid book hash");
    }
    if row.locator.is_empty() || row.locator.len() > MAX_LOCATOR_BYTES {
        return Err("invalid annotation locator");
    }
    if row.quote.len() > MAX_QUOTE_BYTES {
        return Err("annotation quote is too long");
    }
    if row.note.len() > MAX_NOTE_BYTES {
        return Err("annotation note is too long");
    }
    if row.created_at < 0 || row.updated_at < 0 || row.deleted_at.is_some_and(|v| v < 0) {
        return Err("timestamps must not be negative");
    }
    Ok(())
}

fn validate_bookmark_row(row: &SyncBookmarkRow) -> Result<(), &'static str> {
    if row.id.is_empty() || row.id.len() > 64 {
        return Err("invalid bookmark id");
    }
    if row.hash.is_empty() || row.hash.len() > 128 {
        return Err("invalid book hash");
    }
    if row.locator.is_empty() || row.locator.len() > MAX_LOCATOR_BYTES {
        return Err("invalid bookmark locator");
    }
    if row.label.len() > MAX_LABEL_BYTES {
        return Err("bookmark label is too long");
    }
    if row.created_at < 0 || row.updated_at < 0 || row.deleted_at.is_some_and(|v| v < 0) {
        return Err("timestamps must not be negative");
    }
    Ok(())
}

fn validate_collection_row(row: &SyncCollectionRow) -> Result<(), &'static str> {
    if row.id.is_empty() || row.id.len() > 64 {
        return Err("invalid collection id");
    }
    let name = row.name.trim();
    if name.is_empty() {
        return Err("invalid collection name");
    }
    if name.chars().count() > MAX_COLLECTION_NAME_CHARS {
        return Err("collection name is too long");
    }
    if row
        .parent_id
        .as_deref()
        .is_some_and(|parent| parent.is_empty() || parent.len() > 64 || parent == row.id.as_str())
    {
        return Err("invalid parent collection id");
    }
    if row.created_at < 0 || row.updated_at < 0 || row.deleted_at.is_some_and(|v| v < 0) {
        return Err("timestamps must not be negative");
    }
    Ok(())
}

fn validate_collection_book_row(row: &SyncCollectionBookRow) -> Result<(), &'static str> {
    if row.collection_id.is_empty() || row.collection_id.len() > 64 {
        return Err("invalid collection id");
    }
    if row.hash.is_empty() || row.hash.len() > 128 {
        return Err("invalid book hash");
    }
    if row.created_at < 0 || row.updated_at < 0 || row.deleted_at.is_some_and(|v| v < 0) {
        return Err("timestamps must not be negative");
    }
    Ok(())
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}

fn check_rate_limit(state: &AppState, addr: SocketAddr, route: &str) -> Option<Response> {
    let key = format!("{route}:{}", addr.ip());
    let mut attempts = state.auth_attempts.lock().ok()?;
    let now = Instant::now();
    let entry = attempts.entry(key).or_default();
    entry.retain(|at| now.duration_since(*at) < AUTH_WINDOW);
    if entry.len() >= AUTH_LIMIT {
        return Some(api_error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many attempts; try again later",
        ));
    }
    entry.push(now);
    if attempts.len() > 10_000 {
        attempts.retain(|_, list| list.iter().any(|at| now.duration_since(*at) < AUTH_WINDOW));
    }
    None
}

fn parse_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Option<T> {
    if body.len() > MAX_BODY_BYTES {
        return None;
    }
    serde_json::from_slice(body).ok()
}

fn json_response<T: Serialize>(status: StatusCode, body: &T) -> Response {
    let bytes =
        serde_json::to_vec(body).unwrap_or_else(|_| b"{\"error\":\"serialization\"}".to_vec());
    (status, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
}

fn api_error(status: StatusCode, message: impl AsRef<str>) -> Response {
    json_response(status, &serde_json::json!({ "error": message.as_ref() }))
}

fn init_db(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create database folder: {error}"))?;
    }
    let conn = open_db(path).map_err(|error| format!("could not open database: {error}"))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS users (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             username TEXT NOT NULL COLLATE NOCASE UNIQUE,
             password_hash TEXT NOT NULL,
             created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS sessions (
             token_hash TEXT PRIMARY KEY NOT NULL,
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             created_at INTEGER NOT NULL,
             expires_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS sessions_by_user ON sessions (user_id);
         CREATE TABLE IF NOT EXISTS user_sync (
             user_id INTEGER PRIMARY KEY NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             next_seq INTEGER NOT NULL DEFAULT 1
         );
         CREATE TABLE IF NOT EXISTS progress (
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             hash TEXT NOT NULL,
             locator TEXT NOT NULL,
             percent REAL NOT NULL,
             updated_at INTEGER NOT NULL,
             server_seq INTEGER NOT NULL,
             PRIMARY KEY (user_id, hash)
         );
         CREATE TABLE IF NOT EXISTS annotations (
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             id TEXT NOT NULL,
             hash TEXT NOT NULL,
             locator TEXT NOT NULL,
             quote TEXT NOT NULL,
             note TEXT NOT NULL,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             deleted_at INTEGER,
             server_seq INTEGER NOT NULL,
             PRIMARY KEY (user_id, id)
         );
         CREATE INDEX IF NOT EXISTS sync_progress_seq ON progress (user_id, server_seq);
         CREATE INDEX IF NOT EXISTS sync_annotations_seq ON annotations (user_id, server_seq);
         CREATE TABLE IF NOT EXISTS bookmarks (
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             id TEXT NOT NULL,
             hash TEXT NOT NULL,
             locator TEXT NOT NULL,
             label TEXT NOT NULL DEFAULT '',
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             deleted_at INTEGER,
             server_seq INTEGER NOT NULL,
             PRIMARY KEY (user_id, id)
         );
         CREATE TABLE IF NOT EXISTS collections (
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             id TEXT NOT NULL,
             name TEXT NOT NULL,
             parent_id TEXT,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             deleted_at INTEGER,
             server_seq INTEGER NOT NULL,
             PRIMARY KEY (user_id, id)
         );
         CREATE TABLE IF NOT EXISTS collection_books (
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             collection_id TEXT NOT NULL,
             hash TEXT NOT NULL,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             deleted_at INTEGER,
             server_seq INTEGER NOT NULL,
             PRIMARY KEY (user_id, collection_id, hash)
         );
         CREATE INDEX IF NOT EXISTS sync_bookmarks_seq ON bookmarks (user_id, server_seq);
         CREATE INDEX IF NOT EXISTS sync_collections_seq ON collections (user_id, server_seq);
         CREATE INDEX IF NOT EXISTS sync_collection_books_seq ON collection_books (user_id, server_seq);
         CREATE TABLE IF NOT EXISTS books (
             user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             hash TEXT NOT NULL,
             name TEXT NOT NULL DEFAULT '',
             format TEXT NOT NULL DEFAULT '',
             size INTEGER NOT NULL DEFAULT 0,
             deleted_at INTEGER,
             PRIMARY KEY (user_id, hash)
         );",
    )
    .map_err(|error| format!("could not initialise database: {error}"))?;
    Ok(())
}

fn open_db(path: &Path) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    Ok(conn)
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// Book tombstones share the client's millisecond `added_at` scale.
fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}
