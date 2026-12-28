use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use localdev_composer::{
    ComposerAction, ComposerConfigSettings, ComposerConfigUpdateResult, ComposerError,
    ComposerExecutionResult, ComposerInstallation, InstallComposerRequest,
    OFFICIAL_COMPOSER_DOWNLOAD_URL, OFFICIAL_COMPOSER_HOME_URL, OFFICIAL_COMPOSER_PUBKEYS_URL,
    build_execution_context, detect_external_composers, discover_managed_composers,
    install_composer_from_phar, managed_composer_config_path, read_managed_composer_config,
    run_composer_action, set_default_composer, write_managed_composer_config,
};
use localdev_core::logging::{LogTailResult, LoggingGuard, init_logging, read_latest_app_log_tail};
use localdev_core::{
    ApiError, AppSettings, DEFAULT_DATA_ROOT, ErrorCode, MetadataDb, PathWarnings, SecretRedactor,
    StoragePaths,
};
use localdev_php::{
    EDITABLE_INI_KEYS, ExtensionToggle, IniUpdateResult, PhpBuildInfo, PhpCliSelection,
    PhpValidationReport, detect_external_php_installations, discover_managed_php_installations,
    ensure_managed_ini_from_template, get_composer_php_context, parse_ini_directives,
    set_default_cli_php, update_managed_php_ini, validate_php_installation,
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
    OFFICIAL_COMPOSER_HOME_URL,
    OFFICIAL_COMPOSER_DOWNLOAD_URL,
    OFFICIAL_COMPOSER_PUBKEYS_URL,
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

#[derive(Debug, Serialize)]
pub struct PhpInspection {
    pub info: PhpBuildInfo,
    pub validation: PhpValidationReport,
}

#[derive(Debug, Serialize)]
pub struct PhpOverview {
    pub managed: Vec<PhpInspection>,
    pub external: Vec<PhpInspection>,
    pub active_selection: Option<PhpCliSelection>,
}

#[derive(Debug, Serialize)]
pub struct ComposerOverview {
    pub managed: Vec<ComposerInstallation>,
    pub external: Vec<ComposerInstallation>,
    pub active_composer_id: Option<String>,
    pub active_php: Option<PhpCliSelection>,
    pub config_path: String,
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
async fn php_list_installations(state: State<'_, AppState>) -> Result<PhpOverview, ApiError> {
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
        let managed_raw =
            discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
        let managed = managed_raw
            .into_iter()
            .map(|info| {
                let validation = validate_php_installation(&info);
                PhpInspection { info, validation }
            })
            .collect();

        let external = detect_external_php_installations()
            .into_iter()
            .map(|info| {
                let validation = validate_php_installation(&info);
                PhpInspection { info, validation }
            })
            .collect();

        let active_selection = get_composer_php_context(&paths, &db).ok().flatten();
        Ok(PhpOverview {
            managed,
            external,
            active_selection,
        })
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("PHP probe task failed: {e}"),
        )
    })?
}

#[tauri::command]
async fn php_set_default_cli(
    state: State<'_, AppState>,
    runtime_id: Option<String>,
) -> Result<Option<PhpCliSelection>, ApiError> {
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
        set_default_cli_php(&paths, &db, runtime_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("PHP selection failed: {e}"),
        )
    })?
}

#[tauri::command]
fn php_read_managed_ini(
    state: State<'_, AppState>,
    runtime_id: String,
) -> Result<BTreeMap<String, String>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    let ini_path = StoragePaths::ensure_within(
        &paths.config_php_dir(),
        &PathBuf::from(&runtime_id).join("php.ini"),
    )
    .map_err(ApiError::from)?;
    if !ini_path.is_file() {
        let runtimes = list_registered_runtimes(&db).map_err(ApiError::from)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == runtime_id && r.kind == localdev_runtime::RuntimeKind::Php)
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("PHP runtime '{runtime_id}' not found."),
                )
            })?;
        ensure_managed_ini_from_template(&paths, &runtime_id, &PathBuf::from(&rt.install_dir))
            .map_err(ApiError::from)?;
    }
    let content = std::fs::read_to_string(&ini_path).map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to read managed php.ini.")
            .with_detail(e.to_string())
    })?;
    Ok(parse_ini_directives(&content, EDITABLE_INI_KEYS))
}

#[tauri::command]
async fn php_update_managed_ini(
    state: State<'_, AppState>,
    runtime_id: String,
    directives: BTreeMap<String, String>,
    ext_toggles: Vec<ExtensionToggle>,
) -> Result<IniUpdateResult, ApiError> {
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
        let runtimes = list_registered_runtimes(&db).map_err(ApiError::from)?;
        let rt = runtimes
            .into_iter()
            .find(|r| r.id == runtime_id && r.kind == localdev_runtime::RuntimeKind::Php)
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("PHP runtime '{runtime_id}' not found."),
                )
            })?;
        let install_dir = PathBuf::from(&rt.install_dir);
        let php_exe = install_dir.join("php.exe");
        let ini_path = ensure_managed_ini_from_template(&paths, &runtime_id, &install_dir)
            .map_err(ApiError::from)?;
        update_managed_php_ini(
            &paths,
            &runtime_id,
            &php_exe,
            &ini_path,
            &directives,
            &ext_toggles,
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("php.ini update failed: {e}"),
        )
    })?
}

#[tauri::command]
async fn composer_list_installations(
    state: State<'_, AppState>,
) -> Result<ComposerOverview, ApiError> {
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
        let settings = db.get_settings().map_err(ApiError::from)?;
        let active_php = get_composer_php_context(&paths, &db).ok().flatten();
        let probe_owned = active_php.as_ref().map(|p| {
            (
                PathBuf::from(&p.php_exe),
                p.php_ini.as_deref().map(PathBuf::from),
            )
        });
        let probe_ref = probe_owned
            .as_ref()
            .map(|(exe, ini)| (exe.as_path(), ini.as_deref()));

        let managed = discover_managed_composers(&paths, &db, probe_ref).map_err(ApiError::from)?;
        let external = detect_external_composers(probe_ref);
        let config_path = managed_composer_config_path(&paths).display().to_string();

        Ok(ComposerOverview {
            managed,
            external,
            active_composer_id: settings.default_composer_runtime_id,
            active_php,
            config_path,
        })
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer discovery task failed: {e}"),
        )
    })?
}

#[tauri::command]
async fn composer_install_phar(
    state: State<'_, AppState>,
    request: InstallComposerRequest,
) -> Result<ComposerInstallation, ApiError> {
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
        let php_ctx = get_composer_php_context(&paths, &db)
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::from(ComposerError::NoPhpSelected))?;
        let cancel = CancellationToken::new();
        install_composer_from_phar(&paths, &db, &php_ctx, &request, &cancel).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer install task failed: {e}"),
        )
    })?
}

#[tauri::command]
async fn composer_set_default(
    state: State<'_, AppState>,
    composer_id: Option<String>,
) -> Result<Option<String>, ApiError> {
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
        set_default_composer(&paths, &db, composer_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer selection task failed: {e}"),
        )
    })?
}

#[tauri::command]
fn composer_read_config(state: State<'_, AppState>) -> Result<ComposerConfigSettings, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    read_managed_composer_config(&paths).map_err(ApiError::from)
}

#[tauri::command]
fn composer_update_config(
    state: State<'_, AppState>,
    config: ComposerConfigSettings,
) -> Result<ComposerConfigUpdateResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    write_managed_composer_config(&paths, &config).map_err(ApiError::from)
}

#[tauri::command]
async fn composer_run_action(
    state: State<'_, AppState>,
    action: ComposerAction,
    working_dir: Option<String>,
    explicit_composer_id: Option<String>,
    explicit_php_runtime_id: Option<String>,
) -> Result<ComposerExecutionResult, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };

    let (ctx, cfg) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let ctx = build_execution_context(
            &paths,
            &db,
            explicit_php_runtime_id.as_deref(),
            explicit_composer_id.as_deref(),
        )
        .map_err(ApiError::from)?;
        let cfg = read_managed_composer_config(&paths).map_err(ApiError::from)?;
        Ok::<_, ApiError>((ctx, cfg))
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Composer context setup failed: {e}"),
        )
    })??;

    let wd = working_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let timeout = std::time::Duration::from_secs(cfg.process_timeout_secs.clamp(10, 1800));
    let cancel = CancellationToken::new();

    run_composer_action(
        &ctx,
        &cfg,
        &action,
        wd.as_deref(),
        timeout,
        &redactor,
        &cancel,
    )
    .await
    .map_err(ApiError::from)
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
            php_list_installations,
            php_set_default_cli,
            php_read_managed_ini,
            php_update_managed_ini,
            composer_list_installations,
            composer_install_phar,
            composer_set_default,
            composer_read_config,
            composer_update_config,
            composer_run_action,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LocalDev Studio");
}
