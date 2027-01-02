use std::path::PathBuf;

use localdev_apache::{
    detect_external_apache_installations, discover_managed_apache_installations,
};
use localdev_composer::{detect_external_composers, discover_managed_composers};
use localdev_core::{
    ApiError, AppSettings, DataRootInspection, DataRootMarker, ErrorCode, MetadataDb, StoragePaths,
    inspect_data_root, write_data_root_marker,
};
use localdev_domains::{HelperStatus, HelperStatusState, check_bundled_helper};
use localdev_mysql::{detect_external_mysql_installations, discover_managed_mysql_installations};
use localdev_nginx::discover_managed_nginx_installations;
use localdev_php::{
    detect_external_php_installations, discover_managed_php_installations,
    get_composer_php_context, inspect_managed_ca_bundle,
};
use localdev_runtime::{
    InstallStatus, RuntimeKind, detect_downloaded_archives, discover_runtimes_from_disk,
    list_registered_runtimes, validate_runtime_installation,
};
use localdev_win::{
    PortConflictReport, PrerequisiteCheck, PrerequisiteState, inspect_service_ports_for_web,
    run_prerequisite_checks,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeReadinessState {
    Ready,
    Warning,
    Incomplete,
    NotInstalled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeReadinessItem {
    pub kind: RuntimeKind,
    pub label: String,
    pub required_for: String,
    pub optional: bool,
    pub state: RuntimeReadinessState,
    pub managed_count: usize,
    pub incomplete_count: usize,
    pub external_count: usize,
    pub active_label: Option<String>,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaBundleReadinessItem {
    pub state: RuntimeReadinessState,
    pub certificate_count: usize,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnboardingStatus {
    pub app_version: String,
    pub needs_onboarding: bool,
    pub has_saved_settings: bool,
    pub onboarding_completed: bool,
    pub data_root: String,
    pub metadata_dir: String,
    pub data_root_missing: bool,
    pub data_root_inspection: DataRootInspection,
    pub existing_root_detected: bool,
    pub helper: HelperStatus,
    pub prerequisites: Vec<PrerequisiteCheck>,
    pub port_conflicts: Vec<PortConflictReport>,
    pub runtimes: Vec<RuntimeReadinessItem>,
    pub ca_bundle: CaBundleReadinessItem,
    pub detected_archives_count: usize,
    pub setup_warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnboardingCompleteResult {
    pub settings: AppSettings,
    pub marker: DataRootMarker,
    pub inspection: DataRootInspection,
    pub discovered_runtimes_count: usize,
    pub incomplete_runtimes_count: usize,
    pub helper: HelperStatus,
}

fn count_incomplete_for_kind(paths: &StoragePaths, db: &MetadataDb, kind: RuntimeKind) -> usize {
    let Ok(registered) = list_registered_runtimes(db) else {
        return 0;
    };
    registered
        .into_iter()
        .filter(|r| r.kind == kind)
        .filter(|r| {
            if matches!(
                r.install_status,
                InstallStatus::Invalid | InstallStatus::Interrupted | InstallStatus::Staging
            ) {
                return true;
            }
            match validate_runtime_installation(paths, db, &r.id) {
                Ok(report) => !report.valid,
                Err(_) => true,
            }
        })
        .count()
}

struct RuntimeCounts {
    managed: usize,
    incomplete: usize,
    external: usize,
    active_label: Option<String>,
}

fn build_item(
    kind: RuntimeKind,
    label: &str,
    required_for: &str,
    optional: bool,
    counts: RuntimeCounts,
    missing_remediation: &str,
) -> RuntimeReadinessItem {
    let RuntimeCounts {
        managed: managed_count,
        incomplete: incomplete_count,
        external: external_count,
        active_label,
    } = counts;
    let valid_managed = managed_count.saturating_sub(incomplete_count);
    let (state, detail, remediation) = if incomplete_count > 0 && valid_managed == 0 {
        (
            RuntimeReadinessState::Incomplete,
            format!(
                "{incomplete_count} managed installation(s) are incomplete, interrupted, or failed validation."
            ),
            Some(
                "Open Runtimes to run Recovery or remove the incomplete entry and re-import a verified official archive."
                    .into(),
            ),
        )
    } else if incomplete_count > 0 {
        (
            RuntimeReadinessState::Warning,
            format!(
                "{valid_managed} valid managed installation(s) available; {incomplete_count} incomplete entry needs attention."
            ),
            Some("Open Runtimes to inspect or recover the incomplete installation.".into()),
        )
    } else if valid_managed > 0 {
        let mut msg = format!("{valid_managed} managed installation(s) ready.");
        if external_count > 0 {
            msg.push_str(&format!(
                " {external_count} external install(s) detected read-only."
            ));
        }
        (RuntimeReadinessState::Ready, msg, None)
    } else if external_count > 0 {
        (
            RuntimeReadinessState::NotInstalled,
            format!(
                "No managed runtime imported yet. {external_count} external install(s) detected read-only (never modified or auto-adopted)."
            ),
            Some(missing_remediation.into()),
        )
    } else {
        (
            RuntimeReadinessState::NotInstalled,
            "Not imported yet.".into(),
            Some(missing_remediation.into()),
        )
    };

    RuntimeReadinessItem {
        kind,
        label: label.into(),
        required_for: required_for.into(),
        optional,
        state,
        managed_count,
        incomplete_count,
        external_count,
        active_label,
        detail,
        remediation,
    }
}

pub fn build_runtime_readiness(
    paths: &StoragePaths,
    db: &MetadataDb,
    settings: &AppSettings,
) -> Vec<RuntimeReadinessItem> {
    let data_root_present = paths.data_root().is_dir();

    let php_managed = if data_root_present {
        discover_managed_php_installations(paths, db).unwrap_or_default()
    } else {
        Vec::new()
    };
    let php_external = detect_external_php_installations();
    let php_incomplete = if data_root_present {
        count_incomplete_for_kind(paths, db, RuntimeKind::Php)
    } else {
        0
    };
    let php_active = php_managed
        .iter()
        .find(|p| p.runtime_id.as_deref() == settings.default_php_runtime_id.as_deref())
        .or_else(|| php_managed.first())
        .map(|p| {
            format!(
                "PHP {} ({} {})",
                p.version,
                if p.is_nts { "NTS" } else { "TS" },
                p.arch
            )
        });

    let active_php_ctx = if data_root_present {
        get_composer_php_context(paths, db).ok().flatten()
    } else {
        None
    };
    let probe_owned = active_php_ctx.as_ref().map(|p| {
        (
            PathBuf::from(&p.php_exe),
            p.php_ini.as_deref().map(PathBuf::from),
        )
    });
    let probe_ref = probe_owned
        .as_ref()
        .map(|(exe, ini)| (exe.as_path(), ini.as_deref()));

    let comp_managed = if data_root_present {
        discover_managed_composers(paths, db, probe_ref).unwrap_or_default()
    } else {
        Vec::new()
    };
    let comp_external = detect_external_composers(probe_ref);
    let comp_incomplete = if data_root_present {
        count_incomplete_for_kind(paths, db, RuntimeKind::Composer)
    } else {
        0
    };
    let comp_active = comp_managed
        .iter()
        .find(|c| Some(c.id.as_str()) == settings.default_composer_runtime_id.as_deref())
        .or_else(|| comp_managed.first())
        .map(|c| {
            c.version
                .as_deref()
                .map(|v| format!("Composer {v}"))
                .unwrap_or_else(|| c.id.clone())
        });

    let nginx_managed = if data_root_present {
        discover_managed_nginx_installations(paths, db).unwrap_or_default()
    } else {
        Vec::new()
    };
    let nginx_incomplete = if data_root_present {
        count_incomplete_for_kind(paths, db, RuntimeKind::Nginx)
    } else {
        0
    };
    let nginx_active = nginx_managed
        .iter()
        .find(|n| Some(n.id.as_str()) == settings.default_nginx_runtime_id.as_deref())
        .or_else(|| nginx_managed.first())
        .map(|n| format!("Nginx {}", n.version));

    let apache_managed = if data_root_present {
        discover_managed_apache_installations(paths, db).unwrap_or_default()
    } else {
        Vec::new()
    };
    let apache_external = detect_external_apache_installations();
    let apache_incomplete = if data_root_present {
        count_incomplete_for_kind(paths, db, RuntimeKind::Apache)
    } else {
        0
    };
    let apache_active = apache_managed
        .iter()
        .find(|a| Some(a.id.as_str()) == settings.default_apache_runtime_id.as_deref())
        .or_else(|| apache_managed.first())
        .map(|a| format!("Apache {}", a.info.version));

    let mysql_managed = if data_root_present {
        discover_managed_mysql_installations(paths, db).unwrap_or_default()
    } else {
        Vec::new()
    };
    let mysql_external = detect_external_mysql_installations();
    let mysql_incomplete = if data_root_present {
        count_incomplete_for_kind(paths, db, RuntimeKind::Mysql)
    } else {
        0
    };
    let mysql_active = mysql_managed
        .iter()
        .find(|m| Some(m.id.as_str()) == settings.default_mysql_runtime_id.as_deref())
        .or_else(|| mysql_managed.first())
        .map(|m| format!("MySQL {}", m.info.version.raw));

    vec![
        build_item(
            RuntimeKind::Php,
            "PHP (NTS x64)",
            "CLI, Artisan, Composer & Apache FastCGI",
            true,
            RuntimeCounts {
                managed: php_managed.len(),
                incomplete: php_incomplete,
                external: php_external.len(),
                active_label: php_active,
            },
            "Open Runtimes to import an official PHP NTS x64 ZIP (no automatic downloads).",
        ),
        build_item(
            RuntimeKind::Composer,
            "Composer",
            "Laravel dependencies & project creation",
            true,
            RuntimeCounts {
                managed: comp_managed.len(),
                incomplete: comp_incomplete,
                external: comp_external.len(),
                active_label: comp_active,
            },
            "Open Runtimes to import a verified composer.phar archive.",
        ),
        build_item(
            RuntimeKind::Nginx,
            "Nginx for Windows",
            "Bundled web server & instant .test domains (BSD-2-Clause)",
            true,
            RuntimeCounts {
                managed: nginx_managed.len(),
                incomplete: nginx_incomplete,
                external: 0,
                active_label: nginx_active,
            },
            "Bundled Nginx auto-provisions on launch. Click Retry Setup if missing.",
        ),
        build_item(
            RuntimeKind::Apache,
            "Apache HTTP Server + mod_fcgid",
            "Local web server & .test VirtualHosts",
            true,
            RuntimeCounts {
                managed: apache_managed.len(),
                incomplete: apache_incomplete,
                external: apache_external.len(),
                active_label: apache_active,
            },
            "Open Runtimes to import an Apache 2.4 Win64 ZIP (Apache Lounge).",
        ),
        build_item(
            RuntimeKind::Mysql,
            "MySQL 8.4 LTS",
            "Local database server (GPLv2, bundled standalone)",
            true,
            RuntimeCounts {
                managed: mysql_managed.len(),
                incomplete: mysql_incomplete,
                external: mysql_external.len(),
                active_label: mysql_active,
            },
            "Bundled MySQL 8.4 LTS auto-provisions on launch, or import a verified official Win64 ZIP under Runtimes.",
        ),
    ]
}

fn build_ca_readiness(paths: &StoragePaths) -> CaBundleReadinessItem {
    if !paths.data_root().is_dir() {
        return CaBundleReadinessItem {
            state: RuntimeReadinessState::NotInstalled,
            certificate_count: 0,
            detail: "Data root not initialized yet.".into(),
            remediation: Some(
                "After setup, import cacert.pem in Runtimes → PHP so Composer and Laravel HTTPS requests succeed."
                    .into(),
            ),
        };
    }
    let info = inspect_managed_ca_bundle(paths);
    if info.exists && info.certificate_count > 0 {
        CaBundleReadinessItem {
            state: RuntimeReadinessState::Ready,
            certificate_count: info.certificate_count,
            detail: format!(
                "{} certificate(s) available at {}.",
                info.certificate_count, info.path
            ),
            remediation: None,
        }
    } else if info.exists {
        CaBundleReadinessItem {
            state: RuntimeReadinessState::Warning,
            certificate_count: 0,
            detail: "CA bundle file exists but contains no valid certificates.".into(),
            remediation: Some(
                "Re-import a valid Mozilla cacert.pem bundle in Runtimes → PHP.".into(),
            ),
        }
    } else {
        CaBundleReadinessItem {
            state: RuntimeReadinessState::NotInstalled,
            certificate_count: 0,
            detail: "No managed CA bundle (cacert.pem) imported yet.".into(),
            remediation: Some(
                "Import cacert.pem in Runtimes → PHP so Composer and curl HTTPS verification work cleanly."
                    .into(),
            ),
        }
    }
}

pub fn build_onboarding_status(
    paths: &StoragePaths,
    db: &MetadataDb,
) -> Result<OnboardingStatus, ApiError> {
    let settings = db.get_settings().map_err(ApiError::from)?;
    let has_saved_settings = db.has_saved_settings().map_err(ApiError::from)?;
    let data_root_path = PathBuf::from(&settings.data_root);
    let data_root_inspection = inspect_data_root(&data_root_path);
    let existing_root_detected =
        data_root_inspection.has_marker || data_root_inspection.has_existing_layout;
    let needs_onboarding = !settings.onboarding_completed && !has_saved_settings;
    let data_root_missing =
        (settings.onboarding_completed || has_saved_settings) && !data_root_inspection.is_directory;

    let helper = check_bundled_helper(env!("CARGO_PKG_VERSION"));
    let prerequisites = run_prerequisite_checks(&data_root_path);
    let (web_service, web_port) = if settings.default_nginx_runtime_id.is_some() {
        ("nginx", settings.nginx_port)
    } else if settings.default_apache_runtime_id.is_some() {
        ("apache", settings.apache_port)
    } else {
        ("web", settings.nginx_port)
    };
    let port_conflicts = inspect_service_ports_for_web(web_service, web_port, settings.mysql_port);
    let runtimes = build_runtime_readiness(paths, db, &settings);
    let ca_bundle = build_ca_readiness(paths);
    let detected_archives_count = if data_root_inspection.is_directory {
        detect_downloaded_archives(&paths.cache_downloads_dir()).len()
    } else {
        0
    };

    let mut setup_warnings = Vec::new();
    if data_root_missing {
        setup_warnings.push(format!(
            "Configured Data Root '{}' is missing or inaccessible. LocalDev Studio will not recreate it automatically.",
            settings.data_root
        ));
    }
    if let Some(ref marker_err) = data_root_inspection.marker_error {
        setup_warnings.push(format!("Data Root marker issue: {marker_err}"));
    }
    if helper.state != HelperStatusState::Ready {
        setup_warnings.push(helper.message.clone());
    }
    if prerequisites
        .iter()
        .any(|p| p.id == "vc_redist_x64" && p.state != PrerequisiteState::Ready)
    {
        setup_warnings.push(
            "Visual C++ Redistributable (x64) is missing or outdated — required before running PHP, Apache, or MySQL."
                .into(),
        );
    }
    if runtimes.iter().any(|r| r.incomplete_count > 0) {
        setup_warnings.push(
            "One or more imported runtime installations are incomplete. Open Runtimes to recover or re-import."
                .into(),
        );
    }
    if data_root_inspection.warnings.has_spaces
        || data_root_inspection.warnings.exceeds_recommended_length
        || data_root_inspection.warnings.in_program_files
    {
        setup_warnings.push(
            "Data Root path contains spaces, exceeds 64 characters, or is under Program Files. Prefer a short path such as C:\\LocalDev."
                .into(),
        );
    }

    Ok(OnboardingStatus {
        app_version: env!("CARGO_PKG_VERSION").into(),
        needs_onboarding,
        has_saved_settings,
        onboarding_completed: settings.onboarding_completed,
        data_root: settings.data_root,
        metadata_dir: paths.metadata_dir().display().to_string(),
        data_root_missing,
        data_root_inspection,
        existing_root_detected,
        helper,
        prerequisites,
        port_conflicts,
        runtimes,
        ca_bundle,
        detected_archives_count,
        setup_warnings,
    })
}

pub fn complete_onboarding_impl(
    db: &mut MetadataDb,
    data_root_raw: String,
    use_existing: bool,
) -> Result<OnboardingCompleteResult, ApiError> {
    let trimmed = data_root_raw.trim().to_string();
    let mut settings = db.get_settings().map_err(ApiError::from)?;
    settings.data_root = trimmed.clone();
    settings.onboarding_completed = true;
    settings.validate().map_err(ApiError::from)?;

    let target_path = PathBuf::from(&trimmed);
    let pre_inspection = inspect_data_root(&target_path);
    if !pre_inspection.valid {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            pre_inspection
                .validation_error
                .unwrap_or_else(|| "Invalid Data Root path.".into()),
        ));
    }
    if use_existing && !pre_inspection.is_directory {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!(
                "Existing Data Root directory was not found: {}",
                target_path.display()
            ),
        )
        .with_remediation(
            "Verify the drive is connected and pick the folder containing your existing LocalDev data, or choose 'Initialize New Data Root'.",
        ));
    }
    if let Some(marker_err) = pre_inspection.marker_error {
        return Err(ApiError::new(ErrorCode::ConfigError, marker_err).with_remediation(
            "Inspect or back up .localdev-root.json manually before proceeding. LocalDev Studio never overwrites a corrupt marker.",
        ));
    }

    let paths =
        StoragePaths::from_env_with_data_root(target_path.clone()).map_err(ApiError::from)?;
    paths.ensure_layout().map_err(ApiError::from)?;

    let new_root_id = Uuid::new_v4().to_string();
    let marker = write_data_root_marker(&target_path, env!("CARGO_PKG_VERSION"), &new_root_id)
        .map_err(ApiError::from)?;

    db.save_settings(&settings).map_err(ApiError::from)?;

    let discovered = discover_runtimes_from_disk(&paths, db).unwrap_or_default();
    let incomplete_runtimes_count = [
        RuntimeKind::Php,
        RuntimeKind::Composer,
        RuntimeKind::Nginx,
        RuntimeKind::Apache,
        RuntimeKind::Mysql,
    ]
    .into_iter()
    .map(|kind| count_incomplete_for_kind(&paths, db, kind))
    .sum();

    let inspection = inspect_data_root(&target_path);
    let helper = check_bundled_helper(env!("CARGO_PKG_VERSION"));

    tracing::info!(
        data_root = %target_path.display(),
        use_existing,
        root_id = %marker.root_id,
        discovered_runtimes = discovered.len(),
        incomplete_runtimes = incomplete_runtimes_count,
        helper_state = ?helper.state,
        "Onboarding completed"
    );

    Ok(OnboardingCompleteResult {
        settings,
        marker,
        inspection,
        discovered_runtimes_count: discovered.len(),
        incomplete_runtimes_count,
        helper,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_status_does_not_create_missing_data_root() {
        let tmp = tempfile::tempdir().unwrap();
        let meta = tmp.path().join("meta");
        let missing_root = tmp.path().join("not_created_yet");
        let paths = StoragePaths::new(meta.clone(), missing_root.clone()).unwrap();
        paths.ensure_metadata_dir().unwrap();
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

        let settings = AppSettings {
            data_root: missing_root.display().to_string(),
            ..Default::default()
        };
        // Save settings in DB without creating missing_root on disk.
        db.save_settings(&settings).unwrap();

        let status = build_onboarding_status(&paths, &db).unwrap();
        assert!(!missing_root.exists());
        assert!(status.data_root_missing);
        assert!(!status.needs_onboarding);
        assert!(status.setup_warnings.iter().any(|w| w.contains("missing")));
    }

    #[test]
    fn complete_onboarding_preserves_existing_marker_and_rejects_missing_existing_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let meta = tmp.path().join("meta");
        let data = tmp.path().join("data_root");
        let paths = StoragePaths::new(meta.clone(), data.clone()).unwrap();
        paths.ensure_metadata_dir().unwrap();
        let mut db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

        // use_existing=true must refuse a non-existent directory and NOT create it.
        let err = complete_onboarding_impl(&mut db, data.display().to_string(), true).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(!data.exists());

        // Initialize fresh Data Root.
        let res1 = complete_onboarding_impl(&mut db, data.display().to_string(), false).unwrap();
        assert!(data.is_dir());
        assert!(data.join(".localdev-root.json").is_file());
        assert!(res1.settings.onboarding_completed);

        // Place a sentinel user file and re-run use_existing=true; both file & root_id preserved.
        let sentinel = data.join("projects").join("keep-me.txt");
        std::fs::write(&sentinel, "user-data").unwrap();
        let res2 = complete_onboarding_impl(&mut db, data.display().to_string(), true).unwrap();
        assert_eq!(res2.marker.root_id, res1.marker.root_id);
        assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "user-data");
    }
}
