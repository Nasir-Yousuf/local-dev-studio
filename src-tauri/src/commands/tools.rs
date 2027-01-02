use std::path::{Path, PathBuf};

use localdev_composer::discover_managed_composers;
use localdev_core::{ApiError, ErrorCode, MetadataDb};
use localdev_php::{discover_managed_php_installations, resolve_and_verify_cli_php};
use localdev_win::{inspect_service_ports_for_web, run_prerequisite_checks};
use tauri::State;

use crate::local_https::{HttpsTrustPreview, LocalHttpsStatus};
use crate::mail_catcher::{CapturedEmail, MailCatcherStatus};
use crate::projects_ipc::resolve_validated_project_folder;
use crate::shell_integration::ShellIntegrationResult;
use crate::support_bundle::{SupportBundlePreview, SupportBundleResult};
use crate::update_notifier::RuntimeUpdateReport;
use crate::{AppState, DoctorSnapshot, current_paths};

#[tauri::command]
pub fn mail_catcher_status(state: State<'_, AppState>) -> MailCatcherStatus {
    state.mail_catcher.status()
}

#[tauri::command]
pub async fn mail_catcher_start(
    state: State<'_, AppState>,
    port: Option<u16>,
) -> Result<MailCatcherStatus, ApiError> {
    state.mail_catcher.start(port).await
}

#[tauri::command]
pub fn mail_catcher_stop(state: State<'_, AppState>) -> MailCatcherStatus {
    state.mail_catcher.stop()
}

#[tauri::command]
pub fn mail_catcher_list(state: State<'_, AppState>) -> Vec<CapturedEmail> {
    state.mail_catcher.list_messages()
}

#[tauri::command]
pub fn mail_catcher_clear(state: State<'_, AppState>) -> MailCatcherStatus {
    state.mail_catcher.clear_messages();
    state.mail_catcher.status()
}

#[tauri::command]
pub fn support_bundle_preview() -> SupportBundlePreview {
    crate::support_bundle::preview_support_bundle()
}

#[tauri::command]
pub fn support_bundle_export(
    state: State<'_, AppState>,
    dest_path: Option<String>,
) -> Result<SupportBundleResult, ApiError> {
    let (settings, paths, runtime_ids) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (settings, paths) = current_paths(&db)?;
        let ids: Vec<String> = localdev_runtime::list_registered_runtimes(&db)
            .unwrap_or_default()
            .into_iter()
            .map(|r| format!("{}: {} ({})", r.kind.as_str(), r.id, r.version))
            .collect();
        (settings, paths, ids)
    };
    let doctor = DoctorSnapshot {
        data_root: settings.data_root.clone(),
        metadata_dir: paths.metadata_dir().display().to_string(),
        app_logs_dir: paths.app_logs_dir().display().to_string(),
        path_warnings: localdev_core::StoragePaths::inspect_path_warnings(paths.data_root()),
        prerequisites: run_prerequisite_checks(paths.data_root()),
        port_conflicts: {
            let (web_service, web_port) = if settings.default_nginx_runtime_id.is_some() {
                ("nginx", settings.nginx_port)
            } else if settings.default_apache_runtime_id.is_some() {
                ("apache", settings.apache_port)
            } else {
                ("web", settings.nginx_port)
            };
            inspect_service_ports_for_web(web_service, web_port, settings.mysql_port)
        },
        is_loopback_bind: settings.is_loopback_bind(),
    };
    let dest = dest_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    crate::support_bundle::export_support_bundle_zip(
        &paths,
        &doctor,
        &runtime_ids,
        &state.redactor,
        dest.as_deref(),
    )
}

#[tauri::command]
pub fn local_https_status(state: State<'_, AppState>) -> Result<LocalHttpsStatus, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    Ok(crate::local_https::get_local_https_status(&paths))
}

#[tauri::command]
pub fn local_https_preview_cert(
    state: State<'_, AppState>,
    domain: String,
) -> Result<HttpsTrustPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    crate::local_https::preview_local_https_cert(&paths, &domain)
}

#[tauri::command]
pub fn local_https_generate_cert(
    state: State<'_, AppState>,
    domain: String,
) -> Result<HttpsTrustPreview, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    crate::local_https::generate_local_test_cert(&paths, &domain)
}

#[tauri::command]
pub fn local_https_manage_trust(
    state: State<'_, AppState>,
    trust: bool,
    confirmed: bool,
) -> Result<String, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    crate::local_https::manage_windows_user_root_ca(&paths, trust, confirmed)
}

#[tauri::command]
pub fn project_generate_shell_script(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ShellIntegrationResult, ApiError> {
    let (paths, db_path) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        (paths.clone(), paths.metadata_db_path())
    };
    let db = MetadataDb::open(&db_path).map_err(ApiError::from)?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    let row = db
        .get_project(&project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let php_id = row
        .php_runtime_id
        .or_else(|| {
            db.get_settings()
                .ok()
                .and_then(|s| s.default_php_runtime_id)
        })
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::PrerequisiteMissing,
                "Assign a managed PHP runtime before generating a project shell script.",
            )
        })?;
    let php = resolve_and_verify_cli_php(&paths, &db, &php_id).map_err(ApiError::from)?;
    let comp_dir = discover_managed_composers(&paths, &db, None)
        .ok()
        .and_then(|list| list.into_iter().next())
        .and_then(|c| Path::new(&c.phar_path).parent().map(Path::to_path_buf));
    crate::shell_integration::write_project_shell_script(
        &root,
        &row.name,
        Path::new(&php.php_exe),
        php.php_ini.as_deref().map(Path::new),
        comp_dir.as_deref(),
    )
}

#[tauri::command]
pub async fn runtime_check_updates(
    state: State<'_, AppState>,
) -> Result<RuntimeUpdateReport, ApiError> {
    let (installed_php, installed_comp, installed_pma) = {
        let db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let php = discover_managed_php_installations(&paths, &db)
            .ok()
            .and_then(|v| v.into_iter().next())
            .map(|p| p.version);
        let comp = discover_managed_composers(&paths, &db, None)
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|c| c.version);
        let pma = crate::phpmyadmin::find_phpmyadmin_web_dir(&paths)
            .as_deref()
            .and_then(crate::phpmyadmin::read_phpmyadmin_version);
        (php, comp, pma)
    };
    crate::update_notifier::check_runtime_updates(installed_php, installed_comp, installed_pma)
        .await
}

#[tauri::command]
pub fn project_export_manifest(
    state: State<'_, AppState>,
    project_id: String,
    php_version: String,
    required_extensions: Vec<String>,
    database: crate::manifest::ManifestDatabaseKind,
) -> Result<String, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    let manifest = crate::manifest::TeamEnvManifest {
        schema: 1,
        php_version,
        required_extensions,
        database,
        domain_suffix: ".test".into(),
    };
    crate::manifest::export_manifest_file(&root, &manifest)
}

#[tauri::command]
pub fn project_import_manifest(path: String) -> Result<crate::manifest::TeamEnvManifest, ApiError> {
    let p = PathBuf::from(path.trim());
    crate::manifest::read_manifest_file(&p)
}

#[tauri::command]
pub fn project_detect_manifest(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Option<crate::manifest::DetectedManifest>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let root = resolve_validated_project_folder(&db, &project_id)?;
    let Some(found) = crate::manifest::detect_manifest_file(&root) else {
        return Ok(None);
    };
    match crate::manifest::read_manifest_file(&found) {
        Ok(manifest) => Ok(Some(crate::manifest::DetectedManifest {
            path: found.display().to_string(),
            manifest: Some(manifest),
            error: None,
        })),
        Err(err) => Ok(Some(crate::manifest::DetectedManifest {
            path: found.display().to_string(),
            manifest: None,
            error: Some(err.message),
        })),
    }
}

#[tauri::command]
pub fn project_parse_manifest_text(
    raw: String,
) -> Result<crate::manifest::TeamEnvManifest, ApiError> {
    crate::manifest::parse_manifest_str(&raw)
}

#[tauri::command]
pub fn project_apply_manifest(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    manifest: crate::manifest::TeamEnvManifest,
    confirmed: bool,
) -> Result<crate::manifest::ManifestApplyReport, ApiError> {
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit confirmation is required before applying localdev.yml.",
        ));
    }
    manifest.validate()?;

    let mut applied_items = Vec::new();
    let mut warnings = Vec::new();
    let mut assigned_php_runtime_id: Option<String> = None;

    let (paths, matched_php) = {
        let mut db = state
            .db
            .lock()
            .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
        let (_, paths) = current_paths(&db)?;
        let installed_phps = discover_managed_php_installations(&paths, &db).unwrap_or_default();
        let found = installed_phps
            .into_iter()
            .find(|p| crate::manifest::php_version_matches(&manifest.php_version, &p.version));

        if let Some(ref php) = found
            && let Some(ref rt_id) = php.runtime_id
        {
            db.update_project(
                &project_id,
                &localdev_core::ProjectUpdate {
                    php_runtime_id: Some(Some(rt_id.clone())),
                    ..Default::default()
                },
            )
            .map_err(ApiError::from)?;
            assigned_php_runtime_id = Some(rt_id.clone());
            applied_items.push(format!(
                "Assigned managed PHP runtime {} (matches {})",
                rt_id, manifest.php_version
            ));
        } else {
            warnings.push(format!(
                "No managed PHP runtime matching '{}' is installed yet. Install/import PHP {} under Runtimes.",
                manifest.php_version, manifest.php_version
            ));
        }
        (paths, found)
    };

    if !manifest.required_extensions.is_empty() {
        if let Some(ref php) = matched_php
            && let Some(ref rt_id) = php.runtime_id
        {
            let php_exe = PathBuf::from(&php.executable_path);
            let install_dir = php_exe
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(&php.executable_path));
            match localdev_php::ensure_managed_ini_from_template(&paths, rt_id, &install_dir) {
                Ok(ini_path) => {
                    let ext_dir = install_dir.join("ext");
                    let mut toggles = Vec::new();
                    for ext in &manifest.required_extensions {
                        let dll = ext_dir.join(format!("php_{ext}.dll"));
                        if dll.is_file() {
                            toggles.push(localdev_php::ExtensionToggle {
                                name: ext.clone(),
                                enabled: true,
                            });
                        } else {
                            warnings.push(format!(
                                "Extension DLL 'php_{ext}.dll' was not found in {}; skipped.",
                                ext_dir.display()
                            ));
                        }
                    }
                    if !toggles.is_empty() {
                        match localdev_php::update_managed_php_ini(
                            &paths,
                            rt_id,
                            &php_exe,
                            &ini_path,
                            &std::collections::BTreeMap::new(),
                            &toggles,
                        ) {
                            Ok(_) => applied_items.push(format!(
                                "Enabled {} extension(s) in managed php.ini for {}",
                                toggles.len(),
                                rt_id
                            )),
                            Err(err) => warnings.push(format!(
                                "Failed to update managed php.ini extensions: {err}"
                            )),
                        }
                    }
                }
                Err(err) => warnings.push(format!("Could not prepare managed php.ini: {err}")),
            }
        } else {
            warnings.push(format!(
                "Skipped enabling required_extensions ({}) until a matching PHP runtime is installed.",
                manifest.required_extensions.join(", ")
            ));
        }
    }

    applied_items.push(format!(
        "Verified declarative domain_suffix '{}' and target database '{:?}' (no scripts executed; global PATH untouched).",
        manifest.domain_suffix, manifest.database
    ));
    crate::tray::refresh_system_tray(app);
    Ok(crate::manifest::ManifestApplyReport {
        applied_items,
        warnings,
        assigned_php_runtime_id,
    })
}

#[tauri::command]
pub fn services_list_optional_providers() -> Vec<crate::service_provider::ManagedServiceDescriptor>
{
    crate::service_provider::ServiceProviderRegistry::default_with_optional_descriptors()
        .list_descriptors()
}

#[tauri::command]
pub fn ai_troubleshooter_status(
    state: State<'_, AppState>,
) -> Result<crate::ai_troubleshooter::AiTroubleshooterConfig, ApiError> {
    let mut cfg = state
        .ai_config
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "AI config lock poisoned."))?
        .clone();
    cfg.has_api_key = crate::ai_troubleshooter::has_byok_api_key();
    Ok(cfg)
}

#[tauri::command]
pub fn ai_troubleshooter_save_config(
    state: State<'_, AppState>,
    enabled: bool,
    endpoint_url: String,
    model: String,
    api_key: Option<String>,
) -> Result<crate::ai_troubleshooter::AiTroubleshooterConfig, ApiError> {
    let valid_url = crate::ai_troubleshooter::validate_ai_endpoint(&endpoint_url)?;
    if let Some(ref k) = api_key
        && !k.trim().is_empty()
    {
        crate::ai_troubleshooter::save_byok_api_key(k)?;
        state.redactor.register_secret(k.trim());
    }
    let mut guard = state
        .ai_config
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "AI config lock poisoned."))?;
    guard.enabled = enabled;
    guard.endpoint_url = valid_url.to_string();
    guard.model = model.trim().to_string();
    guard.has_api_key = crate::ai_troubleshooter::has_byok_api_key();
    Ok(guard.clone())
}

#[tauri::command]
pub fn ai_troubleshooter_delete_key(state: State<'_, AppState>) -> Result<(), ApiError> {
    crate::ai_troubleshooter::delete_byok_api_key()?;
    if let Ok(mut guard) = state.ai_config.lock() {
        guard.has_api_key = false;
    }
    Ok(())
}

#[tauri::command]
pub fn ai_troubleshooter_preview_context(
    state: State<'_, AppState>,
    raw_context: String,
) -> Result<crate::ai_troubleshooter::AiRedactedPreview, ApiError> {
    let cfg = state
        .ai_config
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "AI config lock poisoned."))?
        .clone();
    Ok(crate::ai_troubleshooter::build_redacted_preview(
        &cfg,
        &raw_context,
        &state.redactor,
    ))
}

#[tauri::command]
pub async fn ai_troubleshooter_ask(
    state: State<'_, AppState>,
    raw_context: String,
    user_question: String,
    confirmed: bool,
) -> Result<crate::ai_troubleshooter::AiTroubleshootAnswer, ApiError> {
    let cfg = state
        .ai_config
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "AI config lock poisoned."))?
        .clone();
    crate::ai_troubleshooter::send_ai_troubleshoot_request(
        &cfg,
        &raw_context,
        &user_question,
        confirmed,
        &state.redactor,
    )
    .await
}
