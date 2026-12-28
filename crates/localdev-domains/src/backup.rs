use std::fs;
use std::path::PathBuf;

use chrono::Utc;
use localdev_core::{BackupDbRow, MetadataDb, StoragePaths};
use uuid::Uuid;

use crate::error::DomainError;
use crate::hosts_parser::{compute_bytes_sha256, parse_hosts_bytes};
use crate::model::HostsEntry;

pub const HOSTS_BACKUP_KIND: &str = "hosts";
pub const HOSTS_BACKUP_TARGET_ID: &str = "windows-hosts";
const MAX_HOSTS_BACKUPS: usize = 30;

/// Creates a timestamped SHA-256-indexed backup of the raw `hosts` bytes inside
/// `<DataRoot>\backups\hosts\` and records it in SQLite `backups`.
pub fn backup_hosts_snapshot(
    paths: &StoragePaths,
    db: &MetadataDb,
    raw_bytes: &[u8],
    notes: Option<&str>,
) -> Result<BackupDbRow, DomainError> {
    let dir = paths.backups_hosts_dir();
    fs::create_dir_all(&dir).map_err(|source| DomainError::Io {
        path: dir.display().to_string(),
        source,
    })?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let dest = dir.join(format!("hosts.{stamp}.bak"));
    fs::write(&dest, raw_bytes).map_err(|source| DomainError::Io {
        path: dest.display().to_string(),
        source,
    })?;

    // Retention cap: keep latest MAX_HOSTS_BACKUPS files.
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("hosts.") && n.ends_with(".bak"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_HOSTS_BACKUPS {
            let remove_count = files.len() - MAX_HOSTS_BACKUPS;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }

    let sha256 = compute_bytes_sha256(raw_bytes);
    let row = BackupDbRow {
        id: format!("hosts-{}", &Uuid::new_v4().simple().to_string()[..12]),
        kind: HOSTS_BACKUP_KIND.into(),
        target_id: HOSTS_BACKUP_TARGET_ID.into(),
        file_path: dest.display().to_string(),
        size_bytes: raw_bytes.len() as u64,
        sha256,
        created_at: Utc::now().to_rfc3339(),
        notes: notes.map(ToString::to_string),
    };
    db.insert_backup(&row)
        .map_err(|e| DomainError::InvalidRequest(format!("Failed to record hosts backup: {e}")))?;
    Ok(row)
}

pub fn list_hosts_backups(db: &MetadataDb) -> Result<Vec<BackupDbRow>, DomainError> {
    db.list_backups(HOSTS_BACKUP_KIND, HOSTS_BACKUP_TARGET_ID)
        .map_err(|e| DomainError::InvalidRequest(format!("Failed to list hosts backups: {e}")))
}

/// Safely extracts the managed entries from a verified hosts backup so restore flows
/// always go through diff preview + normal `apply_managed_hosts` (no arbitrary source paths!).
pub fn load_backup_managed_entries(
    paths: &StoragePaths,
    db: &MetadataDb,
    backup_id: &str,
) -> Result<Vec<HostsEntry>, DomainError> {
    let row = db
        .get_backup(backup_id)
        .map_err(|e| DomainError::InvalidRequest(e.to_string()))?
        .ok_or_else(|| DomainError::InvalidRequest(format!("Backup '{backup_id}' not found.")))?;
    if row.kind != HOSTS_BACKUP_KIND {
        return Err(DomainError::InvalidRequest(format!(
            "Backup '{backup_id}' is not a hosts backup."
        )));
    }
    let path = StoragePaths::ensure_within(
        &paths.backups_hosts_dir(),
        std::path::Path::new(&row.file_path),
    )
    .map_err(|e| DomainError::ReparsePoint(e.to_string()))?;
    let bytes = fs::read(&path).map_err(|source| DomainError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let actual_sha = compute_bytes_sha256(&bytes);
    if actual_sha != row.sha256 {
        return Err(DomainError::InvalidRequest(
            "Hosts backup SHA-256 verification failed (file may be corrupted).".into(),
        ));
    }
    let parsed = parse_hosts_bytes(&bytes)?;
    Ok(parsed.managed_entries)
}
