use std::path::PathBuf;
use std::sync::Mutex;

use localdev_core::logging::{LogTailResult, LoggingGuard, init_logging, read_latest_app_log_tail};
use localdev_core::{
    ApiError, AppSettings, DEFAULT_DATA_ROOT, ErrorCode, MetadataDb, PathWarnings, SecretRedactor,
    StoragePaths,
};
use localdev_process::{ProcessDiagnostics, ProcessManager, ProcessSummary};
use localdev_runtime::{
    DetectedArchive, ExtractionLimits, ImportRuntimeRequest, OfficialVendorGuide, RecoveryReport,
    RuntimeMetadata, ValidationReport, detect_downloaded_archives, discover_runtimes_from_disk,
    import_runtime_archive, list_registered_runtimes, official_vendor_guides,
    recover_interrupted_imports, remove_managed_runtime, validate_runtime_installation,
};
use localdev_win::{
    OFFICIAL_MSVC_BUILD_TOOLS_URL, OFFICIAL_VC_REDIST_URL, PortConflictReport, PrerequisiteCheck,
    inspect_service_ports, run_prerequisite_checks,
};
use serde::Serialize;
use tauri::State;
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

const ALLOWED_EXTERNAL_URLS: &[&str] = &[
    OFFICIAL_MSVC_BUILD_TOOLS_URL,
    OFFICIAL_VC_REDIST_URL,
    "https://developer.microsoft.com/en-us/microsoft-edge/webview2/",
    "https://windows.php.net/",
    "https://dev.mysql.com/downloads/mysql/",
    "https://www.apachelounge.com/download/",
    "https://getcomposer.org/download/",
];

pub struct AppState {
    db: Mutex<MetadataDb>,
    redactor: SecretRedactor,
    process_manager: ProcessManager,
    _logging_guard: LoggingGuard,
}

#[derive(Debug, Serialize)]
pub struct DoctorSnapshot {
    pub data_root: String,
    pub metadata_dir: String,
    pub app_logs_dir: String,
    pub path_warnings: PathWarnings,
    pub prerequisites: Vec<PrerequisiteCheck>,
    pub port_conflicts: Vec<PortConflictReport>,
    pub is_loopback_bind: bool,
}

fn current_paths(db: &MetadataDb) -> Result<(AppSettings, StoragePaths), ApiError> {
    let settings = db.get_settings().map_err(ApiError::from)?;
    let paths = StoragePaths::from_env_with_data_root(PathBuf::from(&settings.data_root))
        .map_err(ApiError::from)?;
    Ok((settings, paths))
}

#[tauri::command]
fn settings_get(state: State<'_, AppState>) -> Result<AppSettings, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    db.get_settings().map_err(ApiError::from)
}

#[tauri::command]
fn settings_update(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let paths = StoragePaths::from_env_with_data_root(PathBuf::from(&settings.data_root))
        .map_err(ApiError::from)?;
    paths.ensure_layout().map_err(ApiError::from)?;
    db.save_settings(&settings).map_err(ApiError::from)?;
    tracing::info!(
        apache_port = settings.apache_port,
        mysql_port = settings.mysql_port,
        bind_address = %settings.bind_address,
        "Settings updated by user"
    );
    Ok(settings)
}

#[tauri::command]
fn system_get_doctor(state: State<'_, AppState>) -> Result<DoctorSnapshot, ApiError> {
    let (settings, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };

    let data_root_path = paths.data_root();
    let prerequisites = run_prerequisite_checks(data_root_path);
    let port_conflicts = inspect_service_ports(settings.apache_port, settings.mysql_port);

    Ok(DoctorSnapshot {
        data_root: settings.data_root.clone(),
        metadata_dir: paths.metadata_dir().display().to_string(),
        app_logs_dir: paths.app_logs_dir().display().to_string(),
        path_warnings: StoragePaths::inspect_path_warnings(data_root_path),
        prerequisites,
        port_conflicts,
        is_loopback_bind: settings.is_loopback_bind(),
    })
}

#[tauri::command]
fn system_get_port_conflicts(
    state: State<'_, AppState>,
) -> Result<Vec<PortConflictReport>, ApiError> {
    let settings = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        db.get_settings().map_err(ApiError::from)?
    };
    Ok(inspect_service_ports(
        settings.apache_port,
        settings.mysql_port,
    ))
}

#[tauri::command]
fn logs_read_app_tail(
    state: State<'_, AppState>,
    max_lines: Option<usize>,
) -> Result<LogTailResult, ApiError> {
    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let capped = max_lines.unwrap_or(200).clamp(1, 2000);
    read_latest_app_log_tail(&paths.app_logs_dir(), capped, &state.redactor).map_err(ApiError::from)
}

#[tauri::command]
async fn process_list(state: State<'_, AppState>) -> Result<Vec<ProcessSummary>, ApiError> {
    Ok(state.process_manager.list_summaries().await)
}

#[tauri::command]
async fn process_get_diagnostics(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessDiagnostics, ApiError> {
    state
        .process_manager
        .diagnostics(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
async fn process_start(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessSummary, ApiError> {
    state
        .process_manager
        .start(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
async fn process_stop(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessSummary, ApiError> {
    state
        .process_manager
        .stop(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
async fn process_restart(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessSummary, ApiError> {
    state
        .process_manager
        .restart(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
async fn process_clear_output(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<(), ApiError> {
    state
        .process_manager
        .clear_output(&process_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
fn runtime_get_vendor_guides() -> Vec<OfficialVendorGuide> {
    official_vendor_guides()
}

#[tauri::command]
fn runtime_list(state: State<'_, AppState>) -> Result<Vec<RuntimeMetadata>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_registered_runtimes(&db).map_err(ApiError::from)
}

#[tauri::command]
fn runtime_detect_downloads() -> Vec<DetectedArchive> {
    let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };
    detect_downloaded_archives(&profile.join("Downloads"))
}

#[tauri::command]
async fn runtime_import_archive(
    state: State<'_, AppState>,
    request: ImportRuntimeRequest,
) -> Result<RuntimeMetadata, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };

    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let cancel = CancellationToken::new();
        import_runtime_archive(&paths, &db, &request, &ExtractionLimits::default(), &cancel)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, format!("Import task failed: {e}")))?
}

#[tauri::command]
fn runtime_validate(
    state: State<'_, AppState>,
    runtime_id: String,
) -> Result<ValidationReport, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    validate_runtime_installation(&paths, &db, &runtime_id).map_err(ApiError::from)
}

#[tauri::command]
fn runtime_remove(state: State<'_, AppState>, runtime_id: String) -> Result<(), ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    remove_managed_runtime(&paths, &db, &runtime_id).map_err(ApiError::from)
}

#[tauri::command]
fn runtime_recover_interrupted(state: State<'_, AppState>) -> Result<RecoveryReport, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    recover_interrupted_imports(&paths, &db).map_err(ApiError::from)
}

#[tauri::command]
fn runtime_discover_from_disk(
    state: State<'_, AppState>,
) -> Result<Vec<RuntimeMetadata>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    discover_runtimes_from_disk(&paths, &db).map_err(ApiError::from)
}

#[tauri::command]
fn system_open_official_url(app: tauri::AppHandle, url: String) -> Result<(), ApiError> {
    if !ALLOWED_EXTERNAL_URLS.contains(&url.as_str()) {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Blocked attempt to open a non-allowlisted external URL.",
        ));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to open external browser.")
            .with_detail(e.to_string())
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let bootstrap_paths = StoragePaths::from_env_with_data_root(PathBuf::from(DEFAULT_DATA_ROOT))
        .expect("Failed to resolve LOCALAPPDATA path");
    bootstrap_paths
        .ensure_layout()
        .expect("Failed to initialize LocalDev Studio directories");

    let db = MetadataDb::open(&bootstrap_paths.metadata_db_path())
        .expect("Failed to open LocalDev Studio metadata database");
    let settings = db.get_settings().unwrap_or_default();
    let active_paths = StoragePaths::from_env_with_data_root(PathBuf::from(&settings.data_root))
        .unwrap_or(bootstrap_paths);
    let _ = active_paths.ensure_layout();

    let redactor = SecretRedactor::new();
    let process_manager = ProcessManager::new(redactor.clone());
    let logging_guard = init_logging(&active_paths.app_logs_dir(), redactor.clone())
        .expect("Failed to initialize tracing logs");

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data_root = %active_paths.data_root().display(),
        "LocalDev Studio started"
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {
            tracing::info!("Blocked second instance launch");
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            db: Mutex::new(db),
            redactor,
            process_manager,
            _logging_guard: logging_guard,
        })
        .invoke_handler(tauri::generate_handler![
            settings_get,
            settings_update,
            system_get_doctor,
            system_get_port_conflicts,
            logs_read_app_tail,
            system_open_official_url,
            process_list,
            process_get_diagnostics,
            process_start,
            process_stop,
            process_restart,
            process_clear_output,
            runtime_get_vendor_guides,
            runtime_list,
            runtime_detect_downloads,
            runtime_import_archive,
            runtime_validate,
            runtime_remove,
            runtime_recover_interrupted,
            runtime_discover_from_disk,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LocalDev Studio");
}
