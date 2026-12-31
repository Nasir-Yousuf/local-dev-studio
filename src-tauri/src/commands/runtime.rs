use std::path::{Path, PathBuf};

use localdev_composer::*;
use localdev_core::*;
use localdev_php::*;
use localdev_runtime::*;
use serde::Serialize;
use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::{AppState, current_paths};

#[tauri::command]
pub fn runtime_get_vendor_guides() -> Vec<OfficialVendorGuide> {
    official_vendor_guides()
}

#[tauri::command]
pub fn runtime_list(state: State<'_, AppState>) -> Result<Vec<RuntimeMetadata>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_registered_runtimes(&db).map_err(ApiError::from)
}

#[tauri::command]
pub fn runtime_detect_downloads(state: State<'_, AppState>) -> Vec<DetectedArchive> {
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

pub(crate) fn try_wire_ca_into_php(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: &str,
) -> bool {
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

pub(crate) fn install_downloaded_offer_blocking(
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
            let _ = crate::bundled::ensure_default_laravel_extensions(paths, db, &meta.id);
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
pub async fn runtime_install_core_bundle(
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
pub async fn runtime_fetch_official_offers() -> Result<Vec<AvailableRuntimeOffer>, ApiError> {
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
pub async fn runtime_download_and_install(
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
pub async fn runtime_import_detected_archive(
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
        let limits = if req.kind == RuntimeKind::Mysql {
            ExtractionLimits::for_mysql()
        } else {
            ExtractionLimits::default()
        };
        let meta =
            import_runtime_archive(&paths, &db, &req, &limits, &cancel).map_err(ApiError::from)?;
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
pub async fn runtime_import_archive(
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
        let limits = if request.kind == RuntimeKind::Mysql {
            ExtractionLimits::for_mysql()
        } else {
            ExtractionLimits::default()
        };
        import_runtime_archive(&paths, &db, &request, &limits, &cancel).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::InternalError, format!("Import task failed: {e}")))?
}

#[tauri::command]
pub fn runtime_validate(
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
pub fn runtime_remove(state: State<'_, AppState>, runtime_id: String) -> Result<(), ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    remove_managed_runtime(&paths, &db, &runtime_id).map_err(ApiError::from)
}

#[tauri::command]
pub fn runtime_recover_interrupted(state: State<'_, AppState>) -> Result<RecoveryReport, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    recover_interrupted_imports(&paths, &db).map_err(ApiError::from)
}

#[tauri::command]
pub fn runtime_discover_from_disk(
    state: State<'_, AppState>,
) -> Result<Vec<RuntimeMetadata>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    let (_, paths) = current_paths(&db)?;
    discover_runtimes_from_disk(&paths, &db).map_err(ApiError::from)
}
