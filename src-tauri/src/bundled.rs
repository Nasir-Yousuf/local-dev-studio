use std::path::Path;

use localdev_composer::discover_managed_composers;
use localdev_core::{ApiError, MetadataDb, StoragePaths};
use localdev_php::{
    ExtensionToggle, discover_managed_php_installations, ensure_managed_ini_from_template,
    import_ca_bundle, inspect_managed_ca_bundle, update_managed_php_ini,
};
use localdev_runtime::{
    ChecksumAlgorithm, DistributionSource, ExtractionLimits, ImportRuntimeRequest, RuntimeArch,
    RuntimeKind, import_runtime_archive,
};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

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

/// Idempotently enables standard Laravel/Composer PHP extensions in a managed PHP's `php.ini`
/// for every extension whose DLL exists in `ext/`. Returns the list of newly toggled extensions.
pub fn ensure_default_laravel_extensions(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: &str,
) -> Vec<String> {
    let Ok(phps) = discover_managed_php_installations(paths, db) else {
        return Vec::new();
    };
    let Some(php) = phps
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(runtime_id))
    else {
        return Vec::new();
    };
    let Some(install_dir) = Path::new(&php.executable_path).parent() else {
        return Vec::new();
    };
    let Ok(ini_path) = ensure_managed_ini_from_template(paths, runtime_id, install_dir) else {
        return Vec::new();
    };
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
                let val = v.trim().trim_matches('"').to_ascii_lowercase();
                return val == lower || val == dll;
            }
            false
        })
    };

    let mut toggles = Vec::new();
    let mut enabled_names = Vec::new();
    for &ext in DEFAULT_LARAVEL_PHP_EXTENSIONS {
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
    let mut directives = std::collections::BTreeMap::new();
    let needs_ext_dir = ext_dir.is_dir()
        && php
            .extension_dir
            .as_deref()
            .map(|cur| !cur.trim_matches('"').eq_ignore_ascii_case(&ext_dir_str))
            .unwrap_or(true);
    if needs_ext_dir {
        directives.insert("extension_dir".into(), format!("\"{ext_dir_str}\""));
    }

    if toggles.is_empty() && directives.is_empty() {
        return Vec::new();
    }
    if update_managed_php_ini(
        paths,
        runtime_id,
        Path::new(&php.executable_path),
        &ini_path,
        &directives,
        &toggles,
    )
    .is_ok()
    {
        enabled_names
    } else {
        Vec::new()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BundledManifest {
    pub schema: u32,
    pub items: Vec<BundledRuntimeItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BundledRuntimeItem {
    /// `"php"`, `"composer"`, or `"ca_bundle"`.
    pub kind: String,
    pub id: String,
    pub version: String,
    pub arch: String,
    pub filename: String,
    pub sha256: String,
    pub license: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BundledProvisionReport {
    pub manifest_found: bool,
    pub provisioned: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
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

    // Process CA bundle first so it can be wired straight into PHP below.
    let mut items = manifest.items;
    items.sort_by_key(|it| match it.kind.as_str() {
        "ca_bundle" => 0,
        "php" => 1,
        "composer" => 2,
        _ => 3,
    });

    for item in items {
        if item.filename.contains("..")
            || item.filename.contains('/')
            || item.filename.contains('\\')
        {
            report.errors.push(format!(
                "Skipped unsafe bundled filename '{}'",
                item.filename
            ));
            continue;
        }
        let archive_path = bundle_dir.join(&item.filename);
        if !archive_path.is_file() {
            report
                .errors
                .push(format!("Missing bundled file '{}'", item.filename));
            continue;
        }

        match item.kind.as_str() {
            "ca_bundle" => {
                let existing = inspect_managed_ca_bundle(paths);
                if existing.exists && existing.certificate_count > 0 {
                    report.skipped.push("ca_bundle".into());
                    continue;
                }
                match import_ca_bundle(
                    paths,
                    &archive_path,
                    Some(&item.sha256),
                    &CancellationToken::new(),
                ) {
                    Ok(res) => {
                        report
                            .provisioned
                            .push(format!("CA bundle ({} certs)", res.certificate_count));
                    }
                    Err(e) => report
                        .errors
                        .push(format!("Bundled CA bundle import failed: {e}")),
                }
            }
            "php" => {
                let existing = discover_managed_php_installations(paths, db).unwrap_or_default();
                if !existing.is_empty() {
                    report.skipped.push("php".into());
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
                        report.provisioned.push(format!("PHP {}", meta.version));
                    }
                    Err(e) => report
                        .errors
                        .push(format!("Bundled PHP import failed: {e}")),
                }
            }
            "composer" => {
                let existing = discover_managed_composers(paths, db, None).unwrap_or_default();
                if !existing.is_empty() {
                    report.skipped.push("composer".into());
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
                        report
                            .provisioned
                            .push(format!("Composer {}", meta.version));
                    }
                    Err(e) => report
                        .errors
                        .push(format!("Bundled Composer import failed: {e}")),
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
        assert_eq!(rep.errors.len(), 2);
    }
}
