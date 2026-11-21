#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::sync::Arc;
use tauri::{Emitter, Manager};
use vemi_app::App as LocalApp;
use vemi_contract::{
    CommandError, CommandRequest, CommandResponse, ErrorCode, MaterialChanged, StorageCommand,
    StorageFinding, StorageResult, dispatch,
};

struct Engine {
    app: Result<Arc<LocalApp>, CommandError>,
    storage: Result<Arc<vemi_storage::Vault>, CommandError>,
}

fn storage_error() -> CommandError {
    CommandError {
        code: ErrorCode::Storage,
        message: "Не удалось завершить операцию с локальным хранилищем. Данные не удалены.".into(),
    }
}

fn storage_finding(code: &str, severity: &str) -> StorageFinding {
    let category = match code {
        "source_missing" | "source_inaccessible" | "source_corrupt" | "materials_unavailable" => {
            "Материал недоступен или повреждён".to_string()
        }
        "original_missing"
        | "original_changed"
        | "original_oversized"
        | "originals_unavailable" => "Проверьте доступность оригинальных файлов".to_string(),
        "index_missing"
        | "index_corrupt"
        | "index_mismatch"
        | "fts_mismatch"
        | "index_future_version"
        | "index_busy" => "Требуется проверка поискового индекса".to_string(),
        "vault_unavailable" | "vault_format" | "restore_incomplete" => {
            "Не удалось полностью проверить хранилище".to_string()
        }
        _ => "Есть дополнительные файлы, требующие внимания".to_string(),
    };
    StorageFinding {
        severity: severity.into(),
        category,
    }
}

#[tauri::command]
async fn vemi_storage_command(
    state: tauri::State<'_, Engine>,
    command: StorageCommand,
) -> Result<StorageResult, CommandError> {
    let vault = state.storage.clone()?;
    tauri::async_runtime::spawn_blocking(move || match command {
        StorageCommand::Check => {
            let report = vault.diagnose();
            let findings: Vec<_> = report
                .findings
                .iter()
                .filter(|f| f.code != "healthy")
                .map(|f| storage_finding(f.code, f.level))
                .fold(Vec::new(), |mut acc, f| {
                    if !acc.iter().any(|x: &StorageFinding| {
                        x.category == f.category && x.severity == f.severity
                    }) {
                        acc.push(f);
                    }
                    acc
                });
            Ok(StorageResult {
                healthy: findings.is_empty(),
                materials: report.materials.try_into().unwrap_or(u32::MAX),
                findings,
                backup_name: None,
                files: None,
            })
        }
        StorageCommand::Backup => {
            let Some(parent) = rfd::FileDialog::new()
                .set_title("Куда сохранить резервную копию Vemi?")
                .pick_folder()
            else {
                return Ok(StorageResult {
                    healthy: true,
                    materials: 0,
                    findings: vec![],
                    backup_name: None,
                    files: None,
                });
            };
            let timestamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            let destination = parent.join(format!("Vemi backup {timestamp}"));
            let name = destination
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Vemi backup")
                .to_string();
            let manifest = vault.backup(&destination).map_err(|_| storage_error())?;
            Ok(StorageResult {
                healthy: true,
                materials: 0,
                findings: vec![],
                backup_name: Some(name),
                files: Some(manifest.entries.len().try_into().unwrap_or(u32::MAX)),
            })
        }
    })
    .await
    .map_err(|_| CommandError {
        code: ErrorCode::Storage,
        message: "Операция прервана. Проверьте хранилище и повторите.".into(),
    })?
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
            | CommandRequest::SaveEditorDocument(_)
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
        Ok(CommandResponse::EditorDocumentSaved(saved)) if changed => {
            let event = MaterialChanged {
                id: saved.id.clone(),
                revision: saved.revision,
            };
            let _ = handle.emit("material:changed", &event);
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
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let root = app.path().app_local_data_dir()?.join("vault");
            // Debug-only test isolation. Production builds always use the app-owned vault.
            #[cfg(debug_assertions)]
            let root = std::env::var_os("VEMI_SMOKE_VAULT")
                .map(std::path::PathBuf::from)
                .unwrap_or(root);
            let engine = vemi_runtime::open_with_storage_and_task_calendar(
                &root,
                vemi_runtime::TaskCalendar::SystemLocal,
            )
            .map(|(local, storage)| Engine {
                app: Ok(Arc::new(local)),
                storage: Ok(storage),
            })
            .map_err(CommandError::from)
            .unwrap_or_else(|error| Engine {
                app: Err(error.clone()),
                storage: Err(error),
            });
            app.manage(engine);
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
        .invoke_handler(tauri::generate_handler![vemi_command, vemi_storage_command])
        .run(tauri::generate_context!())
        .expect("Vemi Desktop runtime failed");
}
