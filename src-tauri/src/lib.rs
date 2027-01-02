pub mod ai_troubleshooter;
pub mod bundled;
pub mod dev_server;
pub mod domains_ipc;
pub mod editors;
pub mod env_sync;
pub mod error_explainer;
pub mod local_https;
pub mod mail_catcher;
pub mod manifest;
pub mod onboarding;
pub mod orchestrator;
pub mod phpmyadmin;
pub mod projects_ipc;
pub mod service_provider;
pub mod shell_integration;
pub mod support_bundle;
pub mod tasks;
pub mod terminal_ipc;
pub mod tray;
pub mod update_notifier;

#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use localdev_apache::ApacheStatusSnapshot;
use localdev_apache::{
    APACHE_LOUNGE_DOWNLOAD_URL, ApacheConfigSettings, ApacheInstallation, FastCgiValidationReport,
    OFFICIAL_APACHE_HOME_URL, OFFICIAL_APACHE_LICENSE_URL, OFFICIAL_APACHE_MOD_FCGID_DOCS_URL,
    OFFICIAL_APACHE_WIN_DOCS_URL,
};
use localdev_composer::{
    ComposerInstallation, OFFICIAL_COMPOSER_DOWNLOAD_URL, OFFICIAL_COMPOSER_HOME_URL,
    OFFICIAL_COMPOSER_PUBKEYS_URL,
};
#[cfg(test)]
use localdev_core::ErrorCode;
use localdev_core::logging::{LoggingGuard, init_logging};
use localdev_core::{
    ApiError, AppSettings, DEFAULT_DATA_ROOT, MetadataDb, PathWarnings, SecretRedactor,
    StoragePaths, write_data_root_marker,
};
use localdev_mysql::{
    MysqlInstallation, MysqlInstanceSummary, OFFICIAL_MYSQL_DOCS_URL, OFFICIAL_MYSQL_DOWNLOAD_URL,
    OFFICIAL_MYSQL_LICENSE_URL, OFFICIAL_MYSQL_WINDOWS_DOCS_URL,
};
use localdev_php::{PhpBuildInfo, PhpCliSelection, PhpValidationReport};
use localdev_process::ProcessManager;
use localdev_win::{
    OFFICIAL_MSVC_BUILD_TOOLS_URL, OFFICIAL_VC_REDIST_URL, PortConflictReport, PrerequisiteCheck,
};
use serde::Serialize;
use tauri::{Emitter, Manager};

use crate::dev_server::DevServerRegistry;
use crate::orchestrator::active_managed_services;
#[cfg(test)]
use crate::orchestrator::{
    StackOperationReport, clear_mysql_service_identity, execute_stack_stop_all,
    persist_service_identity, recover_persisted_services,
};
use crate::tasks::TaskRegistry;

pub(crate) const ALLOWED_EXTERNAL_URLS: &[&str] = &[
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
    localdev_nginx::OFFICIAL_NGINX_HOME_URL,
    localdev_nginx::OFFICIAL_NGINX_DOWNLOAD_URL,
    crate::phpmyadmin::OFFICIAL_PHPMYADMIN_HOME_URL,
];

pub struct AppState {
    pub(crate) db: Mutex<MetadataDb>,
    pub(crate) redactor: SecretRedactor,
    pub(crate) process_manager: ProcessManager,
    pub(crate) dev_server_registry: DevServerRegistry,
    pub(crate) stack_op_lock: tokio::sync::Mutex<()>,
    pub(crate) hosts_op_lock: tokio::sync::Mutex<()>,
    pub(crate) task_registry: TaskRegistry,
    pub(crate) mail_catcher: crate::mail_catcher::MailCatcherState,
    pub(crate) ai_config: Mutex<crate::ai_troubleshooter::AiTroubleshooterConfig>,
    pub(crate) allow_exit: AtomicBool,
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

pub mod commands;

pub(crate) fn current_paths(db: &MetadataDb) -> Result<(AppSettings, StoragePaths), ApiError> {
    let settings = db.get_settings().map_err(ApiError::from)?;
    let paths = StoragePaths::from_env_with_data_root(PathBuf::from(&settings.data_root))
        .map_err(ApiError::from)?;
    Ok((settings, paths))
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
    let setup_redactor = redactor.clone();
    let process_manager = ProcessManager::new(redactor.clone());
    let task_registry = TaskRegistry::new(redactor.clone());
    let mail_catcher = crate::mail_catcher::MailCatcherState::new(redactor.clone());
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
        .manage(AppState {
            db: Mutex::new(db),
            redactor,
            process_manager,
            dev_server_registry: DevServerRegistry::default(),
            stack_op_lock: tokio::sync::Mutex::new(()),
            hosts_op_lock: tokio::sync::Mutex::new(()),
            task_registry,
            mail_catcher,
            ai_config: Mutex::new(crate::ai_troubleshooter::AiTroubleshooterConfig::default()),
            allow_exit: AtomicBool::new(false),
            _logging_guard: logging_guard,
        })
        .setup(move |app| {
            if let Err(err) = crate::tray::init_system_tray(app) {
                tracing::warn!(error = %err, "System tray initialization skipped");
            }
            let res_dir = app.path().resource_dir().ok();
            let app_handle = app.handle().clone();
            if initialized
                && data_root_present
                && let Some(bundle_dir) =
                    crate::bundled::resolve_bundled_runtimes_dir(res_dir.as_deref())
            {
                let paths = active_paths.clone();
                let redactor_for_setup = setup_redactor.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Ok(db) = MetadataDb::open(&paths.metadata_db_path()) {
                        let progress_handle = app_handle.clone();
                        let rep = crate::bundled::provision_bundled_runtimes_with_redactor(
                            &bundle_dir,
                            &paths,
                            &db,
                            &redactor_for_setup,
                            crate::commands::runtime::try_wire_ca_into_php,
                            |ev| {
                                let _ = progress_handle.emit("localdev://bundled-progress", ev);
                            },
                        );
                        if !rep.provisioned.is_empty() {
                            tracing::info!(
                                provisioned = ?rep.provisioned,
                                "Auto-provisioned bundled runtimes at startup"
                            );
                            let _ = app_handle.emit("localdev://bundled-ready", rep.provisioned);
                        }
                        if !rep.errors.is_empty() {
                            tracing::warn!(
                                errors = ?rep.errors,
                                "Bundled runtime provisioning reported errors at startup"
                            );
                            let _ = app_handle.emit(
                                "localdev://bundled-error",
                                crate::bundled::BundledErrorEvent {
                                    errors: rep.errors,
                                    remediation: "Click Retry Setup to re-run bundled PHP, Composer, CA certificate, Nginx, MySQL 8.4 LTS, and phpMyAdmin provisioning."
                                        .into(),
                                },
                            );
                        }
                    }
                });
            }
            Ok(())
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
            commands::settings::settings_get,
            commands::settings::settings_update,
            commands::onboarding::onboarding_get_status,
            commands::onboarding::onboarding_inspect_data_root,
            commands::onboarding::onboarding_complete,
            commands::onboarding::bundled_retry_provision,
            commands::settings::system_get_doctor,
            commands::settings::system_get_port_conflicts,
            commands::settings::system_open_data_root,
            commands::settings::system_open_projects_root,
            commands::settings::system_open_terminal,
            commands::settings::logs_read_app_tail,
            commands::settings::system_open_official_url,
            commands::settings::stack_get_status,
            commands::settings::stack_recover_processes,
            commands::settings::stack_start_all,
            commands::settings::stack_stop_all,
            commands::settings::app_quit_with_mode,
            commands::settings::process_list,
            commands::settings::process_get_diagnostics,
            commands::settings::process_start,
            commands::settings::process_stop,
            commands::settings::process_restart,
            commands::settings::process_clear_output,
            commands::runtime::runtime_get_vendor_guides,
            commands::runtime::runtime_list,
            commands::runtime::runtime_detect_downloads,
            commands::runtime::runtime_fetch_official_offers,
            commands::runtime::runtime_download_and_install,
            commands::runtime::runtime_install_core_bundle,
            commands::runtime::runtime_import_detected_archive,
            commands::runtime::runtime_import_archive,
            commands::runtime::runtime_validate,
            commands::runtime::runtime_remove,
            commands::runtime::runtime_recover_interrupted,
            commands::runtime::runtime_discover_from_disk,
            commands::php::php_list_installations,
            commands::php::php_set_default_cli,
            commands::php::php_read_managed_ini,
            commands::php::php_update_managed_ini,
            commands::php::php_inspect_ca_bundle,
            commands::php::php_import_ca_bundle,
            commands::php::php_wire_ca_bundle,
            commands::php::php_fix_laravel_extensions,
            commands::composer::composer_list_installations,
            commands::composer::composer_install_phar,
            commands::composer::composer_set_default,
            commands::composer::composer_read_config,
            commands::composer::composer_update_config,
            commands::composer::composer_run_action,
            commands::composer::composer_cancel_action,
            commands::composer::task_list,
            commands::composer::task_cancel,
            commands::apache::apache_list_installations,
            commands::apache::apache_get_diagnostics,
            commands::apache::apache_set_active_version,
            commands::apache::apache_validate_config,
            commands::apache::apache_update_config,
            commands::apache::apache_validate_fastcgi,
            commands::apache::apache_start,
            commands::apache::apache_stop,
            commands::apache::apache_restart,
            commands::apache::apache_reload,
            commands::apache::apache_get_logs,
            commands::apache::apache_list_vhosts,
            commands::apache::apache_upsert_vhost,
            commands::apache::apache_set_vhost_enabled,
            commands::apache::apache_remove_vhost,
            commands::nginx::nginx_list_installations,
            commands::nginx::nginx_start,
            commands::nginx::nginx_stop,
            commands::nginx::nginx_reload,
            commands::nginx::nginx_validate_config,
            commands::nginx::nginx_get_logs,
            commands::domains::domain_list,
            commands::domains::domain_validate_name,
            commands::domains::domain_preview_hosts_diff,
            commands::domains::domain_preview_backup_restore,
            commands::domains::domain_apply_hosts_diff,
            commands::domains::domain_remove_managed_hosts,
            commands::domains::domain_list_hosts_backups,
            commands::domains::domain_check_resolution,
            commands::domains::domain_set_ipv6,
            commands::projects::project_list,
            commands::projects::project_discover,
            commands::projects::project_register,
            commands::projects::project_get_detail,
            commands::projects::project_create,
            commands::projects::project_rename,
            commands::projects::project_update_runtimes,
            commands::projects::project_sync_vhost,
            commands::projects::project_set_enabled,
            commands::projects::project_check_health,
            commands::projects::project_unregister,
            commands::projects::project_artisan_preview_key_generate,
            commands::projects::project_artisan_run,
            commands::projects::project_list_logs,
            commands::projects::project_read_logs,
            commands::projects::project_env_read,
            commands::projects::project_env_preview_update,
            commands::projects::project_env_apply_update,
            commands::projects::project_provision_db_preview,
            commands::projects::project_provision_db_apply,
            commands::projects::project_open_folder,
            commands::projects::project_open_in_browser,
            commands::projects::project_open_terminal,
            commands::projects::editor_list_installed,
            commands::projects::project_open_in_editor,
            commands::projects::diagnostics_explain_error,
            commands::projects::project_snapshot_database,
            commands::projects::project_env_db_sync_status,
            commands::projects::project_env_sync_preview,
            commands::projects::project_env_sync_apply,
            commands::projects::project_run_php_info,
            commands::projects::project_terminal_artisan,
            commands::projects::project_terminal_composer,
            commands::projects::project_get_server_logs,
            commands::projects::phpmyadmin_get_status,
            commands::projects::phpmyadmin_install,
            commands::projects::phpmyadmin_start,
            commands::projects::phpmyadmin_stop,
            commands::projects::phpmyadmin_open_in_chrome,
            commands::projects::project_configure_sqlite,
            commands::projects::project_server_start,
            commands::projects::project_server_stop,
            commands::projects::project_server_restart,
            commands::projects::project_server_status,
            commands::projects::project_list_servers,
            commands::mysql::mysql_list_installations,
            commands::mysql::mysql_set_active_runtime,
            commands::mysql::mysql_quick_setup,
            commands::mysql::mysql_create_instance,
            commands::mysql::mysql_initialize_instance,
            commands::mysql::mysql_update_config,
            commands::mysql::mysql_start,
            commands::mysql::mysql_stop,
            commands::mysql::mysql_get_root_password,
            commands::mysql::mysql_test_connection,
            commands::mysql::mysql_list_databases,
            commands::mysql::mysql_create_database,
            commands::mysql::mysql_drop_database,
            commands::mysql::mysql_list_users,
            commands::mysql::mysql_create_user,
            commands::mysql::mysql_grant_database,
            commands::mysql::mysql_update_user_password,
            commands::mysql::mysql_delete_user,
            commands::mysql::mysql_list_backups,
            commands::mysql::mysql_create_backup,
            commands::mysql::mysql_restore_backup,
            commands::mysql::mysql_import_sql_file,
            commands::mysql::mysql_get_logs,
            commands::tools::mail_catcher_status,
            commands::tools::mail_catcher_start,
            commands::tools::mail_catcher_stop,
            commands::tools::mail_catcher_list,
            commands::tools::mail_catcher_clear,
            commands::tools::support_bundle_preview,
            commands::tools::support_bundle_export,
            commands::tools::local_https_status,
            commands::tools::local_https_preview_cert,
            commands::tools::local_https_generate_cert,
            commands::tools::local_https_manage_trust,
            commands::tools::project_generate_shell_script,
            commands::tools::runtime_check_updates,
            commands::tools::project_export_manifest,
            commands::tools::project_import_manifest,
            commands::tools::project_detect_manifest,
            commands::tools::project_parse_manifest_text,
            commands::tools::project_apply_manifest,
            commands::tools::services_list_optional_providers,
            commands::tools::ai_troubleshooter_status,
            commands::tools::ai_troubleshooter_save_config,
            commands::tools::ai_troubleshooter_delete_key,
            commands::tools::ai_troubleshooter_preview_context,
            commands::tools::ai_troubleshooter_ask,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LocalDev Studio");
}

#[cfg(test)]
mod m1_stack_tests {
    use super::*;
    use crate::commands::apache::preflight_apache_restart;
    use crate::commands::settings::{
        ensure_not_shutting_down, execute_quit_stop_all_with_guard, select_active_mysql_row,
    };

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
