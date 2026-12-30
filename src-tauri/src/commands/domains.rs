use localdev_core::*;
use localdev_domains::*;
use tauri::State;

use crate::domains_ipc::*;
use crate::{AppState, current_paths};

#[tauri::command]
pub fn domain_list(state: State<'_, AppState>) -> Result<Vec<DomainStatusView>, ApiError> {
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
pub fn domain_validate_name(domain: String) -> DomainValidationResult {
    validate_domain_name_dto(&domain)
}

#[tauri::command]
pub fn domain_preview_hosts_diff(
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
pub fn domain_preview_backup_restore(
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
pub async fn domain_apply_hosts_diff(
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
pub async fn domain_remove_managed_hosts(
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
pub fn domain_list_hosts_backups(
    state: State<'_, AppState>,
) -> Result<Vec<localdev_core::BackupDbRow>, ApiError> {
    let db = state
        .db
        .lock()
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Metadata lock poisoned."))?;
    list_backups_impl(&db)
}

#[tauri::command]
pub async fn domain_check_resolution(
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
pub fn domain_set_ipv6(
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
