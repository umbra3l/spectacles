use std::fs;
use std::path::Path;
use std::sync::Arc;

use tauri::{Manager, State};

pub mod import;
pub mod library;
mod mobile_import;
mod mobile_share;
pub mod preview;
pub mod store;
pub mod sync;

use store::{ImportSummary, StoredBook};

struct AppState {
    db_path: Arc<std::path::PathBuf>,
    preview_dir: Arc<std::path::PathBuf>,
    books_dir: Arc<std::path::PathBuf>,
}

#[tauri::command]
async fn import_directory(
    state: State<'_, AppState>,
    root: String,
) -> Result<ImportSummary, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || crate::import::import_directory(&db_path, Path::new(&root))).await
}

#[tauri::command]
async fn import_files(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<ImportSummary, String> {
    let db_path = state.db_path.clone();
    let books_dir = state.books_dir.clone();
    run_blocking(move || -> Result<ImportSummary, String> {
        let mut resolved = Vec::with_capacity(paths.len());
        for raw in paths {
            // Android's document picker returns content:// URIs (and file:// elsewhere);
            // copy those into app storage so the library owns a stable local path.
            if raw.starts_with("content://") || raw.starts_with("file://") {
                resolved.push(mobile_import::copy_picked_file(&app, &raw, &books_dir)?);
            } else {
                resolved.push(std::path::PathBuf::from(raw));
            }
        }
        crate::import::import_files(&db_path, &resolved).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn remove_book(state: State<'_, AppState>, hash: String) -> Result<bool, String> {
    let db_path = state.db_path.clone();
    let preview_dir = state.preview_dir.clone();
    let books_dir = state.books_dir.clone();
    run_blocking(move || {
        let book = store::LibraryStore::open(&db_path)
            .map_err(|error| error.to_string())?
            .get_book(&hash)
            .map_err(|error| error.to_string())?;
        let removed = import::remove_book(&db_path, &hash)?;
        if removed && let Some(book) = book {
            import::remove_owned_copy(&books_dir, &book.path);
        }
        preview::clear_preview(&preview_dir, &hash);
        Ok::<bool, String>(removed)
    })
    .await
}

#[tauri::command]
async fn list_books(state: State<'_, AppState>) -> Result<Vec<StoredBook>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || crate::import::list_library(&db_path)).await
}

/// Local file paths of the selected books that are downloaded and still on disk.
fn shareable_paths(db_path: &Path, hashes: &[String]) -> Result<Vec<String>, String> {
    let store = store::LibraryStore::open(db_path).map_err(|error| error.to_string())?;
    let mut paths = Vec::new();
    for hash in hashes {
        let Some(book) = store.get_book(hash).map_err(|error| error.to_string())? else {
            continue;
        };
        if book.downloaded && Path::new(&book.path).is_file() {
            paths.push(book.path);
        }
    }
    if paths.is_empty() {
        return Err("None of the selected books are downloaded on this device.".to_string());
    }
    Ok(paths)
}

#[tauri::command]
async fn share_books(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    hashes: Vec<String>,
) -> Result<usize, String> {
    let db_path = state.db_path.clone();
    let paths = run_blocking(move || shareable_paths(&db_path, &hashes)).await?;
    mobile_share::share_files(&app, &paths)
}

#[tauri::command]
async fn save_progress(
    state: State<'_, AppState>,
    hash: String,
    locator: String,
    percent: f64,
) -> Result<(), String> {
    let db_path = state.db_path.clone();
    run_blocking(move || {
        if !preview::is_valid_hash(&hash) {
            return Err("invalid book hash".to_string());
        }
        let updated_at = import::now_unix_ms();
        store::LibraryStore::open(&db_path)
            .map_err(|error| error.to_string())?
            .save_progress(&hash, &locator, percent, updated_at)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn get_progress(
    state: State<'_, AppState>,
    hash: String,
) -> Result<Option<store::Progress>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || {
        if !preview::is_valid_hash(&hash) {
            return Err("invalid book hash".to_string());
        }
        store::LibraryStore::open(&db_path)
            .map_err(|error| error.to_string())?
            .get_progress(&hash)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn list_progress(state: State<'_, AppState>) -> Result<Vec<store::Progress>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || {
        store::LibraryStore::open(&db_path)
            .map_err(|error| error.to_string())?
            .list_progress()
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
fn exit_app(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
async fn read_text(state: State<'_, AppState>, hash: String) -> Result<String, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::read_book_text(&db_path, &hash)).await
}

#[tauri::command]
async fn save_book_text(
    state: State<'_, AppState>,
    hash: String,
    content: String,
) -> Result<String, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::save_book_text(&db_path, &hash, &content)).await
}

#[tauri::command]
async fn read_book_bytes(
    state: State<'_, AppState>,
    hash: String,
) -> Result<tauri::ipc::Response, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::read_book_bytes(&db_path, &hash).map(tauri::ipc::Response::new))
        .await
}

#[tauri::command]
async fn list_annotations(
    state: State<'_, AppState>,
    hash: String,
) -> Result<Vec<store::Annotation>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::list_annotations(&db_path, &hash)).await
}

#[tauri::command]
async fn add_annotation(
    state: State<'_, AppState>,
    hash: String,
    locator: String,
    quote: String,
    note: String,
) -> Result<store::Annotation, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::add_annotation(&db_path, &hash, &locator, &quote, &note)).await
}

#[tauri::command]
async fn update_annotation(
    state: State<'_, AppState>,
    id: String,
    note: String,
) -> Result<Option<store::Annotation>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::update_annotation(&db_path, &id, &note)).await
}

#[tauri::command]
async fn delete_annotation(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::delete_annotation(&db_path, &id)).await
}

#[tauri::command]
async fn list_bookmarks(
    state: State<'_, AppState>,
    hash: String,
) -> Result<Vec<store::Bookmark>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::list_bookmarks(&db_path, &hash)).await
}

#[tauri::command]
async fn add_bookmark(
    state: State<'_, AppState>,
    hash: String,
    locator: String,
    label: String,
) -> Result<store::Bookmark, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::add_bookmark(&db_path, &hash, &locator, &label)).await
}

#[tauri::command]
async fn delete_bookmark(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::delete_bookmark(&db_path, &id)).await
}

#[tauri::command]
async fn list_collections(state: State<'_, AppState>) -> Result<Vec<store::Collection>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::list_collections(&db_path)).await
}

#[tauri::command]
async fn list_collection_books(
    state: State<'_, AppState>,
) -> Result<Vec<store::CollectionBook>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::list_collection_books(&db_path)).await
}

#[tauri::command]
async fn create_collection(
    state: State<'_, AppState>,
    name: String,
    parent_id: Option<String>,
) -> Result<store::Collection, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::create_collection(&db_path, &name, parent_id)).await
}

#[tauri::command]
async fn rename_collection(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<bool, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::rename_collection(&db_path, &id, &name)).await
}

#[tauri::command]
async fn delete_collection(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::delete_collection(&db_path, &id)).await
}

#[tauri::command]
async fn add_book_to_collection(
    state: State<'_, AppState>,
    collection_id: String,
    hash: String,
) -> Result<(), String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::add_book_to_collection(&db_path, &collection_id, &hash)).await
}

#[tauri::command]
async fn remove_book_from_collection(
    state: State<'_, AppState>,
    collection_id: String,
    hash: String,
) -> Result<bool, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || import::remove_book_from_collection(&db_path, &collection_id, &hash)).await
}

#[tauri::command]
async fn sync_status(state: State<'_, AppState>) -> Result<sync::SyncInfo, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || sync::status(&db_path)).await
}

#[tauri::command]
async fn sync_register(
    state: State<'_, AppState>,
    server_url: String,
    username: String,
    password: String,
) -> Result<sync::SyncInfo, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || sync::register(&db_path, &server_url, &username, &password)).await
}

#[tauri::command]
async fn sync_login(
    state: State<'_, AppState>,
    server_url: String,
    username: String,
    password: String,
) -> Result<sync::SyncInfo, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || sync::login(&db_path, &server_url, &username, &password)).await
}

#[tauri::command]
async fn sync_logout(state: State<'_, AppState>) -> Result<sync::SyncInfo, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || sync::logout(&db_path)).await
}

#[tauri::command]
async fn sync_now(state: State<'_, AppState>) -> Result<sync::SyncSummary, String> {
    let db_path = state.db_path.clone();
    let books_dir = state.books_dir.clone();
    run_blocking(move || sync::sync_now(&db_path, &books_dir)).await
}

#[tauri::command]
async fn download_book(state: State<'_, AppState>, hash: String) -> Result<StoredBook, String> {
    let db_path = state.db_path.clone();
    let books_dir = state.books_dir.clone();
    run_blocking(move || sync::download_remote_book(&db_path, &books_dir, &hash)).await
}

#[tauri::command]
async fn ensure_preview(
    state: State<'_, AppState>,
    hash: String,
) -> Result<Option<String>, String> {
    let db_path = state.db_path.clone();
    let preview_dir = state.preview_dir.clone();
    run_blocking(move || {
        if !preview::is_valid_hash(&hash) {
            return Err("invalid book hash".to_string());
        }
        let book = store::LibraryStore::open(&db_path)
            .map_err(|error| error.to_string())?
            .get_book(&hash)
            .map_err(|error| error.to_string())?;
        let Some(book) = book else {
            return Ok(None);
        };
        import::ensure_downloaded(&book)?;
        let preview =
            preview::ensure_preview(&hash, Path::new(&book.path), book.format, &preview_dir)
                .map_err(|error| error.to_string())?;
        Ok(preview.map(|jpeg| preview::to_data_url(&jpeg)))
    })
    .await
}

async fn run_blocking<T, E>(
    operation: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, String>
where
    T: Send + 'static,
    E: std::fmt::Display + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(mobile_import::init())
        .plugin(mobile_share::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("library.db");
            let preview_dir = data_dir.join("previews");
            let books_dir = data_dir.join("books");
            fs::create_dir_all(&preview_dir)?;
            fs::create_dir_all(&books_dir)?;
            store::LibraryStore::open(&db_path)?;
            app.manage(AppState {
                db_path: Arc::new(db_path),
                preview_dir: Arc::new(preview_dir),
                books_dir: Arc::new(books_dir),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            import_directory,
            import_files,
            remove_book,
            list_books,
            share_books,
            ensure_preview,
            save_progress,
            get_progress,
            list_progress,
            list_annotations,
            add_annotation,
            update_annotation,
            delete_annotation,
            list_bookmarks,
            add_bookmark,
            delete_bookmark,
            list_collections,
            list_collection_books,
            create_collection,
            rename_collection,
            delete_collection,
            add_book_to_collection,
            remove_book_from_collection,
            sync_status,
            sync_register,
            sync_login,
            sync_logout,
            sync_now,
            download_book,
            read_text,
            read_book_bytes,
            save_book_text,
            exit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_owned_copy_only_deletes_files_inside_books_dir() {
        let dir = tempfile::tempdir().unwrap();
        let books_dir = dir.path().join("books");
        let owned = books_dir.join("uuid-1").join("note.md");
        fs::create_dir_all(owned.parent().unwrap()).unwrap();
        fs::write(&owned, b"owned").unwrap();
        let direct = books_dir.join("direct.md");
        fs::write(&direct, b"direct").unwrap();
        let user_file = dir.path().join("Documents").join("user.md");
        fs::create_dir_all(user_file.parent().unwrap()).unwrap();
        fs::write(&user_file, b"user").unwrap();

        import::remove_owned_copy(&books_dir, &user_file.to_string_lossy());
        import::remove_owned_copy(&books_dir, &books_dir.to_string_lossy());
        import::remove_owned_copy(&books_dir, &direct.to_string_lossy());
        assert!(user_file.is_file(), "user-owned source file must stay");
        assert!(books_dir.is_dir());
        assert!(direct.is_file(), "files outside a per-book folder stay");

        import::remove_owned_copy(&books_dir, &owned.to_string_lossy());
        assert!(!owned.exists());
        assert!(
            !owned.parent().unwrap().exists(),
            "empty per-book folder is removed"
        );
    }

    #[test]
    fn shareable_paths_skips_cloud_only_missing_and_unknown_books() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("library.db");
        let local = dir.path().join("books").join("u").join("book.epub");
        fs::create_dir_all(local.parent().unwrap()).unwrap();
        fs::write(&local, b"epub").unwrap();
        let local_path = local.to_string_lossy().into_owned();
        let mut store = store::LibraryStore::open(&db_path).unwrap();
        store
            .add_synced_book("local", &local_path, "epub", 4, 1)
            .unwrap();
        store
            .add_synced_book("missing", "/no/such/books/gone.epub", "epub", 4, 2)
            .unwrap();
        store.add_cloud_book("cloud", "epub", 4, 3).unwrap();
        drop(store);

        let selected = ["cloud", "local", "missing", "ghost"].map(String::from);
        assert_eq!(
            shareable_paths(&db_path, &selected).unwrap(),
            vec![local_path]
        );

        let none = ["cloud", "missing", "ghost"].map(String::from);
        assert_eq!(
            shareable_paths(&db_path, &none).unwrap_err(),
            "None of the selected books are downloaded on this device."
        );
    }
}
