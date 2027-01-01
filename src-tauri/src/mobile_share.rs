#[cfg(target_os = "android")]
use serde::{Deserialize, Serialize};
#[cfg(target_os = "android")]
use tauri::plugin::PluginHandle;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Runtime};

#[cfg(target_os = "android")]
#[derive(Serialize)]
struct ShareFilesArgs {
    paths: Vec<String>,
}

#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct ShareFilesResponse {
    count: usize,
}

struct ShareHandle<R: Runtime> {
    #[cfg(target_os = "android")]
    handle: PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    _marker: std::marker::PhantomData<fn() -> R>,
}

/// Tiny plugin wrapper around the Android `SharePlugin` (Kotlin) that opens the
/// system share sheet for local book files through the app's FileProvider.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::<R>::new("spectacles-share")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let handle = api.register_android_plugin("com.umbra3l.spectacles", "SharePlugin")?;
            app.manage(ShareHandle::<R> {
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

/// Open the Android share sheet for `paths` and return how many files were shared.
pub fn share_files<R: Runtime>(
    app: &tauri::AppHandle<R>,
    paths: &[String],
) -> Result<usize, String> {
    #[cfg(target_os = "android")]
    {
        let state = app.state::<ShareHandle<R>>();
        let response: ShareFilesResponse = state
            .handle
            .run_mobile_plugin::<ShareFilesResponse>(
                "shareFiles",
                ShareFilesArgs {
                    paths: paths.to_vec(),
                },
            )
            .map_err(|error| format!("could not open the share sheet: {error}"))?;
        Ok(response.count)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, paths);
        Err("Sharing is only available on Android.".into())
    }
}
