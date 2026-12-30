pub mod bundled;
pub mod dev_server;
pub mod domains_ipc;
pub mod onboarding;
pub mod orchestrator;
pub mod phpmyadmin;
pub mod projects_ipc;
pub mod tasks;
pub mod terminal_ipc;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use localdev_apache::{
    APACHE_LOUNGE_DOWNLOAD_URL, APACHE_PROCESS_ID, ApacheBuildInfo, ApacheConfigSettings,
    ApacheConfigUpdateResult, ApacheDiagnostics, ApacheError, ApacheInstallation, ApacheLogResult,
    ApacheState, ApacheStatusSnapshot, FastCgiValidationReport, OFFICIAL_APACHE_HOME_URL,
    OFFICIAL_APACHE_LICENSE_URL, OFFICIAL_APACHE_MOD_FCGID_DOCS_URL, OFFICIAL_APACHE_WIN_DOCS_URL,
    VirtualHostApplyResult, VirtualHostSpec, apply_managed_apache_config,
    detect_external_apache_installations, discover_managed_apache_installations,
    ensure_default_web_assets, list_virtual_hosts, managed_httpd_conf_path, map_process_state,
    parse_loaded_modules, read_apache_log_tail, reload_managed_apache, remove_virtual_host,
    run_httpd_check, set_default_apache, set_virtual_host_enabled, start_managed_apache,
    upsert_virtual_host, validate_fastcgi_integration,
};
use localdev_composer::{
    ComposerAction, ComposerConfigSettings, ComposerConfigUpdateResult, ComposerError,
    ComposerExecutionResult, ComposerInstallation, InstallComposerRequest,
    OFFICIAL_COMPOSER_DOWNLOAD_URL, OFFICIAL_COMPOSER_HOME_URL, OFFICIAL_COMPOSER_PUBKEYS_URL,
    build_execution_context, detect_external_composers, discover_managed_composers,
    install_composer_from_phar, managed_composer_config_path, read_managed_composer_config,
    run_composer_action_with_root, set_default_composer, write_managed_composer_config,
};
use localdev_core::logging::{LogTailResult, LoggingGuard, init_logging, read_latest_app_log_tail};
use localdev_core::{
    ApiError, AppSettings, DEFAULT_DATA_ROOT, DataRootInspection, ErrorCode, MetadataDb,
    MysqlInstanceDbRow, PathWarnings, SecretRedactor, StoragePaths, VirtualHostDbRow,
    inspect_data_root, write_data_root_marker,
};
use localdev_mysql::{
    BackupRecord, DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS, DatabaseInfo, MysqlBackupParams,
    MysqlBuildInfo, MysqlConfigSettings, MysqlConfigUpdateResult, MysqlError, MysqlIdentityProbe,
    MysqlInitResult, MysqlInstallation, MysqlInstanceSummary, MysqlLogResult, MysqlRestoreParams,
    MysqlStartParams, MysqlState, MysqlStopParams, MysqlUserInfo, OFFICIAL_MYSQL_DOCS_URL,
    OFFICIAL_MYSQL_DOWNLOAD_URL, OFFICIAL_MYSQL_LICENSE_URL, OFFICIAL_MYSQL_WINDOWS_DOCS_URL,
    apply_managed_my_ini, connect_instance, create_database, create_mysql_backup,
    create_mysql_instance, create_user, delete_user, detect_external_mysql_installations,
    discover_managed_mysql_installations, drop_database, grant_database_privileges,
    initialize_mysql_instance, is_init_interrupted, is_instance_initialized, list_databases,
    list_mysql_backups, list_users, managed_error_log_path, managed_my_ini_path,
    map_process_state as map_mysql_process_state, mysql_process_id, read_mysql_error_log_tail,
    restore_mysql_backup, set_default_mysql_runtime, start_managed_mysql, stop_managed_mysql,
    update_user_password, verify_instance_identity,
};
use localdev_php::{
    CaBundleImportResult, CaBundleInfo, EDITABLE_INI_KEYS, ExtensionToggle, IniUpdateResult,
    PhpBuildInfo, PhpCliSelection, PhpValidationReport, detect_external_php_installations,
    discover_managed_php_installations, ensure_managed_ini_from_template, get_composer_php_context,
    import_ca_bundle, inspect_managed_ca_bundle, parse_ini_directives, set_default_cli_php,
    update_managed_php_ini, validate_php_installation, wire_ca_bundle_into_php_ini,
};
use localdev_process::{ProcessDiagnostics, ProcessManager, ProcessSummary, RecoveryOutcome};
use localdev_runtime::{
    AvailableRuntimeOffer, ChecksumAlgorithm, DetectedArchive, DistributionSource,
    ExtractionLimits, ImportRuntimeRequest, MAX_CA_BUNDLE_DOWNLOAD_BYTES,
    MAX_COMPOSER_DOWNLOAD_BYTES, MAX_PHP_DOWNLOAD_BYTES, OfficialVendorGuide, RecoveryReport,
    RuntimeKind, RuntimeMetadata, ValidationReport, detect_downloaded_archives_in_dirs,
    discover_runtimes_from_disk, download_verified_file, fetch_ca_bundle_latest,
    fetch_composer_latest, fetch_php_latest_nts_x64, import_runtime_archive,
    list_registered_runtimes, official_vendor_guides, parse_runtime_filename,
    recover_interrupted_imports, remove_managed_runtime, validate_allowed_download_url,
    validate_runtime_installation,
};
use localdev_win::{
    OFFICIAL_MSVC_BUILD_TOOLS_URL, OFFICIAL_VC_REDIST_URL, PortConflictReport, PrerequisiteCheck,
    inspect_service_ports, run_prerequisite_checks,
};
use serde::Serialize;
use tauri::{Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

use crate::dev_server::{
    DevServerRegistry, ProjectServerStatus, get_project_dev_server_status,
    list_all_project_dev_servers, start_project_dev_server, stop_project_dev_server,
    validate_local_browser_url,
};
use crate::domains_ipc::{
    DomainApplyRequest, DomainStatusView, DomainValidationResult, HostsApplyResult,
    apply_hosts_diff_impl, build_domain_status_list, check_resolution_impl, list_backups_impl,
    preview_backup_restore_impl, preview_hosts_diff_impl, read_live_hosts_bytes,
    validate_domain_name_dto,
};
use crate::onboarding::{
    OnboardingCompleteResult, OnboardingStatus, build_onboarding_status, complete_onboarding_impl,
};
use crate::orchestrator::{
    StackOperationReport, StackStatus, active_managed_services, build_stack_status,
    clear_mysql_service_identity, execute_stack_start_all, execute_stack_stop_all,
    persist_service_identity, recover_persisted_services,
};
use crate::projects_ipc::{
    ProjectDbProvisionRequest, ProjectDetailView, ProjectEnvApplyRequest, ProjectHealthCheckResult,
    ProjectRegisterRequest, ProjectSummaryView, ProjectSyncVhostRequest, ProjectUnregisterRequest,
    ProjectUnregisterResult, build_terminal_launch_plan, check_project_health_impl,
    discover_project_impl, list_project_summaries_impl, project_detail_impl, register_project_impl,
    resolve_validated_project_folder, set_project_vhost_enabled_impl, spawn_project_terminal,
    sync_project_vhost_impl, unregister_project_impl,
};
use crate::tasks::{TaskRegistry, TaskSnapshot};
use localdev_core::{ProjectDbRow, ProjectUpdate, TaskStatus};
use localdev_domains::{
    DomainCheckResult, HelperOperation, HostsDiffPreview, HostsEntry, system_hosts_path,
};
use localdev_laravel::{
    ArtisanAction, ArtisanExecutionResult, CreateLaravelProjectRequest, CreateLaravelProjectResult,
    DbProvisionPreview, DbProvisionResult, EnvApplyResult, EnvDiffPreview, EnvEdit, EnvView,
    LaravelLogFile, LaravelLogTailResult, ProjectDiscoveryReport, ProvisionMysqlParams,
    SqliteConfigureResult, apply_env_updates, configure_project_sqlite, create_laravel_project,
    list_laravel_logs, preview_env_updates, preview_key_generate_env_diff,
    preview_project_db_provisioning, provision_project_mysql_db, read_env_view,
    read_laravel_log_tail, run_artisan_action,
};

const ALLOWED_EXTERNAL_URLS: &[&str] = &[
    OFFICIAL_MSVC_BUILD_TOOLS_URL,
    OFFICIAL_VC_REDIST_URL,
    "https://developer.microsoft.com/en-us/microsoft-edge/webview2/",
    "https://windows.php.net/",
    OFFICIAL_MYSQL_DOWNLOAD_URL,
    OFFICIAL_MYSQL_DOCS_URL,
    OFFICIAL_MYSQL_WINDOWS_DOCS_URL,
    OFFICIAL_MYSQL_LICENSE_URL,
    APACHE_LOUNGE_DOWNLOAD_URL,
    OFFICIAL_APACHE_HOME_URL,
    OFFICIAL_APACHE_WIN_DOCS_URL,
    OFFICIAL_APACHE_MOD_FCGID_DOCS_URL,
    OFFICIAL_APACHE_LICENSE_URL,
    OFFICIAL_COMPOSER_HOME_URL,
    OFFICIAL_COMPOSER_DOWNLOAD_URL,
    OFFICIAL_COMPOSER_PUBKEYS_URL,
    crate::phpmyadmin::OFFICIAL_PHPMYADMIN_HOME_URL,
];

pub struct AppState {
    db: Mutex<MetadataDb>,
    redactor: SecretRedactor,
    process_manager: ProcessManager,
    dev_server_registry: DevServerRegistry,
    stack_op_lock: tokio::sync::Mutex<()>,
    hosts_op_lock: tokio::sync::Mutex<()>,
    task_registry: TaskRegistry,
    allow_exit: AtomicBool,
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

#[derive(Debug, Serialize)]
pub struct ApacheOverview {
    pub managed: Vec<ApacheInstallation>,
    pub external: Vec<ApacheInstallation>,
    pub status: ApacheStatusSnapshot,
    pub config_settings: ApacheConfigSettings,
    pub fastcgi_report: Option<FastCgiValidationReport>,
}

#[derive(Debug, Serialize)]
pub struct MysqlOverview {
    pub managed: Vec<MysqlInstallation>,
    pub external: Vec<MysqlInstallation>,
    pub instances: Vec<MysqlInstanceSummary>,
    pub active_runtime_id: Option<String>,
    pub active_instance_id: Option<String>,
}

fn resolve_mysql_instance_and_info(
    paths: &StoragePaths,
    db: &MetadataDb,
    instance_id: &str,
) -> Result<(MysqlInstanceDbRow, MysqlBuildInfo), ApiError> {
    let row = db
        .get_mysql_instance(instance_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(MysqlError::InstanceNotFound(instance_id.to_string())))?;
    let managed = discover_managed_mysql_installations(paths, db).map_err(ApiError::from)?;
    let inst = managed
        .into_iter()
        .find(|m| m.id == row.runtime_id)
        .ok_or_else(|| ApiError::from(MysqlError::RuntimeNotFound(row.runtime_id.clone())))?;
    Ok((row, inst.info))
}

async fn summarize_mysql_instance(
    state: &AppState,
    paths: &StoragePaths,
    row: &MysqlInstanceDbRow,
    version: Option<String>,
) -> MysqlInstanceSummary {
    let proc_id = mysql_process_id(&row.id);
    let proc_summary = state
        .process_manager
        .diagnostics(&proc_id)
        .await
        .ok()
        .map(|d| d.summary);
    let data_path = PathBuf::from(&row.data_dir);
    let initialized = is_instance_initialized(&data_path);
    let interrupted = is_init_interrupted(&data_path);
    let has_root_cred = row.credential_ref.is_some();

    let (mysql_state, pid, db_healthy, last_health_message) = match &proc_summary {
        Some(s) => (
            map_mysql_process_state(s.state),
            s.identity.as_ref().map(|i| i.pid),
            s.state == localdev_process::ProcessState::Healthy,
            s.last_health.as_ref().map(|h| h.message.clone()),
        ),
        None if interrupted => (
            MysqlState::Failed,
            None,
            false,
            Some("Interrupted init".into()),
        ),
        None if !initialized => (MysqlState::Uninitialized, None, false, None),
        None if managed_my_ini_path(paths, &row.id).is_file() => {
            (MysqlState::Configured, None, false, None)
        }
        None => (MysqlState::Installed, None, false, None),
    };

    MysqlInstanceSummary {
        id: row.id.clone(),
        runtime_id: row.runtime_id.clone(),
        version,
        data_dir: row.data_dir.clone(),
        config_path: managed_my_ini_path(paths, &row.id).display().to_string(),
        error_log_path: managed_error_log_path(paths, &row.id).display().to_string(),
        bind_address: row.bind_address.clone(),
        port: row.port,
        initialized,
        initialization_interrupted: interrupted,
        has_root_credential: has_root_cred,
        state: mysql_state,
        pid,
        db_healthy,
        last_health_message,
        process: proc_summary,
    }
}

fn default_apache_settings(settings: &AppSettings, paths: &StoragePaths) -> ApacheConfigSettings {
    let doc_root = settings
        .apache_document_root
        .clone()
        .unwrap_or_else(|| paths.apache_htdocs_dir().display().to_string());
    let mut cfg = ApacheConfigSettings::default_for_root(doc_root);
    cfg.bind_address = settings.bind_address.clone();
    cfg.port = settings.apache_port;
    cfg.fastcgi_enabled = settings.apache_fastcgi_enabled;
    cfg.php_runtime_id = settings.apache_php_runtime_id.clone();
    cfg
}

fn resolve_active_apache_info(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<(AppSettings, ApacheBuildInfo), ApiError> {
    let settings = db.get_settings().map_err(ApiError::from)?;
    let Some(ref active_id) = settings.default_apache_runtime_id else {
        return Err(ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "No active managed Apache runtime is selected.",
        )
        .with_remediation("Import an Apache 2.4 Win64 archive and select it as active first."));
    };
    let managed = discover_managed_apache_installations(paths, db).map_err(ApiError::from)?;
    let inst = managed
        .into_iter()
        .find(|m| m.id == *active_id)
        .ok_or_else(|| ApiError::from(ApacheError::NotFound(active_id.clone())))?;
    Ok((settings, inst.info))
}

async fn build_apache_status(
    state: &AppState,
    paths: &StoragePaths,
    settings: &AppSettings,
    active_info: Option<&ApacheBuildInfo>,
) -> ApacheStatusSnapshot {
    let proc_summary = state
        .process_manager
        .diagnostics(APACHE_PROCESS_ID)
        .await
        .ok()
        .map(|d| d.summary);
    let conf_path = managed_httpd_conf_path(paths);
    let doc_root = settings
        .apache_document_root
        .clone()
        .unwrap_or_else(|| paths.apache_htdocs_dir().display().to_string());

    let (apache_state, pid, http_healthy, last_health_message) = match &proc_summary {
        Some(s) => (
            map_process_state(s.state),
            s.identity.as_ref().map(|i| i.pid),
            s.state == localdev_process::ProcessState::Healthy,
            s.last_health.as_ref().map(|h| h.message.clone()),
        ),
        None => {
            let st = if active_info.is_none() {
                ApacheState::NotInstalled
            } else if conf_path.is_file() {
                ApacheState::Configured
            } else {
                ApacheState::Installed
            };
            (st, None, false, None)
        }
    };

    ApacheStatusSnapshot {
        state: apache_state,
        active_runtime_id: settings.default_apache_runtime_id.clone(),
        version: active_info.map(|i| i.version.clone()),
        httpd_exe: active_info.map(|i| i.httpd_exe.clone()),
        server_root: active_info.map(|i| i.server_root.clone()),
        config_path: conf_path.display().to_string(),
        bind_address: settings.bind_address.clone(),
        port: settings.apache_port,
        document_root: doc_root,
        fastcgi_enabled: settings.apache_fastcgi_enabled,
        selected_php_runtime_id: settings.apache_php_runtime_id.clone(),
        selected_php_cgi: None,
        pid,
        http_healthy,
        last_health_message,
        process: proc_summary,
    }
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
    // Validate BEFORE touching the filesystem so rejected data_root values never create directories.
    settings.validate().map_err(ApiError::from)?;
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let paths = StoragePaths::from_env_with_data_root(PathBuf::from(&settings.data_root))
        .map_err(ApiError::from)?;
    let existing = inspect_data_root(paths.data_root());
    if let Some(marker_err) = existing.marker_error {
        return Err(
            ApiError::new(ErrorCode::ConfigError, marker_err).with_remediation(
                "Inspect or back up .localdev-root.json before changing Data Root.",
            ),
        );
    }
    paths.ensure_layout().map_err(ApiError::from)?;
    let root_id = uuid::Uuid::new_v4().to_string();
    write_data_root_marker(paths.data_root(), env!("CARGO_PKG_VERSION"), &root_id)
        .map_err(ApiError::from)?;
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
async fn onboarding_get_status(state: State<'_, AppState>) -> Result<OnboardingStatus, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        build_onboarding_status(&paths, &db)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
fn onboarding_inspect_data_root(path: String) -> Result<DataRootInspection, ApiError> {
    Ok(inspect_data_root(Path::new(path.trim())))
}

#[tauri::command]
async fn onboarding_complete(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    data_root: String,
    use_existing: bool,
) -> Result<OnboardingCompleteResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let active = active_managed_services(&state.process_manager).await;
    let (prev_root, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (settings.data_root, paths.metadata_db_path())
    };
    let changing_root = !localdev_core::paths::normalize_path_key(Path::new(data_root.trim())).eq(
        &localdev_core::paths::normalize_path_key(Path::new(&prev_root)),
    );
    if changing_root && !active.is_empty() {
        return Err(ApiError::new(
            ErrorCode::Conflict,
            format!(
                "Cannot change Data Root while managed services are running ({}).",
                active.join(", ")
            ),
        )
        .with_remediation("Stop all managed services first, then retry Data Root setup."));
    }

    let result = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        complete_onboarding_impl(&mut db, data_root, use_existing)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    // Auto-provision bundled PHP + Composer + CA bundle into the newly connected Data Root.
    let res_dir = app.path().resource_dir().ok();
    if let Some(bundle_dir) = crate::bundled::resolve_bundled_runtimes_dir(res_dir.as_deref())
        && let Ok(paths) =
            StoragePaths::from_env_with_data_root(PathBuf::from(&result.settings.data_root))
    {
        let app_handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Ok(db) = MetadataDb::open(&paths.metadata_db_path()) {
                let rep = crate::bundled::provision_bundled_runtimes_from_dir(
                    &bundle_dir,
                    &paths,
                    &db,
                    try_wire_ca_into_php,
                );
                if !rep.provisioned.is_empty() {
                    tracing::info!(provisioned = ?rep.provisioned, "Provisioned bundled runtimes after onboarding");
                    let _ = app_handle.emit("localdev://bundled-ready", rep.provisioned);
                }
                if !rep.errors.is_empty() {
                    tracing::warn!(errors = ?rep.errors, "Bundled runtime provisioning reported errors");
                }
            }
        });
    }
    Ok(result)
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

/// Rejects new service start/restart/reload operations once shutdown has been authorized
/// (`allow_exit == true`), closing the narrow window between releasing `stack_op_lock` and
/// process teardown (M1.2-R1). Must be called while holding `stack_op_lock`.
fn ensure_not_shutting_down(allow_exit: &AtomicBool, action: &str) -> Result<(), ApiError> {
    if allow_exit.load(Ordering::SeqCst) {
        return Err(ApiError::new(
            ErrorCode::Cancelled,
            format!("Cannot {action}: LocalDev Studio shutdown has already been authorized."),
        ));
    }
    Ok(())
}

#[tauri::command]
async fn process_start(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start process")?;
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
    let _op_guard = state.stack_op_lock.lock().await;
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
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "restart process")?;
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
fn runtime_detect_downloads(state: State<'_, AppState>) -> Vec<DetectedArchive> {
    let cache_dir = state.db.lock().ok().and_then(|db| {
        current_paths(&db)
            .ok()
            .map(|(_, p)| p.cache_downloads_dir())
    });
    let user_dl = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads"));

    let mut dirs: Vec<(&Path, &str)> = Vec::new();
    if let Some(ref c) = cache_dir {
        dirs.push((c.as_path(), "cache"));
    }
    if let Some(ref u) = user_dl {
        dirs.push((u.as_path(), "Downloads"));
    }
    detect_downloaded_archives_in_dirs(&dirs)
}

fn try_wire_ca_into_php(paths: &StoragePaths, db: &MetadataDb, runtime_id: &str) -> bool {
    let bundle = inspect_managed_ca_bundle(paths);
    if !bundle.exists {
        return false;
    }
    let Ok(phps) = discover_managed_php_installations(paths, db) else {
        return false;
    };
    let Some(php) = phps
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(runtime_id))
    else {
        return false;
    };
    let Some(install_dir) = PathBuf::from(&php.executable_path)
        .parent()
        .map(PathBuf::from)
    else {
        return false;
    };
    let Ok(ini_path) = ensure_managed_ini_from_template(paths, runtime_id, &install_dir) else {
        return false;
    };
    wire_ca_bundle_into_php_ini(
        paths,
        runtime_id,
        Path::new(&php.executable_path),
        &ini_path,
        Path::new(&bundle.path),
    )
    .is_ok()
}

#[derive(Debug, Serialize)]
pub struct QuickInstallResult {
    pub offer_kind: String,
    pub runtime_id: String,
    pub version: String,
    pub set_as_default: bool,
    pub ca_wired: bool,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct CoreBundleInstallResult {
    pub php_runtime_id: Option<String>,
    pub composer_runtime_id: Option<String>,
    pub ca_bundle_certs: Option<usize>,
    pub ca_wired: bool,
    pub installed_items: Vec<String>,
    pub skipped_items: Vec<String>,
    pub message: String,
}

fn install_downloaded_offer_blocking(
    paths: &StoragePaths,
    db: &MetadataDb,
    offer: &AvailableRuntimeOffer,
    dl_str: String,
) -> Result<QuickInstallResult, ApiError> {
    let mut settings = db.get_settings().map_err(ApiError::from)?;
    match offer.offer_kind.as_str() {
        "ca_bundle" => {
            let imported = import_ca_bundle(
                paths,
                Path::new(&dl_str),
                Some(&offer.expected_checksum),
                &CancellationToken::new(),
            )
            .map_err(ApiError::from)?;
            let mut ca_wired = false;
            if let Some(ref php_id) = settings.default_php_runtime_id {
                ca_wired = try_wire_ca_into_php(paths, db, php_id);
            }
            Ok(QuickInstallResult {
                offer_kind: "ca_bundle".into(),
                runtime_id: "cacert".into(),
                version: format!("{} certs", imported.certificate_count),
                set_as_default: false,
                ca_wired,
                message: if ca_wired {
                    format!(
                        "Installed CA bundle ({} certs) and wired into active PHP.",
                        imported.certificate_count
                    )
                } else {
                    format!(
                        "Installed CA bundle ({} certs). It will be wired once PHP is installed.",
                        imported.certificate_count
                    )
                },
            })
        }
        "php" => {
            let req = ImportRuntimeRequest {
                id: offer.id.clone(),
                kind: RuntimeKind::Php,
                version: offer.version.clone(),
                arch: localdev_runtime::RuntimeArch::X64,
                archive_path: dl_str,
                signature_path: None,
                checksum_algorithm: ChecksumAlgorithm::Sha256,
                expected_checksum: Some(offer.expected_checksum.clone()),
                allow_unverified: false,
                required_relative_files: vec![],
                notes: Some(offer.notes.clone()),
                source: DistributionSource::OfficialGuide,
            };
            let cancel = CancellationToken::new();
            let meta =
                import_runtime_archive(paths, db, &req, &ExtractionLimits::default(), &cancel)
                    .map_err(ApiError::from)?;
            let mut set_as_default = false;
            if settings.default_php_runtime_id.is_none() {
                settings.default_php_runtime_id = Some(meta.id.clone());
                db.save_settings(&settings).map_err(ApiError::from)?;
                set_as_default = true;
            }
            let ca_wired = try_wire_ca_into_php(paths, db, &meta.id);
            Ok(QuickInstallResult {
                offer_kind: "php".into(),
                runtime_id: meta.id.clone(),
                version: meta.version.clone(),
                set_as_default,
                ca_wired,
                message: format!(
                    "Installed PHP {} (SHA-256 verified){}.",
                    meta.version,
                    if set_as_default {
                        " and set as default"
                    } else {
                        ""
                    }
                ),
            })
        }
        "composer" => {
            let req = ImportRuntimeRequest {
                id: offer.id.clone(),
                kind: RuntimeKind::Composer,
                version: offer.version.clone(),
                arch: localdev_runtime::RuntimeArch::X64,
                archive_path: dl_str,
                signature_path: None,
                checksum_algorithm: ChecksumAlgorithm::Sha256,
                expected_checksum: Some(offer.expected_checksum.clone()),
                allow_unverified: false,
                required_relative_files: vec![],
                notes: Some(offer.notes.clone()),
                source: DistributionSource::OfficialGuide,
            };
            let cancel = CancellationToken::new();
            let meta =
                import_runtime_archive(paths, db, &req, &ExtractionLimits::default(), &cancel)
                    .map_err(ApiError::from)?;
            let mut set_as_default = false;
            if settings.default_composer_runtime_id.is_none() {
                settings.default_composer_runtime_id = Some(meta.id.clone());
                db.save_settings(&settings).map_err(ApiError::from)?;
                set_as_default = true;
            }
            Ok(QuickInstallResult {
                offer_kind: "composer".into(),
                runtime_id: meta.id.clone(),
                version: meta.version.clone(),
                set_as_default,
                ca_wired: false,
                message: format!(
                    "Installed Composer {} (SHA-256 verified){}.",
                    meta.version,
                    if set_as_default {
                        " and set as default"
                    } else {
                        ""
                    }
                ),
            })
        }
        other => Err(ApiError::new(
            ErrorCode::ValidationFailed,
            format!("Unsupported automated download kind '{other}'."),
        )),
    }
}

#[tauri::command]
async fn runtime_install_core_bundle(
    state: State<'_, AppState>,
    confirmed: bool,
) -> Result<CoreBundleInstallResult, ApiError> {
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit user confirmation is required before downloading runtimes.",
        ));
    }

    let (paths, db_path, has_php, has_comp, has_ca, existing_php_id, existing_comp_id) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let php_list = discover_managed_php_installations(&paths, &db).unwrap_or_default();
        let comp_list = discover_managed_composers(&paths, &db, None).unwrap_or_default();
        let ca = inspect_managed_ca_bundle(&paths);
        let php_id = settings
            .default_php_runtime_id
            .or_else(|| php_list.first().and_then(|p| p.runtime_id.clone()));
        let comp_id = settings
            .default_composer_runtime_id
            .or_else(|| comp_list.first().map(|c| c.id.clone()));
        (
            paths.clone(),
            paths.metadata_db_path(),
            !php_list.is_empty(),
            !comp_list.is_empty(),
            ca.exists && ca.certificate_count > 0,
            php_id,
            comp_id,
        )
    };

    let mut installed_items = Vec::new();
    let mut skipped_items = Vec::new();
    let mut php_runtime_id = existing_php_id;
    let mut composer_runtime_id = existing_comp_id;
    let mut ca_bundle_certs: Option<usize> = None;

    if has_php && has_comp && has_ca {
        let ca_wired = if let Some(ref pid) = php_runtime_id {
            let db_p = db_path.clone();
            let paths_c = paths.clone();
            let pid_c = pid.clone();
            tokio::task::spawn_blocking(move || {
                MetadataDb::open(&db_p)
                    .ok()
                    .is_some_and(|db| try_wire_ca_into_php(&paths_c, &db, &pid_c))
            })
            .await
            .unwrap_or(false)
        } else {
            false
        };
        return Ok(CoreBundleInstallResult {
            php_runtime_id,
            composer_runtime_id,
            ca_bundle_certs,
            ca_wired,
            installed_items,
            skipped_items: vec!["php".into(), "composer".into(), "ca_bundle".into()],
            message: "PHP, Composer, and CA bundle are already installed and ready.".into(),
        });
    }

    let (php_res, comp_res, ca_res) = tokio::join!(
        async {
            if has_php {
                None
            } else {
                Some(fetch_php_latest_nts_x64().await)
            }
        },
        async {
            if has_comp {
                None
            } else {
                Some(fetch_composer_latest().await)
            }
        },
        async {
            if has_ca {
                None
            } else {
                Some(fetch_ca_bundle_latest().await)
            }
        },
    );

    if has_ca {
        skipped_items.push("ca_bundle".into());
    } else if let Some(ca_offer_res) = ca_res {
        let ca_offer = ca_offer_res.map_err(ApiError::from)?;
        let dest = paths.cache_downloads_dir().join(&ca_offer.filename);
        let dl = download_verified_file(
            &ca_offer.download_url,
            &dest,
            &ca_offer.expected_checksum,
            MAX_CA_BUNDLE_DOWNLOAD_BYTES,
        )
        .await
        .map_err(ApiError::from)?;
        let dl_str = dl.display().to_string();
        let paths_c = paths.clone();
        let imported = tokio::task::spawn_blocking(move || {
            import_ca_bundle(
                &paths_c,
                Path::new(&dl_str),
                Some(&ca_offer.expected_checksum),
                &CancellationToken::new(),
            )
            .map_err(ApiError::from)
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
        ca_bundle_certs = Some(imported.certificate_count);
        installed_items.push(format!("CA Bundle ({} certs)", imported.certificate_count));
    }

    if has_php {
        skipped_items.push("php".into());
    } else if let Some(php_offer_res) = php_res {
        let php_offer = php_offer_res.map_err(ApiError::from)?;
        let dest = paths.cache_downloads_dir().join(&php_offer.filename);
        let dl = download_verified_file(
            &php_offer.download_url,
            &dest,
            &php_offer.expected_checksum,
            MAX_PHP_DOWNLOAD_BYTES,
        )
        .await
        .map_err(ApiError::from)?;
        let dl_str = dl.display().to_string();
        let db_p = db_path.clone();
        let paths_c = paths.clone();
        let res = tokio::task::spawn_blocking(move || {
            let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
            install_downloaded_offer_blocking(&paths_c, &db, &php_offer, dl_str)
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
        php_runtime_id = Some(res.runtime_id);
        installed_items.push(format!("PHP {}", res.version));
    }

    if has_comp {
        skipped_items.push("composer".into());
    } else if let Some(comp_offer_res) = comp_res {
        let comp_offer = comp_offer_res.map_err(ApiError::from)?;
        let dest = paths.cache_downloads_dir().join(&comp_offer.filename);
        let dl = download_verified_file(
            &comp_offer.download_url,
            &dest,
            &comp_offer.expected_checksum,
            MAX_COMPOSER_DOWNLOAD_BYTES,
        )
        .await
        .map_err(ApiError::from)?;
        let dl_str = dl.display().to_string();
        let db_p = db_path.clone();
        let paths_c = paths.clone();
        let res = tokio::task::spawn_blocking(move || {
            let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
            install_downloaded_offer_blocking(&paths_c, &db, &comp_offer, dl_str)
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
        composer_runtime_id = Some(res.runtime_id);
        installed_items.push(format!("Composer {}", res.version));
    }

    let ca_wired = if let Some(ref pid) = php_runtime_id {
        let db_p = db_path.clone();
        let paths_c = paths.clone();
        let pid_c = pid.clone();
        tokio::task::spawn_blocking(move || {
            MetadataDb::open(&db_p)
                .ok()
                .is_some_and(|db| try_wire_ca_into_php(&paths_c, &db, &pid_c))
        })
        .await
        .unwrap_or(false)
    } else {
        false
    };

    let msg = format!(
        "Installed {}{}. Ready to create Laravel projects (SQLite works immediately).",
        installed_items.join(", "),
        if ca_wired {
            " and configured HTTPS certificates"
        } else {
            ""
        }
    );
    Ok(CoreBundleInstallResult {
        php_runtime_id,
        composer_runtime_id,
        ca_bundle_certs,
        ca_wired,
        installed_items,
        skipped_items,
        message: msg,
    })
}

#[tauri::command]
async fn runtime_fetch_official_offers() -> Result<Vec<AvailableRuntimeOffer>, ApiError> {
    let mut offers = Vec::new();
    let (php, comp, ca) = tokio::join!(
        fetch_php_latest_nts_x64(),
        fetch_composer_latest(),
        fetch_ca_bundle_latest()
    );
    if let Ok(p) = php {
        offers.push(p);
    }
    if let Ok(c) = comp {
        offers.push(c);
    }
    if let Ok(b) = ca {
        offers.push(b);
    }
    if offers.is_empty() {
        return Err(ApiError::new(
            ErrorCode::IoError,
            "Could not reach official runtime feeds (windows.php.net, getcomposer.org, curl.se).",
        )
        .with_remediation(
            "Check your internet connection or use offline archive import under 'Import Archive'.",
        ));
    }
    Ok(offers)
}

#[tauri::command]
async fn runtime_download_and_install(
    state: State<'_, AppState>,
    offer: AvailableRuntimeOffer,
    confirmed: bool,
) -> Result<QuickInstallResult, ApiError> {
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit user confirmation is required before downloading a runtime.",
        ));
    }
    validate_allowed_download_url(&offer.download_url).map_err(ApiError::from)?;
    let max_bytes = match offer.offer_kind.as_str() {
        "php" => MAX_PHP_DOWNLOAD_BYTES,
        "composer" => MAX_COMPOSER_DOWNLOAD_BYTES,
        "ca_bundle" => MAX_CA_BUNDLE_DOWNLOAD_BYTES,
        other => {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Unsupported automated download kind '{other}'."),
            ));
        }
    };
    if offer.filename.contains("..")
        || offer.filename.contains('/')
        || offer.filename.contains('\\')
    {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Invalid offer filename.",
        ));
    }

    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };

    let dest_path = paths.cache_downloads_dir().join(&offer.filename);
    let downloaded_path = download_verified_file(
        &offer.download_url,
        &dest_path,
        &offer.expected_checksum,
        max_bytes,
    )
    .await
    .map_err(ApiError::from)?;

    let dl_str = downloaded_path.display().to_string();
    let offer_clone = offer.clone();
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        install_downloaded_offer_blocking(&paths, &db, &offer_clone, dl_str)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn runtime_import_detected_archive(
    state: State<'_, AppState>,
    archive_path: String,
    allow_unverified: bool,
) -> Result<QuickInstallResult, ApiError> {
    let target = PathBuf::from(&archive_path);
    let filename = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ApiError::new(ErrorCode::ValidationFailed, "Invalid archive filename."))?
        .to_string();
    let parsed = parse_runtime_filename(&filename).ok_or_else(|| {
        ApiError::new(
            ErrorCode::ValidationFailed,
            format!("Could not recognize runtime metadata from filename '{filename}'."),
        )
        .with_remediation("Use the 'Import Archive' tab to specify Type, ID, and Version manually.")
    })?;
    let version = parsed.version.unwrap_or_else(|| "local".into());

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
        let mut settings = db.get_settings().map_err(ApiError::from)?;
        let req = ImportRuntimeRequest {
            id: parsed.suggested_id.clone(),
            kind: parsed.kind,
            version: version.clone(),
            arch: parsed.arch,
            archive_path,
            signature_path: None,
            checksum_algorithm: ChecksumAlgorithm::Sha256,
            expected_checksum: None,
            allow_unverified,
            required_relative_files: vec![],
            notes: Some("Imported from Downloads via Quick Setup.".into()),
            source: DistributionSource::LocalImport,
        };
        let cancel = CancellationToken::new();
        let meta = import_runtime_archive(&paths, &db, &req, &ExtractionLimits::default(), &cancel)
            .map_err(ApiError::from)?;
        let mut set_as_default = false;
        match meta.kind {
            RuntimeKind::Php if settings.default_php_runtime_id.is_none() => {
                settings.default_php_runtime_id = Some(meta.id.clone());
                db.save_settings(&settings).map_err(ApiError::from)?;
                set_as_default = true;
            }
            RuntimeKind::Composer if settings.default_composer_runtime_id.is_none() => {
                settings.default_composer_runtime_id = Some(meta.id.clone());
                db.save_settings(&settings).map_err(ApiError::from)?;
                set_as_default = true;
            }
            RuntimeKind::Apache if settings.default_apache_runtime_id.is_none() => {
                settings.default_apache_runtime_id = Some(meta.id.clone());
                db.save_settings(&settings).map_err(ApiError::from)?;
                set_as_default = true;
            }
            RuntimeKind::Mysql if settings.default_mysql_runtime_id.is_none() => {
                settings.default_mysql_runtime_id = Some(meta.id.clone());
                db.save_settings(&settings).map_err(ApiError::from)?;
                set_as_default = true;
            }
            _ => {}
        }
        Ok(QuickInstallResult {
            offer_kind: meta.kind.as_str().into(),
            runtime_id: meta.id.clone(),
            version: meta.version.clone(),
            set_as_default,
            ca_wired: false,
            message: format!(
                "Imported {} ({}){}.",
                meta.id,
                meta.version,
                if set_as_default {
                    " and set as default"
                } else {
                    ""
                }
            ),
        })
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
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
    task_id: Option<String>,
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

    let data_root_for_action = paths.data_root().to_path_buf();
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

    let (snap, cancel, mut guard) = state
        .task_registry
        .start_task(
            task_id.as_deref(),
            "composer",
            None,
            &format!("Composer action: {:?}", action),
            None,
        )
        .await?;

    let result = run_composer_action_with_root(
        &ctx,
        &cfg,
        &action,
        wd.as_deref(),
        Some(&data_root_for_action),
        timeout,
        &redactor,
        &cancel,
    )
    .await;

    match result {
        Ok(res) => {
            let status = if res.succeeded {
                TaskStatus::Succeeded
            } else {
                TaskStatus::Failed
            };
            let err_msg = (!res.succeeded).then(|| {
                res.stderr_lines
                    .last()
                    .cloned()
                    .unwrap_or_else(|| format!("Composer exited with code {:?}", res.exit_code))
            });
            state
                .task_registry
                .finish_task(&snap.id, status, err_msg.as_deref(), Some(&mut guard))
                .await;
            Ok(res)
        }
        Err(err) => {
            let status = if matches!(err, ComposerError::Cancelled) {
                TaskStatus::Cancelled
            } else {
                TaskStatus::Failed
            };
            let api_err = ApiError::from(err);
            state
                .task_registry
                .finish_task(&snap.id, status, Some(&api_err.message), Some(&mut guard))
                .await;
            Err(api_err)
        }
    }
}

#[tauri::command]
async fn composer_cancel_action(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<bool, ApiError> {
    state.task_registry.cancel_task(&task_id).await
}

#[tauri::command]
async fn task_list(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<TaskSnapshot>, ApiError> {
    Ok(state.task_registry.list_tasks(limit).await)
}

#[tauri::command]
async fn task_cancel(state: State<'_, AppState>, task_id: String) -> Result<bool, ApiError> {
    state.task_registry.cancel_task(&task_id).await
}

#[tauri::command]
async fn apache_list_installations(state: State<'_, AppState>) -> Result<ApacheOverview, ApiError> {
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path)
    };

    let settings_for_task = settings.clone();
    let (managed, external, fastcgi_report) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let managed = discover_managed_apache_installations(&paths, &db).map_err(ApiError::from)?;
        let external = detect_external_apache_installations();
        let active_info = settings_for_task
            .default_apache_runtime_id
            .as_deref()
            .and_then(|id| managed.iter().find(|m| m.id == id))
            .map(|m| &m.info);

        let fcgid_report = if let (Some(ap), Some(php_id)) = (
            active_info,
            settings_for_task.apache_php_runtime_id.as_deref(),
        ) {
            let phps = discover_managed_php_installations(&paths, &db).unwrap_or_default();
            phps.iter()
                .find(|p| p.runtime_id.as_deref() == Some(php_id))
                .map(|php| validate_fastcgi_integration(ap, None, php))
        } else {
            None
        };
        Ok::<_, ApiError>((managed, external, fcgid_report))
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache discovery task failed: {e}"),
        )
    })??;

    let (_, paths_for_status) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let active_info = settings
        .default_apache_runtime_id
        .as_deref()
        .and_then(|id| managed.iter().find(|m| m.id == id))
        .map(|m| &m.info);
    let mut status = build_apache_status(&state, &paths_for_status, &settings, active_info).await;
    if let Some(ref fc) = fastcgi_report {
        status.selected_php_cgi = fc.php_cgi_exe.clone();
    }
    let config_settings = default_apache_settings(&settings, &paths_for_status);

    Ok(ApacheOverview {
        managed,
        external,
        status,
        config_settings,
        fastcgi_report,
    })
}

#[tauri::command]
async fn apache_get_diagnostics(state: State<'_, AppState>) -> Result<ApacheDiagnostics, ApiError> {
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path)
    };

    let settings_for_task = settings.clone();
    let (active_info, loaded_modules, vhost_dump, syntax_ok, syntax_output, fastcgi) =
        tokio::task::spawn_blocking(move || {
            let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
            let managed = discover_managed_apache_installations(&paths, &db).unwrap_or_default();
            let active_info = settings_for_task
                .default_apache_runtime_id
                .as_deref()
                .and_then(|id| managed.iter().find(|m| m.id == id))
                .map(|m| m.info.clone());
            let conf_path = managed_httpd_conf_path(&paths);

            let (loaded_modules, vhost_dump, syntax_ok, syntax_output) = if let Some(ref ap) =
                active_info
                && conf_path.is_file()
            {
                let (ok_t, out_t) =
                    run_httpd_check(&PathBuf::from(&ap.httpd_exe), &conf_path, "-t")
                        .unwrap_or((false, "Failed to invoke httpd.exe -t".into()));
                let (_, out_m) = run_httpd_check(&PathBuf::from(&ap.httpd_exe), &conf_path, "-M")
                    .unwrap_or((false, String::new()));
                let (_, out_s) = run_httpd_check(&PathBuf::from(&ap.httpd_exe), &conf_path, "-S")
                    .unwrap_or((false, String::new()));
                (parse_loaded_modules(&out_m), out_s, ok_t, out_t)
            } else {
                (
                    Vec::new(),
                    String::new(),
                    false,
                    "No active managed Apache configuration yet.".into(),
                )
            };

            let fastcgi = if let (Some(ap), Some(php_id)) = (
                active_info.as_ref(),
                settings_for_task.apache_php_runtime_id.as_deref(),
            ) {
                let phps = discover_managed_php_installations(&paths, &db).unwrap_or_default();
                phps.iter()
                    .find(|p| p.runtime_id.as_deref() == Some(php_id))
                    .map(|php| validate_fastcgi_integration(ap, None, php))
            } else {
                None
            };

            Ok::<_, ApiError>((
                active_info,
                loaded_modules,
                vhost_dump,
                syntax_ok,
                syntax_output,
                fastcgi,
            ))
        })
        .await
        .map_err(|e| {
            ApiError::new(
                ErrorCode::InternalError,
                format!("Apache diagnostics failed: {e}"),
            )
        })??;

    let (_, paths_for_status) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let status =
        build_apache_status(&state, &paths_for_status, &settings, active_info.as_ref()).await;

    Ok(ApacheDiagnostics {
        status,
        loaded_modules,
        vhost_dump,
        syntax_ok,
        syntax_output,
        orphan_php_cgi_pids: Vec::new(),
        fastcgi,
    })
}

#[tauri::command]
async fn apache_set_active_version(
    state: State<'_, AppState>,
    runtime_id: Option<String>,
) -> Result<Option<String>, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        set_default_apache(&db, runtime_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache selection failed: {e}"),
        )
    })?
}

#[tauri::command]
async fn apache_validate_config(
    state: State<'_, AppState>,
) -> Result<ApacheConfigUpdateResult, ApiError> {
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
        let (_, info) = resolve_active_apache_info(&paths, &db)?;
        let conf_path = managed_httpd_conf_path(&paths);
        if !conf_path.is_file() {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                "Managed Apache httpd.conf has not been generated yet.",
            ));
        }
        let (ok, out) = run_httpd_check(&PathBuf::from(&info.httpd_exe), &conf_path, "-t")
            .map_err(ApiError::from)?;
        if !ok {
            return Err(ApiError::from(ApacheError::ConfigValidationFailed(out)));
        }
        Ok(ApacheConfigUpdateResult {
            config_path: conf_path.display().to_string(),
            fcgid_config_path: None,
            backup_path: None,
            validation_output: out,
        })
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache validation failed: {e}"),
        )
    })?
}

#[tauri::command]
async fn apache_update_config(
    state: State<'_, AppState>,
    config: ApacheConfigSettings,
) -> Result<ApacheConfigUpdateResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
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
        let (mut settings, info) = resolve_active_apache_info(&paths, &db)?;
        let _ = ensure_default_web_assets(&paths).map_err(ApiError::from)?;

        let php_info = if config.fastcgi_enabled {
            let php_id = config.php_runtime_id.as_deref().ok_or_else(|| {
                ApiError::from(ApacheError::FastCgiIncompatible(
                    "Select a managed PHP NTS runtime before enabling FastCGI.".into(),
                ))
            })?;
            let phps = discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
            let found = phps
                .into_iter()
                .find(|p| p.runtime_id.as_deref() == Some(php_id))
                .ok_or_else(|| {
                    ApiError::from(ApacheError::FastCgiIncompatible(format!(
                        "Managed PHP runtime '{php_id}' not found."
                    )))
                })?;
            Some(found)
        } else {
            None
        };

        let result = apply_managed_apache_config(&paths, &info, &config, php_info.as_ref())
            .map_err(ApiError::from)?;

        settings.bind_address = config.bind_address;
        settings.apache_port = config.port;
        settings.apache_fastcgi_enabled = config.fastcgi_enabled;
        settings.apache_php_runtime_id = config.php_runtime_id;
        settings.apache_document_root = Some(config.document_root);
        db.save_settings(&settings).map_err(ApiError::from)?;
        Ok(result)
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("Apache config update failed: {e}"),
        )
    })?
}

#[tauri::command]
async fn apache_validate_fastcgi(
    state: State<'_, AppState>,
    php_runtime_id: String,
    fcgid_module_path: Option<String>,
) -> Result<FastCgiValidationReport, ApiError> {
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
        let (_, info) = resolve_active_apache_info(&paths, &db)?;
        let phps = discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
        let php = phps
            .into_iter()
            .find(|p| p.runtime_id.as_deref() == Some(php_runtime_id.as_str()))
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Managed PHP runtime '{php_runtime_id}' not found."),
                )
            })?;
        let fcgid_buf = fcgid_module_path
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        Ok(validate_fastcgi_integration(
            &info,
            fcgid_buf.as_deref(),
            &php,
        ))
    })
    .await
    .map_err(|e| {
        ApiError::new(
            ErrorCode::InternalError,
            format!("FastCGI validation failed: {e}"),
        )
    })?
}

async fn apache_start_inner(state: &AppState) -> Result<ProcessSummary, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let db_path_persist = db_path.clone();
    let (settings, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_active_apache_info(&paths, &db)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let conf_path = managed_httpd_conf_path(&paths);
    if !conf_path.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "Configure Apache before starting it (managed httpd.conf missing).",
        ));
    }
    let summary = start_managed_apache(
        &state.process_manager,
        &info,
        &conf_path,
        &settings.bind_address,
        settings.apache_port,
    )
    .await
    .map_err(ApiError::from)?;

    // Persist PID/creation-time/exe/config identity for crash recovery (HIGH-22 / M1-R3).
    if let Some(ref ident) = summary.identity {
        let pid = ident.pid;
        let rt_id = info.runtime_id.clone().unwrap_or_else(|| "apache".into());
        let bind_c = settings.bind_address.clone();
        let port = settings.apache_port;
        let exe_c = PathBuf::from(&info.httpd_exe);
        let conf_c = conf_path.clone();
        let persist_res = tokio::task::spawn_blocking(move || {
            let mut db = MetadataDb::open(&db_path_persist).map_err(|e| e.to_string())?;
            persist_service_identity(
                &mut db, "apache", &rt_id, &bind_c, port, pid, &exe_c, &conf_c, None,
            )
        })
        .await;
        match persist_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "Apache started but identity persistence failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache started (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}"
                    ),
                ));
            }
            Err(e) => {
                tracing::warn!(error = %e, "Apache identity persistence task failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache started (PID {pid}) and remains running, but the crash-recovery persistence task failed: {e}"
                    ),
                ));
            }
        }
    }
    Ok(summary)
}

/// Validates managed `httpd.conf` exists and passes `httpd.exe -t` BEFORE stopping a healthy
/// Apache instance during restart (M1-R10).
fn preflight_apache_restart(httpd_exe: &Path, conf_path: &Path) -> Result<(), ApiError> {
    if !conf_path.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "Configure Apache before restarting it (managed httpd.conf missing).",
        ));
    }
    let (ok, out) = run_httpd_check(httpd_exe, conf_path, "-t").map_err(ApiError::from)?;
    if !ok {
        return Err(ApiError::from(ApacheError::ConfigValidationFailed(out)));
    }
    Ok(())
}

#[tauri::command]
async fn apache_start(state: State<'_, AppState>) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start Apache")?;
    apache_start_inner(&state).await
}

#[tauri::command]
async fn apache_stop(state: State<'_, AppState>) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    let summary = state
        .process_manager
        .stop(APACHE_PROCESS_ID)
        .await
        .map_err(ApiError::from)?;
    let clear_res = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(|e| e.to_string())?;
        db.clear_service_process_identity("apache", true)
            .map_err(|e| e.to_string())
    })
    .await;
    match clear_res {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "Failed to clear Apache identity after stop");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!("Apache stopped cleanly, but clearing crash-recovery identity failed: {e}"),
            ));
        }
        Err(e) => {
            tracing::warn!(error = %e, "Apache identity clear task failed");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!("Apache stopped cleanly, but the crash-recovery cleanup task failed: {e}"),
            ));
        }
    }
    Ok(summary)
}

#[tauri::command]
async fn apache_restart(state: State<'_, AppState>) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "restart Apache")?;
    // Validate Apache config BEFORE stopping an otherwise healthy instance (M1-R10).
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let conf_path = managed_httpd_conf_path(&paths);
    let conf_c = conf_path.clone();
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (_, info) = resolve_active_apache_info(&paths, &db)?;
        preflight_apache_restart(Path::new(&info.httpd_exe), &conf_c)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    match state.process_manager.stop(APACHE_PROCESS_ID).await {
        Ok(_) | Err(localdev_process::ProcessError::NotRegistered(_)) => {}
        Err(e) => return Err(ApiError::from(e)),
    }
    apache_start_inner(&state).await
}

#[tauri::command]
async fn apache_reload(state: State<'_, AppState>) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "reload Apache")?;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let db_path_persist = db_path.clone();
    let (settings, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_active_apache_info(&paths, &db)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let conf_path = managed_httpd_conf_path(&paths);
    let summary = reload_managed_apache(
        &state.process_manager,
        &info,
        &conf_path,
        &settings.bind_address,
        settings.apache_port,
    )
    .await
    .map_err(ApiError::from)?;
    if let Some(ref ident) = summary.identity {
        let pid = ident.pid;
        let rt_id = info.runtime_id.clone().unwrap_or_else(|| "apache".into());
        let bind_c = settings.bind_address.clone();
        let port = settings.apache_port;
        let exe_c = PathBuf::from(&info.httpd_exe);
        let conf_c = conf_path.clone();
        let persist_res = tokio::task::spawn_blocking(move || {
            let mut db = MetadataDb::open(&db_path_persist).map_err(|e| e.to_string())?;
            persist_service_identity(
                &mut db, "apache", &rt_id, &bind_c, port, pid, &exe_c, &conf_c, None,
            )
        })
        .await;
        match persist_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "Apache reloaded but identity persistence failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache reloaded (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}"
                    ),
                ));
            }
            Err(e) => {
                tracing::warn!(error = %e, "Apache reload identity persistence task failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "Apache reloaded (PID {pid}) and remains running, but the crash-recovery persistence task failed: {e}"
                    ),
                ));
            }
        }
    }
    Ok(summary)
}

#[tauri::command]
fn apache_get_logs(
    state: State<'_, AppState>,
    log_kind: String,
    max_lines: Option<usize>,
) -> Result<ApacheLogResult, ApiError> {
    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    read_apache_log_tail(&paths, &log_kind, max_lines.unwrap_or(200), &state.redactor)
        .map_err(ApiError::from)
}

#[tauri::command]
async fn mysql_list_installations(state: State<'_, AppState>) -> Result<MysqlOverview, ApiError> {
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path)
    };

    let (managed, external, rows) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let managed = discover_managed_mysql_installations(&paths, &db).map_err(ApiError::from)?;
        let external = detect_external_mysql_installations();
        let rows = db.list_mysql_instances().map_err(ApiError::from)?;
        Ok::<_, ApiError>((managed, external, rows))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let (_, paths_for_status) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let mut instances = Vec::with_capacity(rows.len());
    for row in &rows {
        let ver = managed
            .iter()
            .find(|m| m.id == row.runtime_id)
            .map(|m| m.info.version.raw.clone());
        instances.push(summarize_mysql_instance(&state, &paths_for_status, row, ver).await);
    }

    Ok(MysqlOverview {
        managed,
        external,
        instances,
        active_runtime_id: settings.default_mysql_runtime_id,
        active_instance_id: settings.active_mysql_instance_id,
    })
}

#[tauri::command]
async fn mysql_set_active_runtime(
    state: State<'_, AppState>,
    runtime_id: Option<String>,
) -> Result<Option<String>, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        set_default_mysql_runtime(&db, runtime_id.as_deref()).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn mysql_quick_setup(
    state: State<'_, AppState>,
    runtime_id: String,
    port: Option<u16>,
) -> Result<MysqlInstanceSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (settings, paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path, state.redactor.clone())
    };
    let chosen_port = match port {
        Some(p) => p,
        None => {
            let conflicts = inspect_service_ports(settings.apache_port, settings.mysql_port);
            if conflicts.iter().any(|c| c.service == "mysql" && c.in_use) {
                localdev_core::config::SUGGESTED_ALT_MYSQL_PORT
            } else {
                settings.mysql_port
            }
        }
    };
    let paths_clone = paths.clone();
    let row = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let existing_rows = db.list_mysql_instances().map_err(ApiError::from)?;
        let row = match existing_rows.into_iter().next() {
            Some(r) => r,
            None => create_mysql_instance(
                &paths_clone,
                &db,
                &runtime_id,
                "mysql-default",
                "127.0.0.1",
                chosen_port,
            )
            .map_err(ApiError::from)?,
        };
        let mut s = db.get_settings().map_err(ApiError::from)?;
        if s.default_mysql_runtime_id.is_none() {
            s.default_mysql_runtime_id = Some(row.runtime_id.clone());
        }
        if s.active_mysql_instance_id.is_none() {
            s.active_mysql_instance_id = Some(row.id.clone());
        }
        db.save_settings(&s).map_err(ApiError::from)?;

        let (_, info) = resolve_mysql_instance_and_info(&paths_clone, &db, &row.id)?;
        if !is_instance_initialized(&PathBuf::from(&row.data_dir)) {
            initialize_mysql_instance(&paths_clone, &db, &info, &row.id, &redactor)
                .map_err(ApiError::from)?;
        }
        let refreshed = db
            .get_mysql_instance(&row.id)
            .map_err(ApiError::from)?
            .unwrap_or(row);
        Ok::<_, ApiError>(refreshed)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    Ok(summarize_mysql_instance(&state, &paths, &row, None).await)
}

#[tauri::command]
async fn mysql_create_instance(
    state: State<'_, AppState>,
    runtime_id: String,
    instance_id: String,
    bind_address: String,
    port: u16,
) -> Result<MysqlInstanceSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let paths_clone = paths.clone();
    let row = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        create_mysql_instance(
            &paths_clone,
            &db,
            &runtime_id,
            &instance_id,
            &bind_address,
            port,
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    Ok(summarize_mysql_instance(&state, &paths, &row, None).await)
}

#[tauri::command]
async fn mysql_initialize_instance(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<MysqlInitResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (_, info) = resolve_mysql_instance_and_info(&paths, &db, &instance_id)?;
        initialize_mysql_instance(&paths, &db, &info, &instance_id, &redactor)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn mysql_update_config(
    state: State<'_, AppState>,
    instance_id: String,
    config: MysqlConfigSettings,
) -> Result<MysqlConfigUpdateResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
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
        let (mut row, info) = resolve_mysql_instance_and_info(&paths, &db, &instance_id)?;
        let res = apply_managed_my_ini(
            &paths,
            &instance_id,
            &info,
            &PathBuf::from(&row.data_dir),
            &config,
        )
        .map_err(ApiError::from)?;
        row.bind_address = config.bind_address;
        row.port = config.port;
        db.upsert_mysql_instance(&row).map_err(ApiError::from)?;
        Ok(res)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn mysql_start(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start MySQL")?;
    let (settings, paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path)
    };
    let db_path_persist = db_path.clone();
    let paths_clone = paths.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let data_dir = PathBuf::from(&row.data_dir);
    let summary = start_managed_mysql(
        &state.process_manager,
        &paths,
        MysqlStartParams {
            info: &info,
            instance_id: &row.id,
            data_dir: &data_dir,
            bind_address: &row.bind_address,
            port: row.port,
            graceful_timeout_secs: settings
                .graceful_mysql_timeout_secs
                .max(DEFAULT_MYSQL_GRACEFUL_TIMEOUT_SECS),
        },
    )
    .await
    .map_err(ApiError::from)?;

    // Persist PID/creation-time/exe/config/datadir identity for crash recovery (HIGH-22).
    if let Some(ref ident) = summary.identity {
        let pid = ident.pid;
        let id_c = row.id.clone();
        let bind_c = row.bind_address.clone();
        let port = row.port;
        let exe_c = PathBuf::from(&info.mysqld_exe);
        let ini_c = localdev_mysql::managed_my_ini_path(&paths, &row.id);
        let dd_c = data_dir.clone();
        let persist_res = tokio::task::spawn_blocking(move || {
            let mut db = MetadataDb::open(&db_path_persist).map_err(|e| e.to_string())?;
            persist_service_identity(
                &mut db,
                "mysql",
                &id_c,
                &bind_c,
                port,
                pid,
                &exe_c,
                &ini_c,
                Some(&dd_c),
            )
        })
        .await;
        match persist_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(instance_id = %row.id, error = %e, "MySQL started but identity persistence failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "MySQL '{}' started (PID {pid}) and remains running, but persisting crash-recovery identity failed: {e}",
                        row.id
                    ),
                ));
            }
            Err(e) => {
                tracing::warn!(instance_id = %row.id, error = %e, "MySQL identity persistence task failed");
                return Err(ApiError::new(
                    ErrorCode::InternalError,
                    format!(
                        "MySQL '{}' started (PID {pid}) and remains running, but the crash-recovery persistence task failed: {e}",
                        row.id
                    ),
                ));
            }
        }
    }
    Ok(summary)
}

#[tauri::command]
async fn mysql_stop(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<ProcessSummary, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (settings, paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, paths, db_path, state.redactor.clone())
    };
    let paths_clone = paths.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let db_path_clear = paths.metadata_db_path();
    let summary = stop_managed_mysql(
        &state.process_manager,
        &paths,
        &redactor,
        MysqlStopParams {
            info: &info,
            instance_id: &row.id,
            bind_address: &row.bind_address,
            port: row.port,
            graceful_timeout: std::time::Duration::from_secs(
                settings.graceful_mysql_timeout_secs.clamp(15, 300),
            ),
            explicit_password: None,
        },
    )
    .await
    .map_err(ApiError::from)?;
    let id_clear = row.id.clone();
    let clear_res = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path_clear).map_err(|e| e.to_string())?;
        clear_mysql_service_identity(&mut db, &id_clear, true)
    })
    .await;
    match clear_res {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            tracing::warn!(instance_id = %row.id, error = %e, "Failed to clear MySQL identity after stop");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!(
                    "MySQL '{}' stopped cleanly, but clearing crash-recovery identity failed: {e}",
                    row.id
                ),
            ));
        }
        Err(e) => {
            tracing::warn!(instance_id = %row.id, error = %e, "MySQL identity clear task failed");
            return Err(ApiError::new(
                ErrorCode::InternalError,
                format!(
                    "MySQL '{}' stopped cleanly, but the crash-recovery cleanup task failed: {e}",
                    row.id
                ),
            ));
        }
    }
    Ok(summary)
}

#[tauri::command]
async fn mysql_test_connection(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<MysqlIdentityProbe, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let data_dir = PathBuf::from(&row.data_dir);
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &data_dir,
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let probe = verify_instance_identity(&mut conn, &data_dir)
        .await
        .map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(probe)
}

#[tauri::command]
async fn mysql_list_databases(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<DatabaseInfo>, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = list_databases(&mut conn).await.map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(res)
}

#[tauri::command]
async fn mysql_create_database(
    state: State<'_, AppState>,
    instance_id: String,
    db_name: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    create_database(&mut conn, &db_name)
        .await
        .map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(())
}

#[tauri::command]
async fn mysql_drop_database(
    state: State<'_, AppState>,
    instance_id: String,
    db_name: String,
    confirm_name: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    drop_database(&mut conn, &db_name, &confirm_name)
        .await
        .map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(())
}

#[tauri::command]
async fn mysql_list_users(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<MysqlUserInfo>, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let users = list_users(&mut conn).await.map_err(ApiError::from)?;
    let _ = conn.disconnect().await;
    Ok(users)
}

#[tauri::command]
async fn mysql_create_user(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
    password: String,
) -> Result<(), ApiError> {
    // Register secret immediately so passwords can never appear in logs or error diagnostics.
    state.redactor.register_secret(&password);
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = create_user(&mut conn, &username, &host, &password)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res.map_err(|e| ApiError::new(e.code, redactor.redact(&e.message)))
}

#[tauri::command]
async fn mysql_grant_database(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
    db_name: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = grant_database_privileges(&mut conn, &username, &host, &db_name)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res
}

#[tauri::command]
async fn mysql_update_user_password(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
    new_password: String,
) -> Result<(), ApiError> {
    state.redactor.register_secret(&new_password);
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = update_user_password(&mut conn, &username, &host, &new_password)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res.map_err(|e| ApiError::new(e.code, redactor.redact(&e.message)))
}

#[tauri::command]
async fn mysql_delete_user(
    state: State<'_, AppState>,
    instance_id: String,
    username: String,
    host: String,
) -> Result<(), ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let (row, _) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let mut conn = connect_instance(
        &row.id,
        &row.bind_address,
        row.port,
        &PathBuf::from(&row.data_dir),
        &redactor,
        None,
    )
    .await
    .map_err(ApiError::from)?;
    let res = delete_user(&mut conn, &username, &host)
        .await
        .map_err(ApiError::from);
    let _ = conn.disconnect().await;
    res
}

#[tauri::command]
fn mysql_list_backups(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Vec<BackupRecord>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_mysql_backups(&db, &instance_id).map_err(ApiError::from)
}

#[tauri::command]
async fn mysql_create_backup(
    state: State<'_, AppState>,
    instance_id: String,
    database_name: Option<String>,
    notes: Option<String>,
) -> Result<BackupRecord, ApiError> {
    // Serialize backups against MySQL stop, restore, and config updates (M1.2-R4).
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_clone = paths.clone();
    let db_path_clone = db_path.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path_clone).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let cancel = CancellationToken::new();
    create_mysql_backup(
        &paths,
        &db_path,
        &redactor,
        MysqlBackupParams {
            info: &info,
            instance_id: &row.id,
            database_name: database_name.as_deref(),
            bind_address: &row.bind_address,
            port: row.port,
            notes: notes.as_deref(),
            explicit_password: None,
        },
        &cancel,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
async fn mysql_restore_backup(
    state: State<'_, AppState>,
    instance_id: String,
    backup_id: String,
    pre_restore_database: Option<String>,
) -> Result<Option<BackupRecord>, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_clone = paths.clone();
    let db_path_clone = db_path.clone();
    let (row, info) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path_clone).map_err(ApiError::from)?;
        resolve_mysql_instance_and_info(&paths_clone, &db, &instance_id)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;
    let cancel = CancellationToken::new();
    restore_mysql_backup(
        &paths,
        &db_path,
        &redactor,
        MysqlRestoreParams {
            info: &info,
            instance_id: &row.id,
            backup_id: &backup_id,
            bind_address: &row.bind_address,
            port: row.port,
            pre_restore_database: pre_restore_database.as_deref(),
            explicit_password: None,
        },
        &cancel,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
fn mysql_get_logs(
    state: State<'_, AppState>,
    instance_id: String,
    max_lines: Option<usize>,
) -> Result<MysqlLogResult, ApiError> {
    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    read_mysql_error_log_tail(
        &paths,
        &instance_id,
        max_lines.unwrap_or(200),
        &state.redactor,
    )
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

#[tauri::command]
fn php_inspect_ca_bundle(state: State<'_, AppState>) -> Result<CaBundleInfo, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    Ok(inspect_managed_ca_bundle(&paths))
}

#[tauri::command]
fn php_import_ca_bundle(
    state: State<'_, AppState>,
    source_path: String,
    expected_sha256: Option<String>,
) -> Result<CaBundleImportResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    let expected = expected_sha256
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    import_ca_bundle(
        &paths,
        PathBuf::from(source_path).as_path(),
        expected.as_deref(),
        &CancellationToken::new(),
    )
    .map_err(ApiError::from)
}

#[tauri::command]
fn php_wire_ca_bundle(
    state: State<'_, AppState>,
    runtime_id: String,
) -> Result<IniUpdateResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    let php = discover_managed_php_installations(&paths, &db)
        .map_err(ApiError::from)?
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(runtime_id.as_str()))
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Managed PHP runtime '{runtime_id}' not found."),
            )
        })?;
    let install_dir = PathBuf::from(&php.executable_path)
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| ApiError::new(ErrorCode::ValidationFailed, "Invalid PHP path."))?;
    let ini_path = ensure_managed_ini_from_template(&paths, &runtime_id, &install_dir)
        .map_err(ApiError::from)?;
    let bundle = inspect_managed_ca_bundle(&paths);
    if !bundle.exists {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            "No managed CA bundle imported yet. Import cacert.pem first.",
        ));
    }
    wire_ca_bundle_into_php_ini(
        &paths,
        &runtime_id,
        PathBuf::from(&php.executable_path).as_path(),
        &ini_path,
        PathBuf::from(&bundle.path).as_path(),
    )
    .map_err(ApiError::from)
}

#[tauri::command]
fn apache_list_vhosts(state: State<'_, AppState>) -> Result<Vec<VirtualHostDbRow>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_virtual_hosts(&db).map_err(ApiError::from)
}

#[tauri::command]
async fn apache_upsert_vhost(
    state: State<'_, AppState>,
    spec: VirtualHostSpec,
) -> Result<VirtualHostApplyResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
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
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        let php_info = if let Some(ref pid) = spec.php_runtime_id {
            let phps = discover_managed_php_installations(&paths, &db).map_err(ApiError::from)?;
            Some(
                phps.into_iter()
                    .find(|p| p.runtime_id.as_deref() == Some(pid.as_str()))
                    .ok_or_else(|| {
                        ApiError::new(
                            ErrorCode::NotFound,
                            format!("Managed PHP runtime '{pid}' not found."),
                        )
                    })?,
            )
        } else {
            None
        };
        upsert_virtual_host(&paths, &db, &apache_info, &spec, php_info.as_ref(), None)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn apache_set_vhost_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<VirtualHostApplyResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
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
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        set_virtual_host_enabled(&paths, &db, &apache_info, &id, enabled).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn apache_remove_vhost(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<String>, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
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
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        remove_virtual_host(&paths, &db, &apache_info, &id).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

type MysqlStackTarget = (
    String,
    localdev_mysql::MysqlBuildInfo,
    PathBuf,
    String,
    u16,
    u64,
);
type ApacheStackTarget = (ApacheBuildInfo, String, u16);

/// Shared MySQL instance selector used by both `resolve_stack_targets` and `stack_get_status`
/// so status and start/stop always agree (HIGH-21).
fn select_active_mysql_row(
    rows: Vec<localdev_core::MysqlInstanceDbRow>,
    preferred_id: Option<&str>,
) -> Option<localdev_core::MysqlInstanceDbRow> {
    let is_init = |r: &localdev_core::MysqlInstanceDbRow| {
        r.initialized_at.is_some() || is_instance_initialized(PathBuf::from(&r.data_dir).as_path())
    };
    if let Some(pref) = preferred_id.filter(|s| !s.trim().is_empty())
        && let Some(matched) = rows.iter().find(|r| r.id == pref && is_init(r))
    {
        return Some(matched.clone());
    }
    rows.into_iter().find(is_init)
}

fn resolve_stack_targets(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> (Option<MysqlStackTarget>, Option<ApacheStackTarget>) {
    let settings = db.get_settings().unwrap_or_default();
    let mysql_target = db.list_mysql_instances().ok().and_then(|rows| {
        let chosen = select_active_mysql_row(rows, settings.active_mysql_instance_id.as_deref())?;
        let (_, info) = resolve_mysql_instance_and_info(paths, db, &chosen.id).ok()?;
        Some((
            chosen.id,
            info,
            PathBuf::from(chosen.data_dir),
            chosen.bind_address,
            chosen.port,
            settings.graceful_mysql_timeout_secs,
        ))
    });
    let apache_target = resolve_active_apache_info(paths, db)
        .ok()
        .map(|(s, info)| (info, s.bind_address, s.apache_port));
    (mysql_target, apache_target)
}

#[tauri::command]
async fn stack_get_status(state: State<'_, AppState>) -> Result<StackStatus, ApiError> {
    // Strictly read-only (HIGH-20): do NOT run active MySQL TCP/TLS recovery probes or SQLite writes
    // on UI refreshes. Explicit crash recovery runs only via `stack_recover_processes`.
    let (settings, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (settings, db_path)
    };
    let preferred_mysql = settings.active_mysql_instance_id.clone();
    let mysql_pair = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).ok()?;
        let rows = db.list_mysql_instances().ok()?;
        let row = select_active_mysql_row(rows, preferred_mysql.as_deref())?;
        Some((row.id, row.port))
    })
    .await
    .unwrap_or(None);

    Ok(build_stack_status(
        &state.process_manager,
        mysql_pair,
        Some(settings.apache_port),
        Vec::new(),
    )
    .await)
}

#[tauri::command]
async fn stack_recover_processes(
    state: State<'_, AppState>,
) -> Result<Vec<RecoveryOutcome>, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    recover_persisted_services(&paths, &db_path, &redactor)
        .await
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e))
}

#[tauri::command]
async fn stack_start_all(state: State<'_, AppState>) -> Result<StackOperationReport, ApiError> {
    let _guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start stack")?;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_c = paths.clone();
    let db_p = db_path.clone();
    let (mysql_target, apache_target) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
        Ok::<_, ApiError>(resolve_stack_targets(&paths_c, &db))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    Ok(execute_stack_start_all(
        &state.process_manager,
        &paths,
        &db_path,
        &redactor,
        mysql_target,
        apache_target,
    )
    .await)
}

async fn stack_stop_all_locked(state: &AppState) -> Result<StackOperationReport, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path, state.redactor.clone())
    };
    let paths_c = paths.clone();
    let db_p = db_path.clone();
    let (mysql_target, apache_target) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_p).map_err(ApiError::from)?;
        Ok::<_, ApiError>(resolve_stack_targets(&paths_c, &db))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let mysql_stop_target =
        mysql_target.map(|(id, info, _, bind, port, timeout)| (id, info, bind, port, timeout));
    let apache_port = apache_target.map(|(_, _, p)| p);
    Ok(execute_stack_stop_all(
        &state.process_manager,
        &paths,
        &db_path,
        &redactor,
        mysql_stop_target,
        apache_port,
    )
    .await)
}

#[tauri::command]
async fn stack_stop_all(state: State<'_, AppState>) -> Result<StackOperationReport, ApiError> {
    let _guard = state.stack_op_lock.lock().await;
    stack_stop_all_locked(&state).await
}

/// Evaluates stop-all quit eligibility while holding `stack_op_lock` continuously from stop
/// execution through `allow_exit` authorization so no service can start in between (M1.1-R3).
/// Returns `(report, should_exit)` and always drops `_guard` before the caller invokes `app.exit`.
async fn execute_quit_stop_all_with_guard<F, Fut>(
    stack_op_lock: &tokio::sync::Mutex<()>,
    process_manager: &ProcessManager,
    allow_exit: &AtomicBool,
    stop_all_fn: F,
) -> Result<(StackOperationReport, bool), ApiError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<StackOperationReport, ApiError>>,
{
    let _guard = stack_op_lock.lock().await;
    let report = stop_all_fn().await?;
    if !report.succeeded {
        return Ok((report, false));
    }
    // Refuse to exit silently if any other managed service (e.g. a second MySQL instance)
    // is still active (HIGH-21 / M1.1-R3).
    let still_active = active_managed_services(process_manager).await;
    if !still_active.is_empty() {
        return Ok((
            StackOperationReport {
                operation: "stop_all".into(),
                succeeded: false,
                partial_failure: true,
                steps: report.steps,
                message: format!(
                    "Primary stack stopped, but other managed service(s) are still running: {}. Stop them before quitting.",
                    still_active.join(", ")
                ),
            },
            false,
        ));
    }
    allow_exit.store(true, Ordering::SeqCst);
    Ok((report, true))
}

#[tauri::command]
async fn app_quit_with_mode(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    mode: String,
) -> Result<Option<StackOperationReport>, ApiError> {
    match mode.as_str() {
        "stop_all" => {
            let (report, should_exit) = execute_quit_stop_all_with_guard(
                &state.stack_op_lock,
                &state.process_manager,
                &state.allow_exit,
                || stack_stop_all_locked(&state),
            )
            .await?;
            // `stack_op_lock` is already dropped before invoking `app.exit(0)`.
            if should_exit {
                app.exit(0);
            }
            Ok(Some(report))
        }
        "leave_running" => {
            // Persisted identities remain in SQLite for safe verification on next launch.
            state.allow_exit.store(true, Ordering::SeqCst);
            app.exit(0);
            Ok(None)
        }
        _ => Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Invalid quit mode. Expected 'stop_all' or 'leave_running'.",
        )),
    }
}

#[tauri::command]
fn domain_list(state: State<'_, AppState>) -> Result<Vec<DomainStatusView>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let settings = db.get_settings().unwrap_or_default();
    let raw_hosts = system_hosts_path()
        .ok()
        .and_then(|p| read_live_hosts_bytes(&p).ok());
    build_domain_status_list(&db, settings.apache_port, raw_hosts.as_deref())
}

#[tauri::command]
fn domain_validate_name(domain: String) -> DomainValidationResult {
    validate_domain_name_dto(&domain)
}

#[tauri::command]
fn domain_preview_hosts_diff(
    state: State<'_, AppState>,
    desired_entries: Option<Vec<HostsEntry>>,
) -> Result<HostsDiffPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    preview_hosts_diff_impl(&db, desired_entries)
}

#[tauri::command]
fn domain_preview_backup_restore(
    state: State<'_, AppState>,
    backup_id: String,
) -> Result<HostsDiffPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    preview_backup_restore_impl(&paths, &db, &backup_id)
}

#[tauri::command]
async fn domain_apply_hosts_diff(
    state: State<'_, AppState>,
    request: DomainApplyRequest,
) -> Result<HostsApplyResult, ApiError> {
    let _hosts_guard = state.hosts_op_lock.lock().await;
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
        apply_hosts_diff_impl(&paths, &db, HelperOperation::ApplyManagedHosts, request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn domain_remove_managed_hosts(
    state: State<'_, AppState>,
    expected_hosts_sha256: String,
    confirmed: bool,
) -> Result<HostsApplyResult, ApiError> {
    let _hosts_guard = state.hosts_op_lock.lock().await;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let db_path = paths.metadata_db_path();
        (paths, db_path)
    };
    let request = DomainApplyRequest {
        expected_hosts_sha256,
        entries: Vec::new(),
        confirmed,
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        apply_hosts_diff_impl(&paths, &db, HelperOperation::RemoveManagedHosts, request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
fn domain_list_hosts_backups(
    state: State<'_, AppState>,
) -> Result<Vec<localdev_core::BackupDbRow>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_backups_impl(&db)
}

#[tauri::command]
async fn domain_check_resolution(
    state: State<'_, AppState>,
    id: String,
) -> Result<DomainCheckResult, ApiError> {
    let (db_path, apache_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (paths.metadata_db_path(), settings.apache_port)
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        check_resolution_impl(&db, &id, apache_port)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
fn domain_set_ipv6(
    state: State<'_, AppState>,
    id: String,
    include_ipv6: bool,
) -> Result<VirtualHostDbRow, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    db.set_virtual_host_ipv6(&id, include_ipv6)
        .map_err(ApiError::from)?;
    db.get_virtual_host(&id)
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("Domain '{id}' not found.")))
}

#[tauri::command]
async fn project_list(state: State<'_, AppState>) -> Result<Vec<ProjectSummaryView>, ApiError> {
    let (db_path, apache_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (paths.metadata_db_path(), settings.apache_port)
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let raw_hosts = system_hosts_path()
            .ok()
            .and_then(|p| read_live_hosts_bytes(&p).ok());
        list_project_summaries_impl(&db, apache_port, raw_hosts.as_deref())
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_discover(
    state: State<'_, AppState>,
    path: String,
) -> Result<ProjectDiscoveryReport, ApiError> {
    let paths = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths
    };
    tokio::task::spawn_blocking(move || discover_project_impl(&paths, &path))
        .await
        .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_register(
    state: State<'_, AppState>,
    request: ProjectRegisterRequest,
) -> Result<ProjectDbRow, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        register_project_impl(&paths, &mut db, request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_get_detail(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectDetailView, ApiError> {
    let (paths, db_path, apache_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            settings.apache_port,
        )
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let apache_info = resolve_active_apache_info(&paths, &db)
            .ok()
            .map(|(_, info)| info);
        let raw_hosts = system_hosts_path()
            .ok()
            .and_then(|p| read_live_hosts_bytes(&p).ok());
        project_detail_impl(
            &paths,
            &db,
            &project_id,
            apache_info.as_ref(),
            apache_port,
            raw_hosts.as_deref(),
        )
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_create(
    state: State<'_, AppState>,
    request: CreateLaravelProjectRequest,
    task_id: Option<String>,
) -> Result<CreateLaravelProjectResult, ApiError> {
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            state.redactor.clone(),
        )
    };
    let (snap, cancel, mut guard) = state
        .task_registry
        .start_task(
            task_id.as_deref(),
            "project-create",
            None,
            &format!("Create Laravel project '{}'", request.name),
            None,
        )
        .await?;
    // Ensure required PHP extensions & CA bundle are enabled before Composer runs.
    let pre_paths = paths.clone();
    let pre_db = db_path.clone();
    let pre_php = request.php_runtime_id.clone();
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(db) = MetadataDb::open(&pre_db) {
            let _ = crate::bundled::ensure_default_laravel_extensions(&pre_paths, &db, &pre_php);
            let _ = try_wire_ca_into_php(&pre_paths, &db, &pre_php);
        }
    })
    .await;

    let timeout = std::time::Duration::from_secs(600);
    let res = create_laravel_project(&paths, &db_path, &request, timeout, &redactor, &cancel).await;
    match res {
        Ok(ok) => {
            state
                .task_registry
                .finish_task(&snap.id, TaskStatus::Succeeded, None, Some(&mut guard))
                .await;
            Ok(ok)
        }
        Err(err) => {
            let status = if cancel.is_cancelled() {
                TaskStatus::Cancelled
            } else {
                TaskStatus::Failed
            };
            let api_err = ApiError::from(err);
            state
                .task_registry
                .finish_task(&snap.id, status, Some(&api_err.message), Some(&mut guard))
                .await;
            Err(api_err)
        }
    }
}

#[tauri::command]
async fn project_rename(
    state: State<'_, AppState>,
    project_id: String,
    name: String,
) -> Result<ProjectDbRow, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        db.update_project(
            &project_id,
            &ProjectUpdate {
                name: Some(name),
                ..Default::default()
            },
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_update_runtimes(
    state: State<'_, AppState>,
    project_id: String,
    php_runtime_id: Option<String>,
    composer_runtime_id: Option<String>,
) -> Result<ProjectDbRow, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let db_path = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        paths.metadata_db_path()
    };
    tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        db.update_project(
            &project_id,
            &ProjectUpdate {
                php_runtime_id: Some(php_runtime_id.filter(|s| !s.trim().is_empty())),
                composer_runtime_id: Some(composer_runtime_id.filter(|s| !s.trim().is_empty())),
                ..Default::default()
            },
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_sync_vhost(
    state: State<'_, AppState>,
    request: ProjectSyncVhostRequest,
) -> Result<VirtualHostApplyResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let (paths, db_path, apache_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            settings.apache_port,
        )
    };
    tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        sync_project_vhost_impl(&paths, &mut db, &apache_info, apache_port, request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_set_enabled(
    state: State<'_, AppState>,
    project_id: String,
    enabled: bool,
) -> Result<VirtualHostApplyResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let (_, apache_info) = resolve_active_apache_info(&paths, &db)?;
        set_project_vhost_enabled_impl(&paths, &db, &apache_info, &project_id, enabled)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_check_health(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectHealthCheckResult, ApiError> {
    let (paths, db_path, apache_port) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            settings.apache_port,
        )
    };
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let apache_info = resolve_active_apache_info(&paths, &db)
            .ok()
            .map(|(_, info)| info);
        check_project_health_impl(&paths, &db, &project_id, apache_info.as_ref(), apache_port)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_unregister(
    state: State<'_, AppState>,
    request: ProjectUnregisterRequest,
) -> Result<ProjectUnregisterResult, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _proj_guard = proj_lock.lock().await;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let apache_info = resolve_active_apache_info(&paths, &db)
            .ok()
            .map(|(_, info)| info);
        unregister_project_impl(&paths, &mut db, apache_info.as_ref(), request)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
async fn project_artisan_preview_key_generate(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<EnvDiffPreview, ApiError> {
    let root = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        resolve_validated_project_folder(&db, &project_id)?
    };
    preview_key_generate_env_diff(&root).map_err(ApiError::from)
}

#[tauri::command]
async fn project_artisan_run(
    state: State<'_, AppState>,
    project_id: String,
    action: ArtisanAction,
    task_id: Option<String>,
) -> Result<ArtisanExecutionResult, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _held = proj_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            state.redactor.clone(),
        )
    };
    let (root_path, php_exe, php_ini) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let row = db
            .get_project(&project_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Project '{project_id}' not found."),
                )
            })?;
        let php_id = row.php_runtime_id.as_deref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "Assign a managed PHP runtime to this project before running Artisan.",
            )
        })?;
        let php = localdev_php::resolve_and_verify_cli_php(&paths, &db, php_id)
            .map_err(ApiError::from)?;
        Ok::<_, ApiError>((row.root_path, php.php_exe, php.php_ini))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let (_, paths) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        current_paths(&db)?
    };
    let (snap, cancel, mut guard) = state
        .task_registry
        .start_task(
            task_id.as_deref(),
            "artisan",
            None,
            &format!("Artisan {}", action.label()),
            None,
        )
        .await?;
    let timeout = std::time::Duration::from_secs(120);
    let res = run_artisan_action(
        &PathBuf::from(php_exe),
        php_ini.as_deref().map(std::path::Path::new),
        std::path::Path::new(&root_path),
        Some(paths.data_root()),
        &action,
        timeout,
        &redactor,
        &cancel,
    )
    .await;
    match res {
        Ok(ok) => {
            let status = if ok.succeeded {
                TaskStatus::Succeeded
            } else {
                TaskStatus::Failed
            };
            let err_msg = (!ok.succeeded).then(|| {
                ok.stderr_lines
                    .last()
                    .cloned()
                    .unwrap_or_else(|| format!("Artisan exited with {:?}", ok.exit_code))
            });
            state
                .task_registry
                .finish_task(&snap.id, status, err_msg.as_deref(), Some(&mut guard))
                .await;
            Ok(ok)
        }
        Err(err) => {
            let status = if cancel.is_cancelled() {
                TaskStatus::Cancelled
            } else {
                TaskStatus::Failed
            };
            let api_err = ApiError::from(err);
            state
                .task_registry
                .finish_task(&snap.id, status, Some(&api_err.message), Some(&mut guard))
                .await;
            Err(api_err)
        }
    }
}

#[tauri::command]
fn project_list_logs(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<LaravelLogFile>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    list_laravel_logs(&root).map_err(ApiError::from)
}

#[tauri::command]
fn project_read_logs(
    state: State<'_, AppState>,
    project_id: String,
    filename: String,
    max_lines: Option<usize>,
    offset_from_end: Option<usize>,
) -> Result<LaravelLogTailResult, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    read_laravel_log_tail(
        &root,
        &filename,
        max_lines.unwrap_or(200),
        offset_from_end.unwrap_or(0),
        &state.redactor,
    )
    .map_err(ApiError::from)
}

#[tauri::command]
fn project_env_read(
    state: State<'_, AppState>,
    project_id: String,
    reveal_keys: Option<Vec<String>>,
) -> Result<EnvView, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    read_env_view(&root, &reveal_keys.unwrap_or_default()).map_err(ApiError::from)
}

#[tauri::command]
fn project_env_preview_update(
    state: State<'_, AppState>,
    project_id: String,
    edits: Vec<EnvEdit>,
) -> Result<EnvDiffPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    preview_env_updates(&root, &edits).map_err(ApiError::from)
}

#[tauri::command]
async fn project_env_apply_update(
    state: State<'_, AppState>,
    request: ProjectEnvApplyRequest,
) -> Result<EnvApplyResult, ApiError> {
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _proj_guard = proj_lock.lock().await;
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
        let root = resolve_validated_project_folder(&db, &request.project_id)?;
        apply_env_updates(
            &paths,
            &request.project_id,
            &root,
            &request.expected_sha256,
            &request.edits,
            request.confirmed,
        )
        .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
fn project_provision_db_preview(
    state: State<'_, AppState>,
    project_id: String,
    mysql_instance_id: String,
    db_name: String,
    db_user: String,
    db_host: String,
) -> Result<DbProvisionPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    let inst = db
        .get_mysql_instance(&mysql_instance_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("MySQL instance '{mysql_instance_id}' not found."),
            )
        })?;
    preview_project_db_provisioning(
        &project_id,
        &root,
        &mysql_instance_id,
        &db_name,
        &db_user,
        &db_host,
        inst.port,
    )
    .map_err(ApiError::from)
}

#[tauri::command]
async fn project_provision_db_apply(
    state: State<'_, AppState>,
    request: ProjectDbProvisionRequest,
) -> Result<DbProvisionResult, ApiError> {
    // Acquire `stack_op_lock` BEFORE `project_lock` to preserve strict lock order:
    // stack_op_lock -> project_lock -> brief db.lock() (M1.1-R4).
    let _op_guard = state.stack_op_lock.lock().await;
    let proj_lock = state.task_registry.project_lock(&request.project_id).await;
    let _held = proj_lock.lock().await;
    let (paths, db_path, root, inst, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let root = resolve_validated_project_folder(&db, &request.project_id)?;
        let inst = db
            .get_mysql_instance(&request.mysql_instance_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("MySQL instance '{}' not found.", request.mysql_instance_id),
                )
            })?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            root,
            inst,
            state.redactor.clone(),
        )
    };
    provision_project_mysql_db(
        ProvisionMysqlParams {
            paths: &paths,
            db_path: &db_path,
            project_id: &request.project_id,
            project_root: &root,
            mysql_instance_id: &inst.id,
            mysql_bind: &inst.bind_address,
            mysql_port: inst.port,
            mysql_data_dir: std::path::Path::new(&inst.data_dir),
            mysql_root_password_override: None,
            db_name: &request.db_name,
            db_user: &request.db_user,
            db_host: &request.db_host,
            update_env: request.update_env,
            expected_env_sha256: request.expected_env_sha256.as_deref(),
            confirmed: request.confirmed,
            store_in_credential_manager: true,
        },
        &redactor,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
fn project_open_in_browser(app: tauri::AppHandle, url: String) -> Result<(), ApiError> {
    let safe_url = validate_local_browser_url(&url)?;
    app.opener().open_url(safe_url, None::<&str>).map_err(|e| {
        ApiError::new(
            ErrorCode::IoError,
            format!("Failed to open browser for local project URL: {e}"),
        )
    })
}

#[tauri::command]
async fn project_server_start(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    ensure_not_shutting_down(&state.allow_exit, "start project dev server")?;
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    start_project_dev_server(
        &state.process_manager,
        &state.dev_server_registry,
        &paths,
        &db_path,
        &project_id,
    )
    .await
}

#[tauri::command]
async fn project_server_stop(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    stop_project_dev_server(
        &state.process_manager,
        &state.dev_server_registry,
        &project_id,
    )
    .await
}

#[tauri::command]
async fn project_server_restart(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    let _ = stop_project_dev_server(
        &state.process_manager,
        &state.dev_server_registry,
        &project_id,
    )
    .await;
    project_server_start(state, project_id).await
}

#[tauri::command]
async fn project_server_status(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectServerStatus, ApiError> {
    Ok(get_project_dev_server_status(
        &state.process_manager,
        &state.dev_server_registry,
        &project_id,
    )
    .await)
}

#[tauri::command]
async fn project_list_servers(
    state: State<'_, AppState>,
) -> Result<Vec<ProjectServerStatus>, ApiError> {
    Ok(list_all_project_dev_servers(&state.process_manager, &state.dev_server_registry).await)
}

#[tauri::command]
async fn project_configure_sqlite(
    state: State<'_, AppState>,
    project_id: String,
    run_migrations: bool,
) -> Result<SqliteConfigureResult, ApiError> {
    let proj_lock = state.task_registry.project_lock(&project_id).await;
    let _held = proj_lock.lock().await;
    let (paths, db_path, redactor) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (
            paths.clone(),
            paths.metadata_db_path(),
            state.redactor.clone(),
        )
    };
    let (cfg_res, project_root, php_opt) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let row = db
            .get_project(&project_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotFound,
                    format!("Project '{project_id}' not found."),
                )
            })?;
        let root = PathBuf::from(&row.root_path);
        let cfg = configure_project_sqlite(&paths, &project_id, &root).map_err(ApiError::from)?;
        let php_ctx = if run_migrations {
            if let Some(ref pid) = row.php_runtime_id {
                let _ = crate::bundled::ensure_default_laravel_extensions(&paths, &db, pid);
                localdev_php::resolve_and_verify_cli_php(&paths, &db, pid).ok()
            } else {
                None
            }
        } else {
            None
        };
        Ok::<_, ApiError>((cfg, root, php_ctx))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    if run_migrations && let Some(php) = php_opt {
        let (_, paths_m) = {
            let db = state
                .db
                .lock()
                .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
            current_paths(&db)?
        };
        let _ = run_artisan_action(
            &PathBuf::from(php.php_exe),
            php.php_ini.as_deref().map(Path::new),
            &project_root,
            Some(paths_m.data_root()),
            &ArtisanAction::Migrate { confirmed: true },
            std::time::Duration::from_secs(90),
            &redactor,
            &CancellationToken::new(),
        )
        .await;
    }

    Ok(cfg_res)
}

#[tauri::command]
fn project_open_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<(), ApiError> {
    let root = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        resolve_validated_project_folder(&db, &project_id)?
    };
    app.opener()
        .open_path(root.display().to_string(), None::<&str>)
        .map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to open project folder.")
                .with_detail(e.to_string())
        })
}

#[tauri::command]
fn project_open_terminal(state: State<'_, AppState>, project_id: String) -> Result<(), ApiError> {
    let (paths, db_path, root) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let root = resolve_validated_project_folder(&db, &project_id)?;
        (paths.clone(), paths.metadata_db_path(), root)
    };
    let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
    let row = db
        .get_project(&project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let php = row
        .php_runtime_id
        .as_deref()
        .and_then(|id| localdev_php::resolve_and_verify_cli_php(&paths, &db, id).ok());
    let composer_dir = row
        .composer_runtime_id
        .as_deref()
        .and_then(|cid| db.get_runtime(cid).ok().flatten())
        .map(|r| PathBuf::from(r.install_path));
    let plan = build_terminal_launch_plan(
        &root,
        php.as_ref().map(|p| std::path::Path::new(&p.php_exe)),
        php.as_ref()
            .and_then(|p| p.php_ini.as_deref())
            .map(std::path::Path::new),
        composer_dir.as_deref(),
    )?;
    spawn_project_terminal(&plan)
}

#[tauri::command]
async fn project_run_php_info(
    state: State<'_, AppState>,
    project_id: String,
    flag: crate::terminal_ipc::PhpInfoFlag,
) -> Result<ArtisanExecutionResult, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    let (root, php) = tokio::task::spawn_blocking(move || -> Result<_, ApiError> {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let root = resolve_validated_project_folder(&db, &project_id)?;
        let row = db
            .get_project(&project_id)
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::new(ErrorCode::NotFound, format!("Project '{project_id}' not found."))
            })?;
        let php_id = row
            .php_runtime_id
            .or_else(|| db.get_settings().ok().and_then(|s| s.default_php_runtime_id))
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::PrerequisiteMissing,
                    "No managed PHP runtime is assigned or set as default.",
                )
            })?;
        let php = localdev_php::resolve_and_verify_cli_php(&paths, &db, &php_id)
            .map_err(ApiError::from)?;
        Ok((root, php))
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    crate::terminal_ipc::run_project_php_info(
        Path::new(&php.php_exe),
        php.php_ini.as_deref().map(Path::new),
        &root,
        flag,
        &state.redactor,
    )
    .await
}

#[tauri::command]
async fn project_get_server_logs(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<crate::terminal_ipc::ProjectServerLogsResult, ApiError> {
    Ok(crate::terminal_ipc::get_project_server_logs(&state.process_manager, &project_id).await)
}

fn resolve_active_mysql_port_and_php(
    state: &State<'_, AppState>,
) -> Result<(StoragePaths, PathBuf, u16), ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (settings, paths) = current_paths(&db)?;
    let mysql_port = settings
        .active_mysql_instance_id
        .as_deref()
        .and_then(|id| db.get_mysql_instance(id).ok().flatten())
        .map(|row| row.port)
        .unwrap_or(settings.mysql_port);
    Ok((paths.clone(), paths.metadata_db_path(), mysql_port))
}

#[tauri::command]
async fn phpmyadmin_get_status(
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let (paths, _db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    Ok(crate::phpmyadmin::build_phpmyadmin_status(
        &paths,
        &state.process_manager,
        mysql_port,
        None,
    )
    .await)
}

#[tauri::command]
async fn phpmyadmin_install(
    state: State<'_, AppState>,
    confirmed: bool,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit confirmation is required before downloading phpMyAdmin.",
        ));
    }
    let (paths, _db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    let _ = crate::phpmyadmin::install_official_phpmyadmin(&paths, mysql_port).await?;
    Ok(crate::phpmyadmin::build_phpmyadmin_status(
        &paths,
        &state.process_manager,
        mysql_port,
        None,
    )
    .await)
}

#[tauri::command]
async fn phpmyadmin_start(
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let _op_guard = state.stack_op_lock.lock().await;
    ensure_not_shutting_down(&state.allow_exit, "start phpMyAdmin")?;
    let (paths, db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    let paths_c = paths.clone();
    let php = tokio::task::spawn_blocking(move || -> Result<_, ApiError> {
        let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
        let php_id = db
            .get_settings()
            .map_err(ApiError::from)?
            .default_php_runtime_id
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::PrerequisiteMissing,
                    "Install and select a managed PHP runtime before starting phpMyAdmin.",
                )
            })?;
        let _ = crate::bundled::ensure_default_laravel_extensions(&paths_c, &db, &php_id);
        localdev_php::resolve_and_verify_cli_php(&paths_c, &db, &php_id).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, e.to_string()))??;

    let port = crate::phpmyadmin::start_phpmyadmin_server(
        &state.process_manager,
        &paths,
        Path::new(&php.php_exe),
        php.php_ini.as_deref().map(Path::new),
        mysql_port,
        Some(crate::phpmyadmin::PHPMYADMIN_DEFAULT_PORT),
    )
    .await?;
    Ok(crate::phpmyadmin::build_phpmyadmin_status(
        &paths,
        &state.process_manager,
        mysql_port,
        Some(port),
    )
    .await)
}

#[tauri::command]
async fn phpmyadmin_stop(
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let (paths, _db_path, mysql_port) = resolve_active_mysql_port_and_php(&state)?;
    crate::phpmyadmin::stop_phpmyadmin_server(&state.process_manager).await?;
    Ok(crate::phpmyadmin::build_phpmyadmin_status(
        &paths,
        &state.process_manager,
        mysql_port,
        None,
    )
    .await)
}

#[tauri::command]
async fn phpmyadmin_open_in_chrome(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::phpmyadmin::PhpMyAdminStatus, ApiError> {
    let status = phpmyadmin_start(state).await?;
    if let Some(ref url) = status.url {
        let opened_chrome = crate::phpmyadmin::launch_url_in_chrome(url)?;
        if !opened_chrome {
            let safe_url = validate_local_browser_url(url)?;
            app.opener().open_url(&safe_url, None::<&str>).map_err(|e| {
                ApiError::new(ErrorCode::IoError, "Failed to open phpMyAdmin in browser.")
                    .with_detail(e.to_string())
            })?;
        }
    }
    Ok(status)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let bootstrap_paths = StoragePaths::from_env_with_data_root(PathBuf::from(DEFAULT_DATA_ROOT))
        .expect("Failed to resolve LOCALAPPDATA path");
    // Create only replaceable app metadata dir on bootstrap — never prematurely create
    // C:\LocalDev before onboarding completes or when a custom/moved Data Root is missing.
    bootstrap_paths
        .ensure_metadata_dir()
        .expect("Failed to initialize LocalDev Studio metadata directory");

    let db = MetadataDb::open(&bootstrap_paths.metadata_db_path())
        .expect("Failed to open LocalDev Studio metadata database");
    let has_saved_settings = db.has_saved_settings().unwrap_or(false);
    let settings = db.get_settings().unwrap_or_default();
    let active_paths = StoragePaths::from_env_with_data_root(PathBuf::from(&settings.data_root))
        .unwrap_or_else(|_| bootstrap_paths.clone());

    let initialized = has_saved_settings || settings.onboarding_completed;
    let data_root_present = active_paths.data_root().is_dir();
    let mut startup_marker_warning: Option<String> = None;

    if initialized && data_root_present {
        let _ = active_paths.ensure_layout();
        let root_id = uuid::Uuid::new_v4().to_string();
        if let Err(err) = write_data_root_marker(
            active_paths.data_root(),
            env!("CARGO_PKG_VERSION"),
            &root_id,
        ) {
            startup_marker_warning = Some(err.to_string());
        }
    }

    let log_dir = if initialized && data_root_present {
        active_paths.app_logs_dir()
    } else {
        let fallback = bootstrap_paths.metadata_dir().join("logs");
        let _ = std::fs::create_dir_all(&fallback);
        fallback
    };

    let redactor = SecretRedactor::new();
    let process_manager = ProcessManager::new(redactor.clone());
    let task_registry = TaskRegistry::new(redactor.clone());
    let logging_guard =
        init_logging(&log_dir, redactor.clone()).expect("Failed to initialize tracing logs");

    let helper_status = localdev_domains::check_bundled_helper(env!("CARGO_PKG_VERSION"));
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data_root = %active_paths.data_root().display(),
        initialized,
        data_root_present,
        helper_state = ?helper_status.state,
        "LocalDev Studio started"
    );
    if initialized && !data_root_present {
        tracing::warn!(
            data_root = %active_paths.data_root().display(),
            "Configured Data Root is missing; refusing to recreate it automatically"
        );
    }
    if let Some(msg) = startup_marker_warning {
        tracing::warn!(error = %msg, "Data Root marker check reported a warning at startup");
    }
    if helper_status.state != localdev_domains::HelperStatusState::Ready {
        tracing::warn!(
            state = ?helper_status.state,
            detail = %helper_status.message,
            "Bundled localdev-helper.exe verification did not pass"
        );
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {
            tracing::info!("Blocked second instance launch");
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let res_dir = app.path().resource_dir().ok();
            let app_handle = app.handle().clone();
            if initialized
                && data_root_present
                && let Some(bundle_dir) =
                    crate::bundled::resolve_bundled_runtimes_dir(res_dir.as_deref())
            {
                let paths = active_paths.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Ok(db) = MetadataDb::open(&paths.metadata_db_path()) {
                        let rep = crate::bundled::provision_bundled_runtimes_from_dir(
                            &bundle_dir,
                            &paths,
                            &db,
                            try_wire_ca_into_php,
                        );
                        if !rep.provisioned.is_empty() {
                            tracing::info!(
                                provisioned = ?rep.provisioned,
                                "Auto-provisioned bundled core runtimes at startup"
                            );
                            let _ = app_handle.emit("localdev://bundled-ready", rep.provisioned);
                        }
                        if !rep.errors.is_empty() {
                            tracing::warn!(
                                errors = ?rep.errors,
                                "Bundled runtime provisioning reported errors at startup"
                            );
                        }
                    }
                });
            }
            Ok(())
        })
        .manage(AppState {
            db: Mutex::new(db),
            redactor,
            process_manager,
            dev_server_registry: DevServerRegistry::default(),
            stack_op_lock: tokio::sync::Mutex::new(()),
            hosts_op_lock: tokio::sync::Mutex::new(()),
            task_registry,
            allow_exit: AtomicBool::new(false),
            _logging_guard: logging_guard,
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.allow_exit.load(Ordering::SeqCst) {
                    return;
                }
                // Never call `block_on` on the Win32 UI thread! Check active services
                // asynchronously while holding `stack_op_lock` so a concurrent service start
                // cannot slip between the empty check and `win.close()` (M1-R8).
                api.prevent_close();
                let win = window.clone();
                tauri::async_runtime::spawn(async move {
                    let st = win.state::<AppState>();
                    let _op_guard = st.stack_op_lock.lock().await;
                    let active = active_managed_services(&st.process_manager).await;
                    if active.is_empty() {
                        st.allow_exit.store(true, Ordering::SeqCst);
                        drop(_op_guard);
                        let _ = win.close();
                    } else {
                        drop(_op_guard);
                        let _ = win.emit("localdev://exit-requested", active);
                    }
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            settings_get,
            settings_update,
            onboarding_get_status,
            onboarding_inspect_data_root,
            onboarding_complete,
            system_get_doctor,
            system_get_port_conflicts,
            logs_read_app_tail,
            system_open_official_url,
            stack_get_status,
            stack_recover_processes,
            stack_start_all,
            stack_stop_all,
            app_quit_with_mode,
            process_list,
            process_get_diagnostics,
            process_start,
            process_stop,
            process_restart,
            process_clear_output,
            runtime_get_vendor_guides,
            runtime_list,
            runtime_detect_downloads,
            runtime_fetch_official_offers,
            runtime_download_and_install,
            runtime_install_core_bundle,
            runtime_import_detected_archive,
            runtime_import_archive,
            runtime_validate,
            runtime_remove,
            runtime_recover_interrupted,
            runtime_discover_from_disk,
            php_list_installations,
            php_set_default_cli,
            php_read_managed_ini,
            php_update_managed_ini,
            php_inspect_ca_bundle,
            php_import_ca_bundle,
            php_wire_ca_bundle,
            composer_list_installations,
            composer_install_phar,
            composer_set_default,
            composer_read_config,
            composer_update_config,
            composer_run_action,
            composer_cancel_action,
            task_list,
            task_cancel,
            apache_list_installations,
            apache_get_diagnostics,
            apache_set_active_version,
            apache_validate_config,
            apache_update_config,
            apache_validate_fastcgi,
            apache_start,
            apache_stop,
            apache_restart,
            apache_reload,
            apache_get_logs,
            apache_list_vhosts,
            apache_upsert_vhost,
            apache_set_vhost_enabled,
            apache_remove_vhost,
            domain_list,
            domain_validate_name,
            domain_preview_hosts_diff,
            domain_preview_backup_restore,
            domain_apply_hosts_diff,
            domain_remove_managed_hosts,
            domain_list_hosts_backups,
            domain_check_resolution,
            domain_set_ipv6,
            project_list,
            project_discover,
            project_register,
            project_get_detail,
            project_create,
            project_rename,
            project_update_runtimes,
            project_sync_vhost,
            project_set_enabled,
            project_check_health,
            project_unregister,
            project_artisan_preview_key_generate,
            project_artisan_run,
            project_list_logs,
            project_read_logs,
            project_env_read,
            project_env_preview_update,
            project_env_apply_update,
            project_provision_db_preview,
            project_provision_db_apply,
            project_open_folder,
            project_open_in_browser,
            project_open_terminal,
            project_run_php_info,
            project_get_server_logs,
            phpmyadmin_get_status,
            phpmyadmin_install,
            phpmyadmin_start,
            phpmyadmin_stop,
            phpmyadmin_open_in_chrome,
            project_configure_sqlite,
            project_server_start,
            project_server_stop,
            project_server_restart,
            project_server_status,
            project_list_servers,
            mysql_list_installations,
            mysql_set_active_runtime,
            mysql_quick_setup,
            mysql_create_instance,
            mysql_initialize_instance,
            mysql_update_config,
            mysql_start,
            mysql_stop,
            mysql_test_connection,
            mysql_list_databases,
            mysql_create_database,
            mysql_drop_database,
            mysql_list_users,
            mysql_create_user,
            mysql_grant_database,
            mysql_update_user_password,
            mysql_delete_user,
            mysql_list_backups,
            mysql_create_backup,
            mysql_restore_backup,
            mysql_get_logs,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LocalDev Studio");
}

#[cfg(test)]
mod m1_stack_tests {
    use super::*;

    fn mk_mysql_row(id: &str, initialized: bool) -> localdev_core::MysqlInstanceDbRow {
        localdev_core::MysqlInstanceDbRow {
            id: id.into(),
            runtime_id: "rt-1".into(),
            data_dir: format!(r"C:\nonexistent-localdev-m1\{id}"),
            port: 3307,
            bind_address: "127.0.0.1".into(),
            pipe_name: None,
            credential_ref: None,
            initialized_at: initialized.then(|| "2026-12-29T00:00:00Z".into()),
            last_clean_stop_at: None,
            last_pid: None,
            last_pid_start_time: None,
        }
    }

    #[test]
    fn select_active_mysql_row_prefers_configured_active_instance() {
        let rows = vec![
            mk_mysql_row("mysql-a", true),
            mk_mysql_row("mysql-b", true),
            mk_mysql_row("mysql-uninit", false),
        ];
        assert_eq!(
            select_active_mysql_row(rows.clone(), Some("mysql-b"))
                .unwrap()
                .id,
            "mysql-b"
        );
        // Uninitialized preferred ID falls back safely to first initialized instance.
        assert_eq!(
            select_active_mysql_row(rows.clone(), Some("mysql-uninit"))
                .unwrap()
                .id,
            "mysql-a"
        );
        assert_eq!(select_active_mysql_row(rows, None).unwrap().id, "mysql-a");
    }

    fn seed_mysql_rt_and_instances(db: &MetadataDb, root: &Path, ids: &[&str]) {
        let now = chrono::Utc::now().to_rfc3339();
        db.upsert_runtime(&localdev_core::RuntimeDbRow {
            id: "rt-1".into(),
            kind: "mysql".into(),
            version: "8.4.3".into(),
            source: "managed".into(),
            install_path: root.display().to_string(),
            sha256: None,
            verified_at: None,
            is_default: false,
            created_at: now,
            metadata_json: None,
            install_status: "installed".into(),
            verification_status: "verified".into(),
            arch: "x64".into(),
        })
        .unwrap();
        for id in ids {
            db.upsert_mysql_instance(&mk_mysql_row(id, true)).unwrap();
        }
    }

    #[test]
    fn multi_instance_mysql_identity_persist_and_clear_preserves_other_instance() {
        let tmp = tempfile::tempdir().unwrap();
        let mut db = MetadataDb::open(&tmp.path().join("meta.sqlite")).unwrap();
        seed_mysql_rt_and_instances(&db, tmp.path(), &["mysql-a", "mysql-b"]);

        let self_pid = std::process::id();
        let self_exe = std::env::current_exe().unwrap();
        let fake_ini = tmp.path().join("my.ini");
        persist_service_identity(
            &mut db,
            "mysql",
            "mysql-a",
            "127.0.0.1",
            3307,
            self_pid,
            &self_exe,
            &fake_ini,
            Some(tmp.path()),
        )
        .unwrap();
        // mysql-b starts while mysql-a is live & verified -> singleton MUST stay owned by mysql-a!
        persist_service_identity(
            &mut db,
            "mysql",
            "mysql-b",
            "127.0.0.1",
            3308,
            self_pid,
            &self_exe,
            &fake_ini,
            Some(tmp.path()),
        )
        .unwrap();
        assert_eq!(
            db.get_service("mysql")
                .unwrap()
                .unwrap()
                .runtime_id
                .as_deref(),
            Some("mysql-a")
        );
        // Stopping mysql-b MUST clear mysql-b ONLY — mysql-a and singleton row stay intact!
        clear_mysql_service_identity(&mut db, "mysql-b", true).unwrap();
        assert_eq!(
            db.get_mysql_instance("mysql-b").unwrap().unwrap().last_pid,
            None
        );
        assert_eq!(
            db.get_mysql_instance("mysql-a").unwrap().unwrap().last_pid,
            Some(self_pid)
        );
        assert_eq!(
            db.get_service("mysql").unwrap().unwrap().last_pid,
            Some(self_pid)
        );
        assert_eq!(
            db.get_service("mysql")
                .unwrap()
                .unwrap()
                .runtime_id
                .as_deref(),
            Some("mysql-a")
        );

        // Missing instance ID MUST return NotFound error instead of silently succeeding (M1.1-R1/R2).
        let miss_clear = clear_mysql_service_identity(&mut db, "mysql-does-not-exist", true);
        assert!(miss_clear.is_err());

        // Non-existent PID MUST return Err instead of silently persisting None start_time (M1-R3).
        let err = persist_service_identity(
            &mut db,
            "mysql",
            "mysql-b",
            "127.0.0.1",
            3308,
            u32::MAX - 1,
            &self_exe,
            &fake_ini,
            Some(tmp.path()),
        );
        assert!(err.is_err());
    }

    #[test]
    fn should_update_mysql_singleton_handles_pid_reuse_and_orphan_safely() {
        let self_ident = localdev_win::capture_process_identity(std::process::id()).unwrap();
        let self_exe = std::env::current_exe().unwrap().display().to_string();
        let mk_svc = |rt: &str, pid: Option<u32>, time: Option<u64>, exe: Option<String>| {
            localdev_core::ServiceDbRow {
                name: "mysql".into(),
                desired_port: 3307,
                bind_address: "127.0.0.1".into(),
                auto_start: false,
                last_clean_stop_at: None,
                last_pid: pid,
                last_pid_start_time: time.map(|t| t.to_string()),
                exe_path: exe,
                runtime_id: Some(rt.into()),
                config_path: None,
                data_dir: None,
            }
        };

        assert!(crate::orchestrator::should_update_mysql_singleton(
            None, "mysql-a"
        ));
        let live_a = mk_svc(
            "mysql-a",
            Some(self_ident.pid),
            Some(self_ident.creation_time_100ns),
            Some(self_exe.clone()),
        );
        assert!(crate::orchestrator::should_update_mysql_singleton(
            Some(&live_a),
            "mysql-a"
        ));
        assert!(!crate::orchestrator::should_update_mysql_singleton(
            Some(&live_a),
            "mysql-b"
        ));

        // PID reused by an unrelated process (different creation time) -> safe to reclaim!
        let reused = mk_svc(
            "mysql-a",
            Some(self_ident.pid),
            Some(self_ident.creation_time_100ns + 1),
            Some(self_exe.clone()),
        );
        assert!(crate::orchestrator::should_update_mysql_singleton(
            Some(&reused),
            "mysql-b"
        ));

        // Alive PID with missing creation time -> OrphanedUnknown -> fail-safe, do NOT overwrite!
        let orphan = mk_svc("mysql-a", Some(self_ident.pid), None, Some(self_exe));
        assert!(!crate::orchestrator::should_update_mysql_singleton(
            Some(&orphan),
            "mysql-b"
        ));

        // Stale dead PID -> safe to reclaim!
        let stale = mk_svc("mysql-a", Some(u32::MAX - 1), Some(1), None);
        assert!(crate::orchestrator::should_update_mysql_singleton(
            Some(&stale),
            "mysql-b"
        ));
    }

    #[tokio::test]
    async fn recover_persisted_services_distinguishes_empty_open_error_and_corrupt_db() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        let redactor = SecretRedactor::new();

        // 1. Genuinely empty DB -> Ok(vec![])
        let db_path = tmp.path().join("empty.sqlite");
        let _db = MetadataDb::open(&db_path).unwrap();
        let empty = recover_persisted_services(&paths, &db_path, &redactor)
            .await
            .unwrap();
        assert!(empty.is_empty());

        // 2. DB open failure (directory path cannot be opened as SQLite file) -> Err
        let dir_as_db = tmp.path().join("not-a-file");
        std::fs::create_dir_all(&dir_as_db).unwrap();
        assert!(
            recover_persisted_services(&paths, &dir_as_db, &redactor)
                .await
                .is_err()
        );

        // 3. Corrupted non-SQLite file -> Err (never silently masked as empty list)
        let corrupt_db = tmp.path().join("corrupt.sqlite");
        std::fs::write(&corrupt_db, b"this is not a valid sqlite database").unwrap();
        assert!(
            recover_persisted_services(&paths, &corrupt_db, &redactor)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn stack_stop_all_reports_partial_failure_when_apache_cleanup_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        // Directory path guarantees MetadataDb::open fails during Apache identity cleanup.
        let bad_db_path = tmp.path().join("unopenable-db-dir");
        std::fs::create_dir_all(&bad_db_path).unwrap();
        let mgr = ProcessManager::new(SecretRedactor::new());
        let redactor = SecretRedactor::new();
        let rep = execute_stack_stop_all(&mgr, &paths, &bad_db_path, &redactor, None, None).await;
        assert!(!rep.succeeded, "rep={rep:?}");
        assert!(rep.partial_failure, "rep={rep:?}");
        assert!(
            rep.steps.iter().any(|s| s.step == "apache_verify_stopped"
                && !s.succeeded
                && s.detail.contains("clearing crash-recovery identity failed")),
            "steps={:?}",
            rep.steps
        );
    }

    #[tokio::test]
    async fn execute_quit_stop_all_with_guard_blocks_concurrent_start_and_refuses_partial() {
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let mgr = ProcessManager::new(SecretRedactor::new());
        let allow_exit = AtomicBool::new(false);

        // 1. Failed stop_all MUST NOT authorize exit.
        let (rep, should_exit) =
            execute_quit_stop_all_with_guard(&lock, &mgr, &allow_exit, || async {
                Ok(StackOperationReport {
                    operation: "stop_all".into(),
                    succeeded: false,
                    partial_failure: true,
                    steps: vec![],
                    message: "mysql timeout".into(),
                })
            })
            .await
            .unwrap();
        assert!(!should_exit);
        assert!(!rep.succeeded);
        assert!(!allow_exit.load(Ordering::SeqCst));

        // 2. Concurrent waiter on `stack_op_lock` cannot enter until `allow_exit` is set.
        let entered_during_quit = std::sync::Arc::new(AtomicBool::new(false));
        let started_notify = std::sync::Arc::new(tokio::sync::Notify::new());
        let release_notify = std::sync::Arc::new(tokio::sync::Notify::new());
        let lock_c = lock.clone();
        let started_c = started_notify.clone();
        let release_c = release_notify.clone();
        let quit_task = {
            let mgr_c = mgr.clone();
            let allow_c = std::sync::Arc::new(AtomicBool::new(false));
            let allow_ret = allow_c.clone();
            let task = tokio::spawn(async move {
                execute_quit_stop_all_with_guard(&lock_c, &mgr_c, &allow_c, || async {
                    started_c.notify_one();
                    release_c.notified().await;
                    Ok(StackOperationReport {
                        operation: "stop_all".into(),
                        succeeded: true,
                        partial_failure: false,
                        steps: vec![],
                        message: "ok".into(),
                    })
                })
                .await
            });
            (task, allow_ret)
        };
        started_notify.notified().await;
        let lock_c2 = lock.clone();
        let entered_c2 = entered_during_quit.clone();
        let racer = tokio::spawn(async move {
            let _g = lock_c2.lock().await;
            entered_c2.store(true, Ordering::SeqCst);
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            !entered_during_quit.load(Ordering::SeqCst),
            "concurrent service start MUST block while quit holds stack_op_lock"
        );
        release_notify.notify_one();
        let (res, allow_ret) = quit_task;
        let (_, should_exit) = res.await.unwrap().unwrap();
        assert!(should_exit);
        assert!(allow_ret.load(Ordering::SeqCst));
        racer.await.unwrap();
        assert!(entered_during_quit.load(Ordering::SeqCst));
    }

    #[test]
    fn ensure_not_shutting_down_rejects_after_exit_authorized_and_allows_normal_start() {
        let allow_exit = AtomicBool::new(false);
        for action in [
            "start process",
            "restart process",
            "start Apache",
            "restart Apache",
            "reload Apache",
            "start MySQL",
            "start stack",
        ] {
            assert!(
                ensure_not_shutting_down(&allow_exit, action).is_ok(),
                "{action} must succeed when allow_exit is false"
            );
        }

        allow_exit.store(true, Ordering::SeqCst);
        for action in [
            "start process",
            "restart process",
            "start Apache",
            "restart Apache",
            "reload Apache",
            "start MySQL",
            "start stack",
        ] {
            let err = ensure_not_shutting_down(&allow_exit, action).unwrap_err();
            assert_eq!(err.code, ErrorCode::Cancelled);
            assert!(err.message.contains("shutdown has already been authorized"));
        }
    }

    #[tokio::test]
    async fn queued_service_start_rejected_after_quit_authorizes_exit() {
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let mgr = ProcessManager::new(SecretRedactor::new());
        let allow_exit = std::sync::Arc::new(AtomicBool::new(false));
        let quit_entered = std::sync::Arc::new(tokio::sync::Notify::new());
        let release_quit = std::sync::Arc::new(tokio::sync::Notify::new());
        let starter_queued = std::sync::Arc::new(tokio::sync::Notify::new());

        let lock_q = lock.clone();
        let allow_q = allow_exit.clone();
        let quit_entered_c = quit_entered.clone();
        let release_quit_c = release_quit.clone();
        let mgr_q = mgr.clone();
        let quit_task = tokio::spawn(async move {
            execute_quit_stop_all_with_guard(&lock_q, &mgr_q, &allow_q, || async {
                quit_entered_c.notify_one();
                release_quit_c.notified().await;
                Ok(StackOperationReport {
                    operation: "stop_all".into(),
                    succeeded: true,
                    partial_failure: false,
                    steps: vec![],
                    message: "ok".into(),
                })
            })
            .await
        });

        quit_entered.notified().await;

        let lock_s = lock.clone();
        let allow_s = allow_exit.clone();
        let starter_queued_c = starter_queued.clone();
        let queued_start = tokio::spawn(async move {
            starter_queued_c.notify_one();
            let _g = lock_s.lock().await;
            ensure_not_shutting_down(&allow_s, "start Apache")
        });

        starter_queued.notified().await;
        // Deterministically confirm the lock is held by `quit_task` before releasing it.
        assert!(lock.try_lock().is_err());
        release_quit.notify_one();

        let (_, should_exit) = quit_task.await.unwrap().unwrap();
        assert!(should_exit);
        assert!(allow_exit.load(Ordering::SeqCst));

        // Queued start wakes after guard drop and MUST be rejected cleanly!
        let start_err = queued_start.await.unwrap().unwrap_err();
        assert_eq!(start_err.code, ErrorCode::Cancelled);

        // Repeated quit request remains consistent and never clears `allow_exit`.
        let (_, should_exit_2) =
            execute_quit_stop_all_with_guard(&lock, &mgr, &allow_exit, || async {
                Ok(StackOperationReport {
                    operation: "stop_all".into(),
                    succeeded: true,
                    partial_failure: false,
                    steps: vec![],
                    message: "already stopped".into(),
                })
            })
            .await
            .unwrap();
        assert!(should_exit_2);
        assert!(allow_exit.load(Ordering::SeqCst));
        assert_eq!(
            ensure_not_shutting_down(&allow_exit, "start MySQL")
                .unwrap_err()
                .code,
            ErrorCode::Cancelled
        );
    }

    #[test]
    fn preflight_apache_restart_rejects_missing_conf_before_stop() {
        let tmp = tempfile::tempdir().unwrap();
        let res = preflight_apache_restart(
            &tmp.path().join("httpd.exe"),
            &tmp.path().join("missing-httpd.conf"),
        );
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn c4_queued_starts_prove_mutex_parking_before_quit_release() {
        use std::future::Future;
        use std::sync::Arc;
        use std::task::{Context, Poll, Waker};

        let lock = Arc::new(tokio::sync::Mutex::new(()));
        let mgr = Arc::new(ProcessManager::new(SecretRedactor::new()));
        let allow_exit = Arc::new(AtomicBool::new(false));
        let quit_entered = Arc::new(tokio::sync::Notify::new());
        let release_quit = Arc::new(tokio::sync::Notify::new());

        let (lock_q, allow_q, quit_entered_c, release_quit_c, mgr_q) = (
            lock.clone(),
            allow_exit.clone(),
            quit_entered.clone(),
            release_quit.clone(),
            mgr.clone(),
        );
        let quit_task = tokio::spawn(async move {
            execute_quit_stop_all_with_guard(&lock_q, &mgr_q, &allow_q, || async {
                quit_entered_c.notify_one();
                release_quit_c.notified().await;
                Ok(StackOperationReport {
                    operation: "stop_all".into(),
                    succeeded: true,
                    partial_failure: false,
                    steps: vec![],
                    message: "ok".into(),
                })
            })
            .await
        });

        quit_entered.notified().await;

        // Build pinned start futures for Apache, MySQL, and stack_start_all and poll each
        // directly while `quit_task` holds `stack_op_lock`. `Poll::Pending` mathematically
        // proves each future is parked inside the mutex FIFO wait queue BEFORE release!
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);

        let mut apache_fut = std::pin::pin!(async {
            let _g = lock.lock().await;
            ensure_not_shutting_down(&allow_exit, "start Apache")
        });
        let mut mysql_fut = std::pin::pin!(async {
            let _g = lock.lock().await;
            ensure_not_shutting_down(&allow_exit, "start MySQL")
        });
        let mut stack_fut = std::pin::pin!(async {
            let _g = lock.lock().await;
            ensure_not_shutting_down(&allow_exit, "start stack")
        });

        assert!(matches!(apache_fut.as_mut().poll(&mut cx), Poll::Pending));
        assert!(matches!(mysql_fut.as_mut().poll(&mut cx), Poll::Pending));
        assert!(matches!(stack_fut.as_mut().poll(&mut cx), Poll::Pending));

        // Only AFTER all three are confirmed parked do we release `quit_task`.
        release_quit.notify_one();

        let (_, should_exit) = quit_task.await.unwrap().unwrap();
        assert!(should_exit);
        assert!(allow_exit.load(Ordering::SeqCst));

        // Every parked start future MUST wake cleanly and be rejected with Cancelled.
        assert_eq!(apache_fut.await.unwrap_err().code, ErrorCode::Cancelled);
        assert_eq!(mysql_fut.await.unwrap_err().code, ErrorCode::Cancelled);
        assert_eq!(stack_fut.await.unwrap_err().code, ErrorCode::Cancelled);
    }
}
