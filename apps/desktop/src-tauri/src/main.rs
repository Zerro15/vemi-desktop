#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::sync::Arc;
use tauri::{Emitter, Manager};
use vemi_app::App as LocalApp;
use vemi_contract::{
    CommandError, CommandRequest, CommandResponse, ErrorCode, MaterialChanged, dispatch,
};

struct Engine {
    app: Result<Arc<LocalApp>, CommandError>,
}
#[tauri::command]
async fn vemi_command(
    handle: tauri::AppHandle,
    state: tauri::State<'_, Engine>,
    request: CommandRequest,
) -> Result<CommandResponse, CommandError> {
    let app = state.app.clone()?;
    let is_file = matches!(&request, CommandRequest::CaptureFile(_));
    let changed = matches!(
        &request,
        CommandRequest::CaptureText(_)
            | CommandRequest::CaptureUrl(_)
            | CommandRequest::CaptureFile(_)
            | CommandRequest::UpdateMaterial(_)
            | CommandRequest::DeleteMaterial(_)
            | CommandRequest::ConfirmMaterial(_)
            | CommandRequest::ReanalyzeMaterial(_)
            | CommandRequest::SetStoragePolicy(_)
            | CommandRequest::RequestAiProcessing(_)
    );
    let analysis = matches!(
        &request,
        CommandRequest::ReanalyzeMaterial(_) | CommandRequest::RequestAiProcessing(_)
    );
    let result = tauri::async_runtime::spawn_blocking(move || {
        // UI has no file path argument. Only an explicit OS selection grants capture access.
        let selected = if is_file {
            rfd::FileDialog::new()
                .set_title("Выберите локальный файл")
                .pick_file()
        } else {
            None
        };
        dispatch(&app, request, selected)
    })
    .await
    .map_err(|_| CommandError {
        code: ErrorCode::Storage,
        message: "Локальная операция прервана".into(),
    })?;
    match &result {
        Ok(CommandResponse::Material(m)) if changed => {
            let event = MaterialChanged {
                id: m.id.clone(),
                revision: m.revision,
            };
            let _ = handle.emit("material:changed", &event);
            if analysis {
                let _ = handle.emit("analysis:ready", &event);
            }
        }
        Err(e) if e.code != ErrorCode::Cancelled => {
            let _ = handle.emit("error", e);
        }
        _ => {}
    }
    result
}
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let root = app.path().app_local_data_dir()?.join("vault");
            // Debug-only test isolation. Production builds always use the app-owned vault.
            #[cfg(debug_assertions)]
            let root = std::env::var_os("VEMI_SMOKE_VAULT")
                .map(std::path::PathBuf::from)
                .unwrap_or(root);
            app.manage(Engine {
                app: vemi_runtime::open(&root).map(Arc::new).map_err(Into::into),
            });
            let config = &app.config().app.windows[0];
            let builder = tauri::WebviewWindowBuilder::from_config(app, config)?;
            #[cfg(debug_assertions)]
            let builder = if std::env::var_os("VEMI_SMOKE_VAULT").is_some() {
                builder.data_directory(root.join("webview"))
            } else {
                builder
            };
            builder
                .on_navigation(|url| {
                    matches!(
                        (url.scheme(), url.host_str()),
                        ("tauri", Some("localhost"))
                            | ("http", Some("tauri.localhost"))
                            | ("https", Some("tauri.localhost"))
                    ) || (cfg!(debug_assertions)
                        && url.scheme() == "http"
                        && url.host_str() == Some("127.0.0.1")
                        && url.port() == Some(1420))
                })
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![vemi_command])
        .run(tauri::generate_context!())
        .expect("Vemi Desktop runtime failed");
}
