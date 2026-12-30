use std::fs;
use std::path::Path;
use std::sync::Arc;

use tauri::{Manager, State};

pub mod import;
pub mod library;
pub mod store;

use store::{ImportSummary, StoredBook};

struct AppState {
    db_path: Arc<std::path::PathBuf>,
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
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
async fn list_books(state: State<'_, AppState>) -> Result<Vec<StoredBook>, String> {
    let db_path = state.db_path.clone();
    run_blocking(move || crate::import::list_library(&db_path)).await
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
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("library.db");
            store::LibraryStore::open(&db_path)?;
            app.manage(AppState {
                db_path: Arc::new(db_path),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            import_directory,
            list_books
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
