use std::fs;
use std::path::Path;

use localdev_core::{ApiError, BackupDbRow, ErrorCode, MetadataDb, StoragePaths};
use localdev_domains::{
    DomainCheckResult, DomainError, DomainState, HelperOperation, HelperResponse,
    HelperStatusState, HostsDiffPreview, HostsEntry, backup_hosts_snapshot, build_helper_request,
    build_hosts_diff_preview, check_domain_resolution, compute_bytes_sha256,
    invoke_elevated_helper, list_hosts_backups, load_backup_managed_entries, parse_hosts_bytes,
    resolve_helper_executable, system_hosts_path, validate_local_domain, verify_helper_executable,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainStatusView {
    pub id: String,
    pub project_id: Option<String>,
    pub domain: String,
    pub document_root: String,
    pub php_runtime_id: Option<String>,
    pub vhost_enabled: bool,
    pub config_path: String,
    pub include_ipv6: bool,
    pub hosts_synced: bool,
    pub desired_hosts_sync: bool,
    pub effective_port: u16,
    pub effective_url: String,
    pub state: DomainState,
    pub state_detail: String,
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainValidationResult {
    pub valid: bool,
    pub normalized: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DomainApplyRequest {
    pub expected_hosts_sha256: String,
    pub entries: Vec<HostsEntry>,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostsApplyResult {
    pub helper: HelperResponse,
    pub backup: BackupDbRow,
    pub new_hosts_sha256: Option<String>,
}

pub fn format_effective_url(domain: &str, port: u16) -> String {
    if port == 80 {
        format!("http://{domain}/")
    } else {
        format!("http://{domain}:{port}/")
    }
}

pub fn read_live_hosts_bytes(hosts_path: &Path) -> Result<Vec<u8>, ApiError> {
    fs::read(hosts_path).map_err(|e| {
        ApiError::new(
            ErrorCode::IoError,
            format!(
                "Failed to read Windows hosts file: {}",
                hosts_path.display()
            ),
        )
        .with_detail(e.to_string())
    })
}

pub fn compute_desired_entries_from_db(db: &MetadataDb) -> Result<Vec<HostsEntry>, ApiError> {
    let vhosts = db.list_virtual_hosts().map_err(ApiError::from)?;
    let mut entries = Vec::new();
    for vh in vhosts {
        if !vh.enabled {
            continue;
        }
        let Ok(clean_domain) = validate_local_domain(&vh.domain) else {
            continue;
        };
        entries.push(HostsEntry {
            ip: "127.0.0.1".into(),
            domain: clean_domain.clone(),
        });
        if let Ok(Some(meta)) = db.get_virtual_host_domain_meta(&vh.id)
            && meta.include_ipv6
        {
            entries.push(HostsEntry {
                ip: "::1".into(),
                domain: clean_domain,
            });
        }
    }
    entries.sort();
    entries.dedup();
    Ok(entries)
}

pub fn build_domain_status_list(
    db: &MetadataDb,
    apache_port: u16,
    raw_hosts: Option<&[u8]>,
) -> Result<Vec<DomainStatusView>, ApiError> {
    let vhosts = db.list_virtual_hosts().map_err(ApiError::from)?;
    let parsed_hosts = raw_hosts.and_then(|bytes| parse_hosts_bytes(bytes).ok());

    let mut out = Vec::with_capacity(vhosts.len());
    for vh in vhosts {
        let meta = db.get_virtual_host_domain_meta(&vh.id).ok().flatten();
        let include_ipv6 = meta.as_ref().is_some_and(|m| m.include_ipv6);
        let desired_hosts_sync = meta.as_ref().is_some_and(|m| m.desired_hosts_sync);
        let last_synced_at = meta.and_then(|m| m.last_synced_at);

        let domain_lower = vh.domain.to_ascii_lowercase();
        let is_valid_test = validate_local_domain(&domain_lower).is_ok();

        let (state, hosts_synced_live, state_detail) = if !is_valid_test {
            (
                DomainState::Error,
                false,
                "Domain is not under RFC 2606 '.test' (managed hosts sync unavailable).".into(),
            )
        } else if let Some(ref parsed) = parsed_hosts {
            let ext_conflict = parsed
                .external_entries
                .iter()
                .find(|e| e.domain == domain_lower);
            let managed_has = parsed
                .managed_entries
                .iter()
                .any(|e| e.domain == domain_lower);
            if let Some(ext) = ext_conflict {
                (
                    DomainState::Conflict,
                    managed_has,
                    format!(
                        "Conflicts with unmanaged hosts entry on line {} ({} {}).",
                        ext.line_number, ext.ip, ext.domain
                    ),
                )
            } else if !vh.enabled {
                (
                    DomainState::Disabled,
                    managed_has,
                    if managed_has {
                        "Apache VirtualHost disabled; managed hosts entry still present.".into()
                    } else {
                        "Apache VirtualHost disabled.".into()
                    },
                )
            } else if managed_has {
                (
                    DomainState::Active,
                    true,
                    "VirtualHost enabled and synced in managed hosts block.".into(),
                )
            } else if desired_hosts_sync || vh.hosts_synced {
                (
                    DomainState::Drifted,
                    false,
                    "Expected in managed hosts block, but missing externally. Re-sync to repair."
                        .into(),
                )
            } else {
                (
                    DomainState::VhostOnly,
                    false,
                    "Apache VirtualHost ready (not yet added to Windows hosts).".into(),
                )
            }
        } else if !vh.enabled {
            (
                DomainState::Disabled,
                vh.hosts_synced,
                "Apache VirtualHost disabled.".into(),
            )
        } else {
            (
                DomainState::VhostOnly,
                vh.hosts_synced,
                "Unable to inspect live Windows hosts file.".into(),
            )
        };

        out.push(DomainStatusView {
            id: vh.id,
            project_id: vh.project_id,
            domain: domain_lower.clone(),
            document_root: vh.document_root,
            php_runtime_id: vh.php_runtime_id,
            vhost_enabled: vh.enabled,
            config_path: vh.config_path,
            include_ipv6,
            hosts_synced: hosts_synced_live,
            desired_hosts_sync,
            effective_port: apache_port,
            effective_url: format_effective_url(&domain_lower, apache_port),
            state,
            state_detail,
            last_synced_at,
        });
    }

    Ok(out)
}

pub fn validate_domain_name_dto(domain: &str) -> DomainValidationResult {
    match validate_local_domain(domain) {
        Ok(norm) => DomainValidationResult {
            valid: true,
            normalized: Some(norm),
            error: None,
        },
        Err(e) => DomainValidationResult {
            valid: false,
            normalized: None,
            error: Some(e.to_string()),
        },
    }
}

pub fn preview_hosts_diff_impl(
    db: &MetadataDb,
    desired_override: Option<Vec<HostsEntry>>,
) -> Result<HostsDiffPreview, ApiError> {
    let hosts_path = system_hosts_path().map_err(ApiError::from)?;
    let raw = read_live_hosts_bytes(&hosts_path)?;
    let desired = match desired_override {
        Some(list) => list,
        None => compute_desired_entries_from_db(db)?,
    };
    build_hosts_diff_preview(&raw, &desired).map_err(ApiError::from)
}

pub fn preview_backup_restore_impl(
    paths: &StoragePaths,
    db: &MetadataDb,
    backup_id: &str,
) -> Result<HostsDiffPreview, ApiError> {
    let entries = load_backup_managed_entries(paths, db, backup_id).map_err(ApiError::from)?;
    preview_hosts_diff_impl(db, Some(entries))
}

pub fn apply_hosts_diff_impl(
    paths: &StoragePaths,
    db: &MetadataDb,
    operation: HelperOperation,
    req: DomainApplyRequest,
) -> Result<HostsApplyResult, ApiError> {
    if !req.confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit user confirmation is required before modifying Windows hosts.",
        ));
    }

    let hosts_path = system_hosts_path().map_err(ApiError::from)?;
    let raw = read_live_hosts_bytes(&hosts_path)?;
    let live_sha = compute_bytes_sha256(&raw);
    if live_sha != req.expected_hosts_sha256.to_ascii_lowercase() {
        return Err(ApiError::from(DomainError::ConcurrentModification(
            "Windows hosts file changed since diff preview. Refresh and review again.".into(),
        )));
    }

    let entries = match operation {
        HelperOperation::ApplyManagedHosts => req.entries,
        HelperOperation::RemoveManagedHosts => Vec::new(),
    };

    // Always create a verified pre-write backup in <DataRoot>\backups\hosts\ first.
    let backup = backup_hosts_snapshot(
        paths,
        db,
        &raw,
        Some(match operation {
            HelperOperation::ApplyManagedHosts => "pre-apply managed hosts",
            HelperOperation::RemoveManagedHosts => "pre-remove managed hosts",
        }),
    )
    .map_err(ApiError::from)?;

    let helper_exe = resolve_helper_executable().map_err(ApiError::from)?;
    let helper_status = verify_helper_executable(&helper_exe, env!("CARGO_PKG_VERSION"));
    if helper_status.state != HelperStatusState::Ready {
        return Err(
            ApiError::new(ErrorCode::PrerequisiteMissing, helper_status.message).with_remediation(
                helper_status.remediation.unwrap_or_else(|| {
                    "Reinstall LocalDev Studio so the matching localdev-helper.exe is present."
                        .into()
                }),
            ),
        );
    }
    let helper_req = build_helper_request(operation, live_sha.clone(), entries.clone());
    let nonce = helper_req.nonce.clone();
    let started = std::time::Instant::now();
    let helper_resp = invoke_elevated_helper(paths, &helper_req, &helper_exe).map_err(|e| {
        tracing::warn!(
            operation = ?operation,
            nonce = %nonce,
            error = %e,
            "Elevated hosts update aborted"
        );
        ApiError::from(e)
    })?;

    tracing::info!(
        operation = ?operation,
        nonce = %nonce,
        ok = helper_resp.ok,
        exit_code = helper_resp.exit_code,
        entry_count = helper_resp.entry_count,
        dns_flushed = helper_resp.dns_flushed,
        backup_id = %backup.id,
        duration_ms = started.elapsed().as_millis() as u64,
        "Completed elevated hosts operation"
    );

    if helper_resp.ok {
        let vhosts = db.list_virtual_hosts().unwrap_or_default();
        for vh in vhosts {
            let domain_l = vh.domain.to_ascii_lowercase();
            let is_in_set = entries
                .iter()
                .any(|e| e.domain.eq_ignore_ascii_case(&domain_l));
            let _ = db.update_virtual_host_hosts_sync(
                &vh.id,
                is_in_set,
                is_in_set,
                helper_resp.new_hosts_sha256.as_deref(),
                None,
            );
        }
    }

    Ok(HostsApplyResult {
        new_hosts_sha256: helper_resp.new_hosts_sha256.clone(),
        helper: helper_resp,
        backup,
    })
}

pub fn list_backups_impl(db: &MetadataDb) -> Result<Vec<BackupDbRow>, ApiError> {
    list_hosts_backups(db).map_err(ApiError::from)
}

pub fn check_resolution_impl(
    db: &MetadataDb,
    id: &str,
    apache_port: u16,
) -> Result<DomainCheckResult, ApiError> {
    let vh = db
        .get_virtual_host(id)
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("Domain '{id}' not found.")))?;
    Ok(check_domain_resolution(&vh.domain, apache_port))
}
