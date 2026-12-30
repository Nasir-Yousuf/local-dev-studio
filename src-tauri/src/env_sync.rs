use std::path::Path;

use localdev_core::{ApiError, ErrorCode, MetadataDb, StoragePaths};
use localdev_laravel::{
    EnvDiffPreview, EnvEdit, apply_env_updates, compute_bytes_sha256, preview_env_updates,
    read_env_view,
};
use localdev_win::read_secret;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvDbSyncState {
    Matches,
    OutOfSync,
    Unlinked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvDbSyncStatus {
    pub state: EnvDbSyncState,
    pub mismatches: Vec<String>,
    pub mysql_instance_id: Option<String>,
    pub db_host: Option<String>,
    pub db_port: Option<u16>,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    pub has_credential: bool,
}

fn read_env_map(env_path: &Path) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    let Ok(raw) = std::fs::read_to_string(env_path) else {
        return map;
    };
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let val = v.trim();
            let unquoted = val
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(val);
            map.insert(k.trim().to_string(), unquoted.to_string());
        }
    }
    map
}

/// Evaluates whether a project's `.env` matches its linked managed MySQL instance/DB/user
/// (and Credential Manager password) WITHOUT ever returning or logging the secret.
pub fn compute_env_db_sync_status(
    project_root: &Path,
    mysql_instance_id: Option<&str>,
    db_host: &str,
    db_port: Option<u16>,
    db_name: Option<&str>,
    db_user: Option<&str>,
    credential_ref: Option<&str>,
) -> EnvDbSyncStatus {
    let (Some(inst_id), Some(port), Some(name), Some(user)) =
        (mysql_instance_id, db_port, db_name, db_user)
    else {
        return EnvDbSyncStatus {
            state: EnvDbSyncState::Unlinked,
            mismatches: Vec::new(),
            mysql_instance_id: mysql_instance_id.map(str::to_string),
            db_host: Some(db_host.to_string()),
            db_port,
            db_name: db_name.map(str::to_string),
            db_user: db_user.map(str::to_string),
            has_credential: credential_ref.is_some(),
        };
    };

    let env_path = project_root.join(".env");
    if !env_path.is_file() {
        return EnvDbSyncStatus {
            state: EnvDbSyncState::OutOfSync,
            mismatches: vec![".env file missing".into()],
            mysql_instance_id: Some(inst_id.to_string()),
            db_host: Some(db_host.to_string()),
            db_port: Some(port),
            db_name: Some(name.to_string()),
            db_user: Some(user.to_string()),
            has_credential: credential_ref.is_some(),
        };
    }

    let env = read_env_map(&env_path);
    let mut mismatches = Vec::new();
    let check = |key: &str, expected: &str, list: &mut Vec<String>| {
        if env.get(key).map(String::as_str) != Some(expected) {
            list.push(key.to_string());
        }
    };
    check("DB_CONNECTION", "mysql", &mut mismatches);
    check("DB_HOST", db_host, &mut mismatches);
    check("DB_PORT", &port.to_string(), &mut mismatches);
    check("DB_DATABASE", name, &mut mismatches);
    check("DB_USERNAME", user, &mut mismatches);

    let has_cred = credential_ref.is_some();
    if let Some(cred_ref) = credential_ref
        && let Ok(Some(secret)) = read_secret(cred_ref)
        && env.get("DB_PASSWORD").map(String::as_str) != Some(secret.as_str())
    {
        mismatches.push("DB_PASSWORD".into());
    }

    EnvDbSyncStatus {
        state: if mismatches.is_empty() {
            EnvDbSyncState::Matches
        } else {
            EnvDbSyncState::OutOfSync
        },
        mismatches,
        mysql_instance_id: Some(inst_id.to_string()),
        db_host: Some(db_host.to_string()),
        db_port: Some(port),
        db_name: Some(name.to_string()),
        db_user: Some(user.to_string()),
        has_credential: has_cred,
    }
}

pub fn build_sync_edits(
    db_host: &str,
    db_port: u16,
    db_name: &str,
    db_user: &str,
    db_password: Option<String>,
) -> Vec<EnvEdit> {
    let mut edits = vec![
        EnvEdit {
            key: "DB_CONNECTION".into(),
            value: "mysql".into(),
            remove: false,
        },
        EnvEdit {
            key: "DB_HOST".into(),
            value: db_host.into(),
            remove: false,
        },
        EnvEdit {
            key: "DB_PORT".into(),
            value: db_port.to_string(),
            remove: false,
        },
        EnvEdit {
            key: "DB_DATABASE".into(),
            value: db_name.into(),
            remove: false,
        },
        EnvEdit {
            key: "DB_USERNAME".into(),
            value: db_user.into(),
            remove: false,
        },
    ];
    if let Some(pw) = db_password {
        edits.push(EnvEdit {
            key: "DB_PASSWORD".into(),
            value: pw,
            remove: false,
        });
    }
    edits
}

pub fn get_project_env_db_sync_status(
    db: &MetadataDb,
    project_id: &str,
) -> Result<EnvDbSyncStatus, ApiError> {
    let row = db
        .get_project(project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let inst = row
        .mysql_instance_id
        .as_deref()
        .and_then(|id| db.get_mysql_instance(id).ok().flatten());
    let host = inst
        .as_ref()
        .map(|i| i.bind_address.as_str())
        .unwrap_or("127.0.0.1");
    let port = inst.as_ref().map(|i| i.port);
    Ok(compute_env_db_sync_status(
        Path::new(&row.root_path),
        row.mysql_instance_id.as_deref(),
        host,
        port,
        row.db_name.as_deref(),
        row.db_user.as_deref(),
        row.db_credential_ref.as_deref(),
    ))
}

pub fn preview_project_env_sync(
    db: &MetadataDb,
    project_id: &str,
) -> Result<EnvDiffPreview, ApiError> {
    let row = db
        .get_project(project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let (Some(inst_id), Some(db_name), Some(db_user)) = (
        row.mysql_instance_id.as_deref(),
        row.db_name.as_deref(),
        row.db_user.as_deref(),
    ) else {
        return Err(ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "Link or provision a MySQL database for this project before syncing .env.",
        ));
    };
    let inst = db
        .get_mysql_instance(inst_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("MySQL instance '{inst_id}' not found."),
            )
        })?;
    let pw = row
        .db_credential_ref
        .as_deref()
        .and_then(|r| read_secret(r).ok().flatten());
    let edits = build_sync_edits(&inst.bind_address, inst.port, db_name, db_user, pw);
    // Secret masking is handled natively by `preview_env_updates` (`is_secret: true`).
    preview_env_updates(Path::new(&row.root_path), &edits).map_err(ApiError::from)
}

pub fn apply_project_env_sync(
    paths: &StoragePaths,
    db: &MetadataDb,
    project_id: &str,
    expected_sha256: &str,
    confirmed: bool,
) -> Result<localdev_laravel::EnvApplyResult, ApiError> {
    if !confirmed {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Explicit confirmation is required before updating .env.",
        ));
    }
    let row = db
        .get_project(project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let (Some(inst_id), Some(db_name), Some(db_user)) = (
        row.mysql_instance_id.as_deref(),
        row.db_name.as_deref(),
        row.db_user.as_deref(),
    ) else {
        return Err(ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "Link or provision a MySQL database for this project before syncing .env.",
        ));
    };
    let inst = db
        .get_mysql_instance(inst_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("MySQL instance '{inst_id}' not found."),
            )
        })?;
    let pw = row
        .db_credential_ref
        .as_deref()
        .and_then(|r| read_secret(r).ok().flatten());
    let edits = build_sync_edits(&inst.bind_address, inst.port, db_name, db_user, pw);
    let _ = (read_env_view, compute_bytes_sha256);
    apply_env_updates(
        paths,
        project_id,
        Path::new(&row.root_path),
        expected_sha256,
        &edits,
        confirmed,
    )
    .map_err(ApiError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_matching_out_of_sync_and_unlinked_env_db_status() {
        let tmp = tempfile::tempdir().unwrap();
        let unlinked =
            compute_env_db_sync_status(tmp.path(), None, "127.0.0.1", None, None, None, None);
        assert_eq!(unlinked.state, EnvDbSyncState::Unlinked);

        let env_path = tmp.path().join(".env");
        std::fs::write(
            &env_path,
            "DB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_PORT=3307\nDB_DATABASE=app\nDB_USERNAME=app_u\n",
        )
        .unwrap();
        let matched = compute_env_db_sync_status(
            tmp.path(),
            Some("inst-1"),
            "127.0.0.1",
            Some(3307),
            Some("app"),
            Some("app_u"),
            None,
        );
        assert_eq!(matched.state, EnvDbSyncState::Matches);
        assert!(matched.mismatches.is_empty());

        let drifted = compute_env_db_sync_status(
            tmp.path(),
            Some("inst-1"),
            "127.0.0.1",
            Some(3306),
            Some("other"),
            Some("app_u"),
            None,
        );
        assert_eq!(drifted.state, EnvDbSyncState::OutOfSync);
        assert!(drifted.mismatches.contains(&"DB_PORT".to_string()));
        assert!(drifted.mismatches.contains(&"DB_DATABASE".to_string()));
    }
}
