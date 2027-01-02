use std::path::Path;

use localdev_composer::discover_managed_composers;
use localdev_core::{ApiError, MetadataDb, SecretRedactor, StoragePaths};
use localdev_mysql::{
    MysqlConfigSettings, apply_managed_my_ini, create_mysql_instance,
    discover_managed_mysql_installations, initialize_mysql_instance,
};
use localdev_nginx::{discover_managed_nginx_installations, write_managed_nginx_conf};
use localdev_php::{
    ExtensionToggle, discover_managed_php_installations, ensure_managed_ini_from_template,
    import_ca_bundle, inspect_managed_ca_bundle, update_managed_php_ini,
};
use localdev_runtime::{
    ChecksumAlgorithm, DistributionSource, ExtractionLimits, ImportRuntimeRequest, RuntimeArch,
    RuntimeKind, VerificationStatus, extract_zip_securely, import_runtime_archive,
    verify_archive_checksum,
};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

pub const DEFAULT_MYSQL_INSTANCE_ID: &str = "default";

pub const BUNDLED_RUNTIMES_DIR_NAME: &str = "bundled-runtimes";
pub const BUNDLED_MANIFEST_FILENAME: &str = "bundle-manifest.json";

/// Extensions required out of the box so fresh Laravel (SQLite & MySQL) and Composer work immediately.
pub const DEFAULT_LARAVEL_PHP_EXTENSIONS: &[&str] = &[
    "openssl",
    "mbstring",
    "fileinfo",
    "curl",
    "pdo_sqlite",
    "sqlite3",
    "pdo_mysql",
    "mysqli",
    "zip",
];

/// Idempotently enables standard Laravel/Composer PHP extensions (plus optional extra extensions
/// whose DLL exists in `ext/`) in a managed PHP's `php.ini`. Returns an error if `php.ini` update
/// or validation fails so callers like `php_fix_laravel_extensions` can surface real diagnostics.
pub fn try_ensure_default_laravel_extensions(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: &str,
    extra_extensions: &[String],
) -> Result<Vec<String>, String> {
    let phps = discover_managed_php_installations(paths, db)
        .map_err(|e| format!("Failed to inspect managed PHP runtimes: {e}"))?;
    let php = phps
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(runtime_id))
        .ok_or_else(|| format!("Managed PHP runtime '{runtime_id}' not found."))?;
    let install_dir = Path::new(&php.executable_path)
        .parent()
        .ok_or_else(|| format!("Invalid PHP executable path: {}", php.executable_path))?;
    let ini_path = ensure_managed_ini_from_template(paths, runtime_id, install_dir)
        .map_err(|e| format!("Failed to prepare managed php.ini: {e}"))?;
    let ini_raw = std::fs::read_to_string(&ini_path).unwrap_or_default();
    let ini_has_ext = |ext: &str| -> bool {
        let lower = ext.to_ascii_lowercase();
        let dll = format!("php_{lower}.dll");
        ini_raw.lines().any(|raw_line| {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') {
                return false;
            }
            if let Some((k, v)) = trimmed.split_once('=')
                && k.trim().eq_ignore_ascii_case("extension")
            {
                let val = v
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_ascii_lowercase();
                return val == lower || val == dll;
            }
            false
        })
    };

    let mut desired: Vec<String> = DEFAULT_LARAVEL_PHP_EXTENSIONS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for ext in extra_extensions {
        let norm = ext.trim().to_ascii_lowercase();
        if !norm.is_empty()
            && norm.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !desired.iter().any(|e| e == &norm)
        {
            desired.push(norm);
        }
    }

    let mut toggles = Vec::new();
    let mut enabled_names = Vec::new();
    for ext in &desired {
        let already = php
            .enabled_extensions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ext))
            || ini_has_ext(ext);
        let dll = format!("php_{ext}.dll");
        let dll_available = php
            .available_extension_dlls
            .iter()
            .any(|d| d.eq_ignore_ascii_case(&dll));
        if !already && dll_available {
            toggles.push(ExtensionToggle {
                name: ext.to_string(),
                enabled: true,
            });
            enabled_names.push(ext.to_string());
        }
    }
    let ext_dir = install_dir.join("ext");
    let ext_dir_str = ext_dir
        .display()
        .to_string()
        .strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or_else(|| ext_dir.display().to_string());
    let normalize_dir = |s: &str| {
        s.trim()
            .trim_matches('"')
            .trim_matches('\'')
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let mut directives = std::collections::BTreeMap::new();
    // Inspect the actual active `extension_dir` directive inside `php.ini` — never rely on
    // `php.extension_dir` alone because `probe_php_binary` falls back to `install_dir\ext`.
    let active_ini_directives = localdev_php::parse_ini_directives(&ini_raw, &["extension_dir"]);
    let needs_ext_dir = ext_dir.is_dir()
        && active_ini_directives
            .get("extension_dir")
            .map(|cur| normalize_dir(cur) != normalize_dir(&ext_dir_str))
            .unwrap_or(true);
    if needs_ext_dir {
        directives.insert("extension_dir".into(), format!("\"{ext_dir_str}\""));
    }

    if toggles.is_empty() && directives.is_empty() {
        return Ok(Vec::new());
    }
    update_managed_php_ini(
        paths,
        runtime_id,
        Path::new(&php.executable_path),
        &ini_path,
        &directives,
        &toggles,
    )
    .map_err(|e| format!("Failed to update and validate managed php.ini: {e}"))?;
    Ok(enabled_names)
}

/// Idempotently enables standard Laravel/Composer PHP extensions in a managed PHP's `php.ini`
/// for every extension whose DLL exists in `ext/`. Returns the list of newly toggled extensions.
pub fn ensure_default_laravel_extensions(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: &str,
) -> Vec<String> {
    match try_ensure_default_laravel_extensions(paths, db, runtime_id, &[]) {
        Ok(names) => names,
        Err(err) => {
            tracing::warn!(runtime_id = %runtime_id, error = %err, "Failed to ensure default Laravel PHP extensions");
            Vec::new()
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BundledManifest {
    pub schema: u32,
    pub items: Vec<BundledRuntimeItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BundledRuntimeItem {
    /// `"php"`, `"composer"`, `"ca_bundle"`, `"nginx"`, `"mysql"`, or `"phpmyadmin"`.
    pub kind: String,
    pub id: String,
    pub version: String,
    pub arch: String,
    pub filename: String,
    pub sha256: String,
    pub license: String,
    pub url: String,
}

pub fn is_safe_bundled_filename(filename: &str) -> bool {
    !filename.is_empty()
        && !filename.contains("..")
        && !filename.contains('/')
        && !filename.contains('\\')
        && !filename.contains(':')
        && !filename.contains('\0')
        && !filename.contains('\r')
        && !filename.contains('\n')
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BundledProvisionReport {
    pub manifest_found: bool,
    pub provisioned: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledErrorEvent {
    pub errors: Vec<String>,
    pub remediation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledProgressEvent {
    pub step: usize,
    pub total: usize,
    pub label: String,
    /// `"running"`, `"done"`, `"skipped"`, or `"error"`.
    pub status: String,
    pub detail: String,
}

/// Idempotently imports any missing core runtimes (`ca_bundle`, `php`, `composer`) shipped inside
/// `<resource_dir>\bundled-runtimes\` into `<DataRoot>`.
///
/// - Never overwrites an existing runtime, CA bundle, project, or database.
/// - Strictly verifies SHA-256 via the existing `import_runtime_archive` / `import_ca_bundle`
///   pipelines.
/// - Auto-selects default PHP & Composer when none are selected yet and wires `cacert.pem` into
///   the active PHP runtime.
/// - Returns safely with `manifest_found: false` when running without bundled resources (e.g. dev mode).
pub fn provision_bundled_runtimes_from_dir(
    bundle_dir: &Path,
    paths: &StoragePaths,
    db: &MetadataDb,
    wire_ca_fn: impl Fn(&StoragePaths, &MetadataDb, &str) -> bool,
) -> BundledProvisionReport {
    provision_bundled_runtimes_with_progress(bundle_dir, paths, db, wire_ca_fn, |_| {})
}

pub fn provision_bundled_runtimes_with_progress(
    bundle_dir: &Path,
    paths: &StoragePaths,
    db: &MetadataDb,
    wire_ca_fn: impl Fn(&StoragePaths, &MetadataDb, &str) -> bool,
    on_progress: impl Fn(BundledProgressEvent),
) -> BundledProvisionReport {
    let redactor = SecretRedactor::new();
    provision_bundled_runtimes_with_redactor(
        bundle_dir,
        paths,
        db,
        &redactor,
        wire_ca_fn,
        on_progress,
    )
}

/// Idempotently creates and initializes the default managed MySQL instance (`<DataRoot>\data\mysql\default`)
/// if **no** managed MySQL instance exists yet. Picks the first conflict-free loopback port
/// (`3306` -> `3307` -> ...) so existing Laragon/XAMPP MySQL servers remain completely untouched.
fn auto_init_default_mysql_instance(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: &str,
    redactor: &SecretRedactor,
) -> Result<Option<(String, u16, Option<u16>)>, String> {
    let existing = db
        .list_mysql_instances()
        .map_err(|e| format!("Failed to list MySQL instances: {e}"))?;
    if !existing.is_empty() {
        return Ok(None);
    }

    let managed = discover_managed_mysql_installations(paths, db)
        .map_err(|e| format!("Failed to inspect managed MySQL runtimes: {e}"))?;
    let Some(inst) = managed.into_iter().find(|m| m.id == runtime_id) else {
        return Err(format!("Managed MySQL runtime '{runtime_id}' not found."));
    };

    let mut settings = db
        .get_settings()
        .map_err(|e| format!("Failed to read settings: {e}"))?;
    let preferred = settings.mysql_port;
    let fallback_start = if preferred == 3306 {
        3307
    } else {
        preferred.saturating_add(1)
    };
    let (chosen_port, shifted_from) =
        localdev_win::allocate_loopback_port(preferred, fallback_start, 50)
            .unwrap_or((fallback_start, Some(preferred)));

    let row = create_mysql_instance(
        paths,
        db,
        runtime_id,
        DEFAULT_MYSQL_INSTANCE_ID,
        "127.0.0.1",
        chosen_port,
    )
    .map_err(|e| format!("Failed to create default MySQL instance: {e}"))?;

    if settings.default_mysql_runtime_id.is_none() {
        settings.default_mysql_runtime_id = Some(runtime_id.to_string());
    }
    if settings.active_mysql_instance_id.is_none() {
        settings.active_mysql_instance_id = Some(row.id.clone());
    }
    settings.mysql_port = chosen_port;
    settings.mysql_auto_port_from = shifted_from;
    db.save_settings(&settings)
        .map_err(|e| format!("Failed to save MySQL port settings: {e}"))?;

    initialize_mysql_instance(paths, db, &inst.info, &row.id, redactor)
        .map_err(|e| format!("Failed to initialize default MySQL instance: {e}"))?;

    let cfg = MysqlConfigSettings {
        bind_address: "127.0.0.1".into(),
        port: chosen_port,
        ..Default::default()
    };
    apply_managed_my_ini(paths, &row.id, &inst.info, Path::new(&row.data_dir), &cfg)
        .map_err(|e| format!("Failed to write default MySQL my.ini: {e}"))?;

    // Sync phpMyAdmin config if already installed.
    if let Some(pma_dir) = crate::phpmyadmin::find_phpmyadmin_web_dir(paths) {
        let _ = crate::phpmyadmin::ensure_phpmyadmin_config(&pma_dir, chosen_port);
    }

    Ok(Some((row.id, chosen_port, shifted_from)))
}

pub fn provision_bundled_runtimes_with_redactor(
    bundle_dir: &Path,
    paths: &StoragePaths,
    db: &MetadataDb,
    redactor: &SecretRedactor,
    wire_ca_fn: impl Fn(&StoragePaths, &MetadataDb, &str) -> bool,
    on_progress: impl Fn(BundledProgressEvent),
) -> BundledProvisionReport {
    let manifest_path = bundle_dir.join(BUNDLED_MANIFEST_FILENAME);
    if !manifest_path.is_file() {
        return BundledProvisionReport::default();
    }

    let raw = match std::fs::read_to_string(&manifest_path) {
        Ok(s) => s,
        Err(e) => {
            return BundledProvisionReport {
                manifest_found: true,
                errors: vec![format!("Failed reading bundle manifest: {e}")],
                ..Default::default()
            };
        }
    };

    let raw_trimmed = raw.trim_start_matches('\u{feff}');
    let manifest: BundledManifest = match serde_json::from_str(raw_trimmed) {
        Ok(m) => m,
        Err(e) => {
            return BundledProvisionReport {
                manifest_found: true,
                errors: vec![format!("Invalid bundle manifest JSON: {e}")],
                ..Default::default()
            };
        }
    };

    let mut report = BundledProvisionReport {
        manifest_found: true,
        ..Default::default()
    };

    // Provision in dependency order: CA -> PHP -> Composer -> Nginx -> MySQL -> phpMyAdmin.
    let mut items = manifest.items;
    items.sort_by_key(|it| match it.kind.as_str() {
        "ca_bundle" => 0,
        "php" => 1,
        "composer" => 2,
        "nginx" => 3,
        "mysql" => 4,
        "phpmyadmin" => 5,
        _ => 6,
    });

    let total_steps = items.len().max(1);
    for (idx, item) in items.into_iter().enumerate() {
        let step_num = idx + 1;
        let step_label = match item.kind.as_str() {
            "ca_bundle" => "Mozilla CA Bundle (cacert.pem)".to_string(),
            "php" => format!("PHP {} (NTS x64)", item.version),
            "composer" => format!("Composer {}", item.version),
            "nginx" => format!("Nginx {}", item.version),
            "mysql" => format!("MySQL {} LTS", item.version),
            "phpmyadmin" => format!("phpMyAdmin {}", item.version),
            other => other.to_string(),
        };
        on_progress(BundledProgressEvent {
            step: step_num,
            total: total_steps,
            label: step_label.clone(),
            status: "running".into(),
            detail: format!("Preparing {step_label}…"),
        });
        if !is_safe_bundled_filename(&item.filename) {
            let msg = format!("Skipped unsafe bundled filename '{}'", item.filename);
            on_progress(BundledProgressEvent {
                step: step_num,
                total: total_steps,
                label: step_label,
                status: "error".into(),
                detail: msg.clone(),
            });
            report.errors.push(msg);
            continue;
        }
        let archive_path = bundle_dir.join(&item.filename);
        if !archive_path.is_file() {
            let msg = format!("Missing bundled file '{}'", item.filename);
            on_progress(BundledProgressEvent {
                step: step_num,
                total: total_steps,
                label: step_label,
                status: "error".into(),
                detail: msg.clone(),
            });
            report.errors.push(msg);
            continue;
        }
        match localdev_core::paths::is_reparse_point(&archive_path) {
            Ok(true) => {
                let msg = format!(
                    "Refused symlink or reparse-point bundled file '{}'",
                    item.filename
                );
                on_progress(BundledProgressEvent {
                    step: step_num,
                    total: total_steps,
                    label: step_label,
                    status: "error".into(),
                    detail: msg.clone(),
                });
                report.errors.push(msg);
                continue;
            }
            Err(e) => {
                let msg = format!("Failed to inspect bundled file '{}': {e}", item.filename);
                on_progress(BundledProgressEvent {
                    step: step_num,
                    total: total_steps,
                    label: step_label,
                    status: "error".into(),
                    detail: msg.clone(),
                });
                report.errors.push(msg);
                continue;
            }
            Ok(false) => {}
        }

        match item.kind.as_str() {
            "ca_bundle" => {
                let existing = inspect_managed_ca_bundle(paths);
                if existing.exists && existing.certificate_count > 0 {
                    report.skipped.push("ca_bundle".into());
                    on_progress(BundledProgressEvent {
                        step: step_num,
                        total: total_steps,
                        label: step_label,
                        status: "skipped".into(),
                        detail: "Already installed.".into(),
                    });
                    continue;
                }
                match import_ca_bundle(
                    paths,
                    &archive_path,
                    Some(&item.sha256),
                    &CancellationToken::new(),
                ) {
                    Ok(res) => {
                        let msg = format!("CA bundle ({} certs)", res.certificate_count);
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "done".into(),
                            detail: format!("Installed {msg}."),
                        });
                        report.provisioned.push(msg);
                    }
                    Err(e) => {
                        let msg = format!("Bundled CA bundle import failed: {e}");
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "error".into(),
                            detail: msg.clone(),
                        });
                        report.errors.push(msg);
                    }
                }
            }
            "php" => {
                let existing = discover_managed_php_installations(paths, db).unwrap_or_default();
                if !existing.is_empty() {
                    report.skipped.push("php".into());
                    on_progress(BundledProgressEvent {
                        step: step_num,
                        total: total_steps,
                        label: step_label,
                        status: "skipped".into(),
                        detail: "Already installed.".into(),
                    });
                    continue;
                }
                let req = ImportRuntimeRequest {
                    id: item.id.clone(),
                    kind: RuntimeKind::Php,
                    version: item.version.clone(),
                    arch: RuntimeArch::X64,
                    archive_path: archive_path.display().to_string(),
                    signature_path: None,
                    checksum_algorithm: ChecksumAlgorithm::Sha256,
                    expected_checksum: Some(item.sha256.clone()),
                    allow_unverified: false,
                    required_relative_files: vec![],
                    notes: Some(format!("Bundled offline release ({})", item.license)),
                    source: DistributionSource::OfficialGuide,
                };
                match import_runtime_archive(
                    paths,
                    db,
                    &req,
                    &ExtractionLimits::default(),
                    &CancellationToken::new(),
                ) {
                    Ok(meta) => {
                        if let Ok(mut settings) = db.get_settings()
                            && settings.default_php_runtime_id.is_none()
                        {
                            settings.default_php_runtime_id = Some(meta.id.clone());
                            let _ = db.save_settings(&settings);
                        }
                        let _ = ensure_default_laravel_extensions(paths, db, &meta.id);
                        let _ = wire_ca_fn(paths, db, &meta.id);
                        let msg = format!("PHP {}", meta.version);
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "done".into(),
                            detail: format!("Installed {msg} with Laravel extensions."),
                        });
                        report.provisioned.push(msg);
                    }
                    Err(e) => {
                        let msg = format!("Bundled PHP import failed: {e}");
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "error".into(),
                            detail: msg.clone(),
                        });
                        report.errors.push(msg);
                    }
                }
            }
            "composer" => {
                let existing = discover_managed_composers(paths, db, None).unwrap_or_default();
                if !existing.is_empty() {
                    report.skipped.push("composer".into());
                    on_progress(BundledProgressEvent {
                        step: step_num,
                        total: total_steps,
                        label: step_label,
                        status: "skipped".into(),
                        detail: "Already installed.".into(),
                    });
                    continue;
                }
                let req = ImportRuntimeRequest {
                    id: item.id.clone(),
                    kind: RuntimeKind::Composer,
                    version: item.version.clone(),
                    arch: RuntimeArch::X64,
                    archive_path: archive_path.display().to_string(),
                    signature_path: None,
                    checksum_algorithm: ChecksumAlgorithm::Sha256,
                    expected_checksum: Some(item.sha256.clone()),
                    allow_unverified: false,
                    required_relative_files: vec![],
                    notes: Some(format!("Bundled offline release ({})", item.license)),
                    source: DistributionSource::OfficialGuide,
                };
                match import_runtime_archive(
                    paths,
                    db,
                    &req,
                    &ExtractionLimits::default(),
                    &CancellationToken::new(),
                ) {
                    Ok(meta) => {
                        if let Ok(mut settings) = db.get_settings()
                            && settings.default_composer_runtime_id.is_none()
                        {
                            settings.default_composer_runtime_id = Some(meta.id.clone());
                            let _ = db.save_settings(&settings);
                        }
                        let msg = format!("Composer {}", meta.version);
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "done".into(),
                            detail: format!("Installed {msg}."),
                        });
                        report.provisioned.push(msg);
                    }
                    Err(e) => {
                        let msg = format!("Bundled Composer import failed: {e}");
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "error".into(),
                            detail: msg.clone(),
                        });
                        report.errors.push(msg);
                    }
                }
            }
            "nginx" => {
                let existing = discover_managed_nginx_installations(paths, db).unwrap_or_default();
                if !existing.is_empty() {
                    report.skipped.push("nginx".into());
                    on_progress(BundledProgressEvent {
                        step: step_num,
                        total: total_steps,
                        label: step_label,
                        status: "skipped".into(),
                        detail: "Already installed.".into(),
                    });
                    continue;
                }
                let req = ImportRuntimeRequest {
                    id: item.id.clone(),
                    kind: RuntimeKind::Nginx,
                    version: item.version.clone(),
                    arch: RuntimeArch::X64,
                    archive_path: archive_path.display().to_string(),
                    signature_path: None,
                    checksum_algorithm: ChecksumAlgorithm::Sha256,
                    expected_checksum: Some(item.sha256.clone()),
                    allow_unverified: false,
                    required_relative_files: vec![],
                    notes: Some(format!(
                        "Bundled standalone archive ({}, mere aggregation)",
                        item.license
                    )),
                    source: DistributionSource::OfficialGuide,
                };
                match import_runtime_archive(
                    paths,
                    db,
                    &req,
                    &ExtractionLimits::default(),
                    &CancellationToken::new(),
                ) {
                    Ok(meta) => {
                        let mut detail = format!("Installed Nginx {}.", meta.version);
                        if let Ok(mut settings) = db.get_settings() {
                            if settings.default_nginx_runtime_id.is_none() {
                                settings.default_nginx_runtime_id = Some(meta.id.clone());
                            }
                            let preferred = settings.nginx_port;
                            let fallback_start = if preferred == 80 {
                                8080
                            } else {
                                preferred.saturating_add(1)
                            };
                            let (chosen_port, shifted_from) =
                                localdev_win::allocate_loopback_port(preferred, fallback_start, 50)
                                    .unwrap_or((fallback_start, Some(preferred)));
                            settings.nginx_port = chosen_port;
                            settings.nginx_auto_port_from = shifted_from;
                            let _ = db.save_settings(&settings);
                            if let Ok(installed) = discover_managed_nginx_installations(paths, db)
                                && let Some(inst) = installed.into_iter().find(|n| n.id == meta.id)
                            {
                                let _ = write_managed_nginx_conf(paths, &inst.info, chosen_port);
                            }
                            let shift_note = shifted_from
                                .map(|from| format!(" (auto-shifted from {from})"))
                                .unwrap_or_default();
                            detail = format!(
                                "Installed Nginx {} on 127.0.0.1:{chosen_port}{shift_note}.",
                                meta.version
                            );
                        }
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "done".into(),
                            detail,
                        });
                        report.provisioned.push(format!("Nginx {}", meta.version));
                    }
                    Err(e) => {
                        let msg = format!("Bundled Nginx import failed: {e}");
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "error".into(),
                            detail: msg.clone(),
                        });
                        report.errors.push(msg);
                    }
                }
            }
            "mysql" => {
                let existing = discover_managed_mysql_installations(paths, db).unwrap_or_default();
                let mysql_runtime_id = if let Some(first) = existing.first() {
                    report.skipped.push("mysql".into());
                    Some(first.id.clone())
                } else {
                    let req = ImportRuntimeRequest {
                        id: item.id.clone(),
                        kind: RuntimeKind::Mysql,
                        version: item.version.clone(),
                        arch: RuntimeArch::X64,
                        archive_path: archive_path.display().to_string(),
                        signature_path: None,
                        checksum_algorithm: ChecksumAlgorithm::Sha256,
                        expected_checksum: Some(item.sha256.clone()),
                        allow_unverified: false,
                        required_relative_files: vec![],
                        notes: Some(format!(
                            "Bundled standalone archive ({}, mere aggregation)",
                            item.license
                        )),
                        source: DistributionSource::OfficialGuide,
                    };
                    match import_runtime_archive(
                        paths,
                        db,
                        &req,
                        &ExtractionLimits::for_mysql(),
                        &CancellationToken::new(),
                    ) {
                        Ok(meta) => {
                            if let Ok(mut settings) = db.get_settings()
                                && settings.default_mysql_runtime_id.is_none()
                            {
                                settings.default_mysql_runtime_id = Some(meta.id.clone());
                                let _ = db.save_settings(&settings);
                            }
                            report.provisioned.push(format!("MySQL {}", meta.version));
                            Some(meta.id)
                        }
                        Err(e) => {
                            let msg = format!("Bundled MySQL import failed: {e}");
                            on_progress(BundledProgressEvent {
                                step: step_num,
                                total: total_steps,
                                label: step_label.clone(),
                                status: "error".into(),
                                detail: msg.clone(),
                            });
                            report.errors.push(msg);
                            None
                        }
                    }
                };

                if let Some(rt_id) = mysql_runtime_id {
                    on_progress(BundledProgressEvent {
                        step: step_num,
                        total: total_steps,
                        label: step_label.clone(),
                        status: "running".into(),
                        detail: "Initializing default MySQL database…".into(),
                    });
                    match auto_init_default_mysql_instance(paths, db, &rt_id, redactor) {
                        Ok(Some((inst_id, port, shifted_from))) => {
                            let shift_note = shifted_from
                                .map(|from| format!(" (auto-shifted from {from})"))
                                .unwrap_or_default();
                            let detail =
                                format!("Initialized '{inst_id}' on 127.0.0.1:{port}{shift_note}.");
                            on_progress(BundledProgressEvent {
                                step: step_num,
                                total: total_steps,
                                label: step_label,
                                status: "done".into(),
                                detail,
                            });
                            report
                                .provisioned
                                .push(format!("MySQL instance '{inst_id}' (:{port})"));
                        }
                        Ok(None) => {
                            on_progress(BundledProgressEvent {
                                step: step_num,
                                total: total_steps,
                                label: step_label,
                                status: "skipped".into(),
                                detail: "Already installed & initialized.".into(),
                            });
                        }
                        Err(e) => {
                            let msg = format!("Bundled MySQL auto-init failed: {e}");
                            on_progress(BundledProgressEvent {
                                step: step_num,
                                total: total_steps,
                                label: step_label.clone(),
                                status: "error".into(),
                                detail: msg.clone(),
                            });
                            report.errors.push(msg);
                        }
                    }
                }
            }
            "phpmyadmin" => {
                if crate::phpmyadmin::find_phpmyadmin_web_dir(paths).is_some() {
                    report.skipped.push("phpmyadmin".into());
                    on_progress(BundledProgressEvent {
                        step: step_num,
                        total: total_steps,
                        label: step_label,
                        status: "skipped".into(),
                        detail: "Already installed.".into(),
                    });
                    continue;
                }
                let cancel = CancellationToken::new();
                let verified = match verify_archive_checksum(
                    &archive_path,
                    ChecksumAlgorithm::Sha256,
                    Some(&item.sha256),
                    &cancel,
                ) {
                    Ok((_, status)) => status == VerificationStatus::Verified,
                    Err(e) => {
                        let msg = format!("Bundled phpMyAdmin verification failed: {e}");
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "error".into(),
                            detail: msg.clone(),
                        });
                        report.errors.push(msg);
                        continue;
                    }
                };
                if !verified {
                    let msg = format!(
                        "Bundled phpMyAdmin checksum mismatch for '{}'.",
                        item.filename
                    );
                    on_progress(BundledProgressEvent {
                        step: step_num,
                        total: total_steps,
                        label: step_label,
                        status: "error".into(),
                        detail: msg.clone(),
                    });
                    report.errors.push(msg);
                    continue;
                }
                let staging_dir = paths
                    .cache_staging_dir()
                    .join(format!("pma-{}", uuid::Uuid::new_v4().simple()));
                let active_mysql_port = db
                    .get_settings()
                    .ok()
                    .and_then(|s| {
                        s.active_mysql_instance_id
                            .as_deref()
                            .and_then(|id| db.get_mysql_instance(id).ok().flatten())
                            .map(|r| r.port)
                            .or(Some(s.mysql_port))
                    })
                    .unwrap_or(3306);
                let install_res = extract_zip_securely(
                    &archive_path,
                    &staging_dir,
                    &ExtractionLimits::default(),
                    &cancel,
                )
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    let target = crate::phpmyadmin::phpmyadmin_root_dir(paths);
                    crate::phpmyadmin::swap_phpmyadmin_dir_with_ops(
                        &staging_dir,
                        &target,
                        active_mysql_port,
                        |from, to| std::fs::rename(from, to),
                    )
                    .map_err(|e| e.message)
                });
                match install_res {
                    Ok(_) => {
                        let msg = format!("phpMyAdmin {}", item.version);
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "done".into(),
                            detail: format!("Installed {msg} (127.0.0.1 only)."),
                        });
                        report.provisioned.push(msg);
                    }
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&staging_dir);
                        let msg = format!("Bundled phpMyAdmin install failed: {e}");
                        on_progress(BundledProgressEvent {
                            step: step_num,
                            total: total_steps,
                            label: step_label,
                            status: "error".into(),
                            detail: msg.clone(),
                        });
                        report.errors.push(msg);
                    }
                }
            }
            other => {
                report.skipped.push(format!("unknown:{other}"));
            }
        }
    }

    // Ensure CA bundle is wired and default Laravel extensions enabled for active PHP.
    if let Ok(settings) = db.get_settings()
        && let Some(ref php_id) = settings.default_php_runtime_id
    {
        let _ = ensure_default_laravel_extensions(paths, db, php_id);
        if inspect_managed_ca_bundle(paths).exists {
            let _ = wire_ca_fn(paths, db, php_id);
        }
    }

    report
}

pub fn resolve_bundled_runtimes_dir(resource_dir: Option<&Path>) -> Option<std::path::PathBuf> {
    if let Some(res) = resource_dir {
        let candidate = res.join(BUNDLED_RUNTIMES_DIR_NAME);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join(BUNDLED_RUNTIMES_DIR_NAME);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

#[allow(dead_code)]
pub fn open_db_and_provision(
    bundle_dir: &Path,
    paths: &StoragePaths,
    wire_ca_fn: impl Fn(&StoragePaths, &MetadataDb, &str) -> bool,
) -> Result<BundledProvisionReport, ApiError> {
    let db = MetadataDb::open(&paths.metadata_db_path()).map_err(ApiError::from)?;
    Ok(provision_bundled_runtimes_from_dir(
        bundle_dir, paths, &db, wire_ca_fn,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_empty_report_when_no_bundle_manifest_exists() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        paths.ensure_layout().unwrap();
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
        let rep = provision_bundled_runtimes_from_dir(tmp.path(), &paths, &db, |_, _, _| false);
        assert!(!rep.manifest_found);
        assert!(rep.provisioned.is_empty());
        assert!(rep.errors.is_empty());
    }

    #[test]
    fn try_ensure_default_laravel_extensions_reports_missing_runtime_clearly() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        paths.ensure_layout().unwrap();
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();
        let err =
            try_ensure_default_laravel_extensions(&paths, &db, "php-missing", &[]).unwrap_err();
        assert!(err.contains("not found"));
    }

    #[test]
    fn rejects_checksum_mismatch_and_unsafe_filename_in_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        paths.ensure_layout().unwrap();
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

        let bundle = tmp.path().join("bundled");
        std::fs::create_dir_all(&bundle).unwrap();
        let bad_phar = b"<?php __HALT_COMPILER(); ?>dummy";
        std::fs::write(bundle.join("composer.phar"), bad_phar).unwrap();
        let actual_sha = localdev_domains::compute_bytes_sha256(bad_phar);
        assert_ne!(actual_sha, "0".repeat(64));

        let manifest = serde_json::json!({
            "schema": 1,
            "items": [
                {
                    "kind": "composer",
                    "id": "composer-bad",
                    "version": "2.11.4",
                    "arch": "x64",
                    "filename": "composer.phar",
                    "sha256": "0".repeat(64),
                    "license": "MIT",
                    "url": "https://getcomposer.org/"
                },
                {
                    "kind": "php",
                    "id": "php-bad",
                    "version": "8.4.29",
                    "arch": "x64",
                    "filename": "..\\escape.zip",
                    "sha256": "0".repeat(64),
                    "license": "PHP License v3.01",
                    "url": "https://windows.php.net/"
                },
                {
                    "kind": "php",
                    "id": "php-ads",
                    "version": "8.4.29",
                    "arch": "x64",
                    "filename": "php.zip:stream",
                    "sha256": "0".repeat(64),
                    "license": "PHP License v3.01",
                    "url": "https://windows.php.net/"
                },
                {
                    "kind": "php",
                    "id": "php-drive",
                    "version": "8.4.29",
                    "arch": "x64",
                    "filename": "C:php.zip",
                    "sha256": "0".repeat(64),
                    "license": "PHP License v3.01",
                    "url": "https://windows.php.net/"
                }
            ]
        });
        std::fs::write(
            bundle.join(BUNDLED_MANIFEST_FILENAME),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let rep = provision_bundled_runtimes_from_dir(&bundle, &paths, &db, |_, _, _| false);
        assert!(rep.manifest_found);
        assert!(rep.provisioned.is_empty());
        assert_eq!(rep.errors.len(), 4);
        assert!(!is_safe_bundled_filename("C:\\evil.zip"));
        assert!(!is_safe_bundled_filename("archive.zip:ads"));
        assert!(is_safe_bundled_filename(
            "php-8.4.29-nts-Win32-vs17-x64.zip"
        ));
    }

    #[test]
    fn rejects_mysql_and_phpmyadmin_checksum_mismatch_and_unsafe_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        paths.ensure_layout().unwrap();
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

        let bundle = tmp.path().join("bundled");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("mysql-8.4.13.1-winx64.zip"), b"PK\x03\x04fake").unwrap();
        std::fs::write(
            bundle.join("phpMyAdmin-5.2.3-all-languages.zip"),
            b"PK\x03\x04fake",
        )
        .unwrap();

        let manifest = serde_json::json!({
            "schema": 1,
            "items": [
                {
                    "kind": "mysql",
                    "id": "mysql-8.4.13.1",
                    "version": "8.4.13.1",
                    "arch": "x64",
                    "filename": "mysql-8.4.13.1-winx64.zip",
                    "sha256": "1".repeat(64),
                    "license": "GPLv2",
                    "url": "https://cdn.mysql.com/Downloads/MySQL-8.4/mysql-8.4.13.1-winx64.zip"
                },
                {
                    "kind": "phpmyadmin",
                    "id": "phpmyadmin-5.2.3",
                    "version": "5.2.3",
                    "arch": "all",
                    "filename": "phpMyAdmin-5.2.3-all-languages.zip",
                    "sha256": "2".repeat(64),
                    "license": "GPLv2",
                    "url": "https://files.phpmyadmin.net/phpMyAdmin/5.2.3/phpMyAdmin-5.2.3-all-languages.zip"
                },
                {
                    "kind": "phpmyadmin",
                    "id": "pma-escape",
                    "version": "5.2.3",
                    "arch": "all",
                    "filename": "../evil-pma.zip",
                    "sha256": "3".repeat(64),
                    "license": "GPLv2",
                    "url": "https://files.phpmyadmin.net/"
                }
            ]
        });
        std::fs::write(
            bundle.join(BUNDLED_MANIFEST_FILENAME),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let progress_labels = std::cell::RefCell::new(Vec::new());
        let rep = provision_bundled_runtimes_with_progress(
            &bundle,
            &paths,
            &db,
            |_, _, _| false,
            |ev| progress_labels.borrow_mut().push(ev.label),
        );
        let progress_labels = progress_labels.into_inner();
        assert!(rep.manifest_found);
        assert!(rep.provisioned.is_empty());
        assert_eq!(rep.errors.len(), 3);
        assert!(rep.errors.iter().any(|e| e.contains("MySQL import failed")));
        assert!(rep.errors.iter().any(|e| e.contains("checksum mismatch")));
        assert!(
            rep.errors
                .iter()
                .any(|e| e.contains("unsafe bundled filename"))
        );
        assert!(
            progress_labels
                .iter()
                .any(|l| l.contains("MySQL 8.4.13.1 LTS"))
        );
        assert!(
            progress_labels
                .iter()
                .any(|l| l.contains("phpMyAdmin 5.2.3"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn rejects_reparse_point_archive_in_bundle_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(tmp.path().join("meta"), tmp.path().join("data")).unwrap();
        paths.ensure_layout().unwrap();
        let db = MetadataDb::open(&paths.metadata_db_path()).unwrap();

        let bundle = tmp.path().join("bundled");
        let real_dir = tmp.path().join("real");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::create_dir_all(&real_dir).unwrap();
        let real_file = real_dir.join("composer.phar");
        std::fs::write(&real_file, b"<?php __HALT_COMPILER(); ?>dummy").unwrap();
        let sha = localdev_domains::compute_bytes_sha256(b"<?php __HALT_COMPILER(); ?>dummy");

        let link_path = bundle.join("composer.phar");
        let symlink_res = std::os::windows::fs::symlink_file(&real_file, &link_path);
        if symlink_res.is_err() {
            // Non-elevated Windows without Developer Mode may disallow file symlinks; verify
            // our directory-junction detection path via is_reparse_point directly instead.
            let junc_dir = bundle.join("junc");
            let status = std::process::Command::new("cmd.exe")
                .args([
                    "/c",
                    "mklink",
                    "/J",
                    &junc_dir.display().to_string(),
                    &real_dir.display().to_string(),
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success());
            assert!(localdev_core::paths::is_reparse_point(&junc_dir).unwrap());
            let _ = std::fs::remove_dir(&junc_dir);
            return;
        }

        let manifest = serde_json::json!({
            "schema": 1,
            "items": [{
                "kind": "composer",
                "id": "composer-link",
                "version": "2.11.4",
                "arch": "x64",
                "filename": "composer.phar",
                "sha256": sha,
                "license": "MIT",
                "url": "https://getcomposer.org/"
            }]
        });
        std::fs::write(
            bundle.join(BUNDLED_MANIFEST_FILENAME),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let rep = provision_bundled_runtimes_from_dir(&bundle, &paths, &db, |_, _, _| false);
        assert!(rep.provisioned.is_empty());
        assert!(
            rep.errors.iter().any(|e| e.contains("reparse-point")),
            "expected reparse-point rejection, got {:?}",
            rep.errors
        );
    }
}
