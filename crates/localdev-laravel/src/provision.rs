use std::path::Path;

use localdev_core::{MetadataDb, ProjectUpdate, SecretRedactor, StoragePaths};
use localdev_mysql::{
    MAX_MYSQL_DB_NAME_LEN, MAX_MYSQL_USERNAME_LEN, connect_instance, create_database, create_user,
    escape_mysql_grant_db_name, generate_strong_password, grant_database_privileges,
    is_system_database, validate_mysql_host, validate_mysql_username, validate_sql_identifier,
    verify_instance_identity,
};
use localdev_win::store_secret;
use serde::{Deserialize, Serialize};

use crate::env_file::{apply_env_updates, preview_env_updates};
use crate::error::LaravelError;
use crate::model::{EnvDiffPreview, EnvEdit};

/// Canonical Windows Credential Manager target for a project's DB user password.
pub fn project_db_credential_target(project_id: &str) -> String {
    format!("LocalDevStudio/project/{project_id}/db")
}

/// Suggests safe MySQL 8.4 identifiers (`db_name` ≤ 64 chars, `db_user` ≤ 32 chars).
pub fn suggest_project_db_identifiers(slug: &str) -> (String, String) {
    let clean: String = slug
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let trimmed = clean.trim_matches('_');
    let base = if trimmed.is_empty() { "app" } else { trimmed };

    let mut db_name = format!("laravel_{base}");
    db_name.truncate(MAX_MYSQL_DB_NAME_LEN);
    db_name = db_name.trim_end_matches('_').to_string();

    let user_base_max = MAX_MYSQL_USERNAME_LEN.saturating_sub(4); // room for "_usr"
    let user_base: String = base.chars().take(user_base_max).collect();
    let db_user = format!("{}_usr", user_base.trim_end_matches('_'));

    (db_name, db_user)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbProvisionPreview {
    pub project_id: String,
    pub mysql_instance_id: String,
    pub db_name: String,
    pub db_user: String,
    pub db_host: String,
    pub db_port: u16,
    pub credential_ref: String,
    pub privileges: String,
    pub env_preview: Option<EnvDiffPreview>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbProvisionResult {
    pub project_id: String,
    pub db_name: String,
    pub db_user: String,
    pub db_host: String,
    pub credential_ref: String,
    pub database_created: bool,
    pub user_created: bool,
    pub privileges_granted: bool,
    pub credential_stored: bool,
    pub env_updated: bool,
    pub env_backup_path: Option<String>,
    pub warnings: Vec<String>,
}

fn validate_db_identifiers(
    db_name: &str,
    db_user: &str,
    db_host: &str,
) -> Result<(String, String, String), LaravelError> {
    let clean_db = validate_sql_identifier(db_name, "database")
        .map_err(|e| LaravelError::Validation(e.to_string()))?;
    if is_system_database(&clean_db) {
        return Err(LaravelError::Validation(format!(
            "Refused to provision protected MySQL system database '{clean_db}'."
        )));
    }
    let clean_user =
        validate_mysql_username(db_user).map_err(|e| LaravelError::Validation(e.to_string()))?;
    if clean_user.eq_ignore_ascii_case("root") || clean_user.starts_with("mysql.") {
        return Err(LaravelError::Validation(format!(
            "Refused to provision protected account '{clean_user}'."
        )));
    }
    let clean_host =
        validate_mysql_host(db_host).map_err(|e| LaravelError::Validation(e.to_string()))?;
    Ok((clean_db, clean_user, clean_host))
}

fn build_db_env_edits(
    db_host: &str,
    db_port: u16,
    db_name: &str,
    db_user: &str,
    password: &str,
) -> Vec<EnvEdit> {
    vec![
        EnvEdit {
            key: "DB_CONNECTION".into(),
            value: "mysql".into(),
            remove: false,
        },
        EnvEdit {
            key: "DB_HOST".into(),
            value: db_host.to_string(),
            remove: false,
        },
        EnvEdit {
            key: "DB_PORT".into(),
            value: db_port.to_string(),
            remove: false,
        },
        EnvEdit {
            key: "DB_DATABASE".into(),
            value: db_name.to_string(),
            remove: false,
        },
        EnvEdit {
            key: "DB_USERNAME".into(),
            value: db_user.to_string(),
            remove: false,
        },
        EnvEdit {
            key: "DB_PASSWORD".into(),
            value: password.to_string(),
            remove: false,
        },
    ]
}

/// Validates provisioning parameters and returns a **redacted** preview of the exact privileges
/// and `.env` changes before anything is created or written.
#[allow(clippy::too_many_arguments)]
pub fn preview_project_db_provisioning(
    project_id: &str,
    project_root: &Path,
    mysql_instance_id: &str,
    db_name: &str,
    db_user: &str,
    db_host: &str,
    db_port: u16,
) -> Result<DbProvisionPreview, LaravelError> {
    let (clean_db, clean_user, clean_host) = validate_db_identifiers(db_name, db_user, db_host)?;
    let env_preview = if project_root.join(".env").is_file() {
        let placeholder_edits =
            build_db_env_edits(&clean_host, db_port, &clean_db, &clean_user, "[GENERATED]");
        Some(preview_env_updates(project_root, &placeholder_edits)?)
    } else {
        None
    };

    Ok(DbProvisionPreview {
        project_id: project_id.to_string(),
        mysql_instance_id: mysql_instance_id.to_string(),
        db_name: clean_db.clone(),
        db_user: clean_user.clone(),
        db_host: clean_host.clone(),
        db_port,
        credential_ref: project_db_credential_target(project_id),
        privileges: format!(
            "SELECT, INSERT, UPDATE, DELETE, CREATE, DROP, ALTER, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES ON `{}`.* TO '{clean_user}'@'{clean_host}' (loopback only, NO global privileges)",
            escape_mysql_grant_db_name(&clean_db)
        ),
        env_preview,
    })
}

pub struct ProvisionMysqlParams<'a> {
    pub paths: &'a StoragePaths,
    pub db_path: &'a Path,
    pub project_id: &'a str,
    pub project_root: &'a Path,
    pub mysql_instance_id: &'a str,
    pub mysql_bind: &'a str,
    pub mysql_port: u16,
    pub mysql_data_dir: &'a Path,
    pub mysql_root_password_override: Option<&'a str>,
    pub db_name: &'a str,
    pub db_user: &'a str,
    pub db_host: &'a str,
    pub update_env: bool,
    pub expected_env_sha256: Option<&'a str>,
    pub confirmed: bool,
    pub store_in_credential_manager: bool,
}

/// Provisions a scoped MySQL database and loopback-only user (≤ 32 chars) for a Laravel project.
/// - Never grants global `*.*` privileges.
/// - Never stores plaintext passwords in SQLite, logs, or CLI arguments.
/// - Reports exact partial progress if any step fails (never silently drops a database!).
/// - Updates `.env` only when explicitly requested with matching SHA-256 TOCTOU hash.
pub async fn provision_project_mysql_db(
    params: ProvisionMysqlParams<'_>,
    redactor: &SecretRedactor,
) -> Result<DbProvisionResult, LaravelError> {
    if !params.confirmed {
        return Err(LaravelError::Validation(
            "Explicit user confirmation is required before provisioning a project database.".into(),
        ));
    }
    let (clean_db, clean_user, clean_host) =
        validate_db_identifiers(params.db_name, params.db_user, params.db_host)?;
    let cred_ref = project_db_credential_target(params.project_id);
    let mut password = generate_strong_password();
    redactor.register_secret(&password);

    let mut conn = connect_instance(
        params.mysql_instance_id,
        params.mysql_bind,
        params.mysql_port,
        params.mysql_data_dir,
        redactor,
        params.mysql_root_password_override,
    )
    .await
    .map_err(|e| LaravelError::Validation(redactor.redact(&e.to_string())))?;

    let probe = verify_instance_identity(&mut conn, params.mysql_data_dir)
        .await
        .map_err(|e| LaravelError::Validation(redactor.redact(&e.to_string())))?;
    if !probe.ping_ok || !probe.datadir_matches_expected {
        let _ = conn.disconnect().await;
        return Err(LaravelError::Validation(
            "Refused to provision: connected MySQL server datadir did not match the selected managed instance."
                .into(),
        ));
    }

    let mut result = DbProvisionResult {
        project_id: params.project_id.to_string(),
        db_name: clean_db.clone(),
        db_user: clean_user.clone(),
        db_host: clean_host.clone(),
        credential_ref: cred_ref.clone(),
        database_created: false,
        user_created: false,
        privileges_granted: false,
        credential_stored: false,
        env_updated: false,
        env_backup_path: None,
        warnings: Vec::new(),
    };

    if let Err(e) = create_database(&mut conn, &clean_db).await {
        let _ = conn.disconnect().await;
        return Err(LaravelError::Validation(format!(
            "Failed to create database '{clean_db}': {}",
            redactor.redact(&e.to_string())
        )));
    }
    result.database_created = true;

    if let Err(e) = create_user(&mut conn, &clean_user, &clean_host, &password).await {
        let _ = conn.disconnect().await;
        return Err(LaravelError::Validation(format!(
            "Partial provisioning: database '{clean_db}' was created, but user '{clean_user}'@'{clean_host}' failed ({}). Database was left intact for safe inspection.",
            redactor.redact(&e.to_string())
        )));
    }
    result.user_created = true;

    if let Err(e) = grant_database_privileges(&mut conn, &clean_user, &clean_host, &clean_db).await
    {
        let _ = conn.disconnect().await;
        return Err(LaravelError::Validation(format!(
            "Partial provisioning: database '{clean_db}' and user '{clean_user}'@'{clean_host}' exist, but scoped GRANT failed ({}).",
            redactor.redact(&e.to_string())
        )));
    }
    result.privileges_granted = true;
    let _ = conn.disconnect().await;

    if params.store_in_credential_manager {
        store_secret(&cred_ref, &clean_user, &password)
            .map_err(|e| LaravelError::Validation(format!("Failed to store credential: {e}")))?;
        result.credential_stored = true;
    }

    if params.update_env {
        let expected_sha = params.expected_env_sha256.ok_or_else(|| {
            LaravelError::Validation(
                "expected_env_sha256 is required when updating .env during DB provisioning.".into(),
            )
        })?;
        let edits = build_db_env_edits(
            &clean_host,
            params.mysql_port,
            &clean_db,
            &clean_user,
            &password,
        );
        match apply_env_updates(
            params.paths,
            params.project_id,
            params.project_root,
            expected_sha,
            &edits,
            true,
        ) {
            Ok(applied) => {
                result.env_updated = true;
                result.env_backup_path = applied.backup_path;
            }
            Err(e) => {
                result.warnings.push(format!(
                    "Database '{clean_db}' and user '{clean_user}'@'{clean_host}' were provisioned, but .env update failed ({}). Review and apply .env manually.",
                    redactor.redact(&e.to_string())
                ));
            }
        }
    }

    // Best-effort zeroize in-memory password buffer.
    unsafe {
        password.as_bytes_mut().fill(0);
    }

    // Persist ONLY non-secret DB association + credential ref key in SQLite.
    let db_p = params.db_path.to_path_buf();
    let proj_id = params.project_id.to_string();
    let inst_id = params.mysql_instance_id.to_string();
    let db_n = clean_db.clone();
    let db_u = clean_user.clone();
    let stored_ref = result.credential_stored.then_some(cred_ref);
    tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_p)?;
        db.update_project(
            &proj_id,
            &ProjectUpdate {
                mysql_instance_id: Some(Some(inst_id)),
                db_name: Some(Some(db_n)),
                db_user: Some(Some(db_u)),
                db_credential_ref: Some(stored_ref),
                ..Default::default()
            },
        )
    })
    .await
    .map_err(|e| LaravelError::Validation(format!("Failed to persist DB link: {e}")))??;

    Ok(result)
}
