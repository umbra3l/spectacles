use std::path::{Path, PathBuf};

#[cfg(target_os = "android")]
use serde::{Deserialize, Serialize};
#[cfg(target_os = "android")]
use tauri::plugin::PluginHandle;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Runtime};

#[cfg(target_os = "android")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyPickedFileArgs {
    uri: String,
    destination_dir: String,
}

#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct CopyPickedFileResponse {
    path: String,
}

struct ImportHandle<R: Runtime> {
    #[cfg(target_os = "android")]
    handle: PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    _marker: std::marker::PhantomData<fn() -> R>,
}

/// Tiny plugin wrapper around the Android `ImportPlugin` (Kotlin) that copies
/// document-picker `content://` URIs into app storage with a usable file name.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::<R>::new("spectacles-import")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let handle = api.register_android_plugin("com.umbra3l.spectacles", "ImportPlugin")?;
            app.manage(ImportHandle::<R> {
                #[cfg(target_os = "android")]
                handle,
                #[cfg(not(target_os = "android"))]
                _marker: std::marker::PhantomData,
            });
            #[cfg(not(target_os = "android"))]
            let _ = api;
            Ok(())
        })
        .build()
}

/// Copy an Android `content://` picker URI into `destination_dir` and return the new path.
pub fn copy_picked_file<R: Runtime>(
    app: &tauri::AppHandle<R>,
    uri: &str,
    destination_dir: &Path,
) -> Result<PathBuf, String> {
    #[cfg(target_os = "android")]
    {
        let state = app.state::<ImportHandle<R>>();
        let response: CopyPickedFileResponse = state
            .handle
            .run_mobile_plugin::<CopyPickedFileResponse>(
                "copyPickedFile",
                CopyPickedFileArgs {
                    uri: uri.to_string(),
                    destination_dir: destination_dir.to_string_lossy().into_owned(),
                },
            )
            .map_err(|error| format!("could not copy the picked file: {error}"))?;
        Ok(PathBuf::from(response.path))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, uri, destination_dir);
        Err("content URIs are only supported on Android".to_string())
    }
}
