use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::Utc;
use localdev_core::{MetadataDb, MysqlInstanceDbRow, SecretRedactor, StoragePaths};
use localdev_win::{CREATE_NO_WINDOW, SecureTempFile, ensure_not_reparse_point, store_secret};
use serde::{Deserialize, Serialize};

use crate::config::{managed_tmp_dir, render_minimal_init_ini};
use crate::detect::strip_verbatim_path;
use crate::error::MysqlError;
use crate::model::{DatabaseEngine, MysqlBuildInfo};

pub const INSTANCE_MARKER_FILENAME: &str = ".localdev-instance.json";
pub const INIT_MARKER_FILENAME: &str = ".localdev-initializing";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceMarker {
    pub schema: u32,
    pub instance_id: String,
    pub mysql_series: String,
    pub mysql_version: String,
    pub created_at: String,
    pub initialized_by: String,
    #[serde(default)]
    pub password_rotation_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlInitResult {
    pub instance_id: String,
    pub data_dir: String,
    pub marker_path: String,
    pub credential_ref: String,
    pub temp_password_captured: bool,
}

pub fn root_credential_target(instance_id: &str) -> String {
    format!("LocalDevStudio/mysql/{instance_id}/root")
}

pub fn validate_instance_id(id: &str) -> Result<(), MysqlError> {
    if id.is_empty()
        || id.len() > 64
        || id.contains("..")
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(MysqlError::Validation(
            "Instance ID must be 1–64 ASCII characters containing only letters, digits, '-' or '_'."
                .into(),
        ));
    }
    Ok(())
}

pub fn is_instance_initialized(data_dir: &Path) -> bool {
    data_dir.join(INSTANCE_MARKER_FILENAME).is_file()
        || data_dir.join("ibdata1").is_file()
        || data_dir.join("mysql").is_dir()
}

pub fn is_init_interrupted(data_dir: &Path) -> bool {
    data_dir.join(INIT_MARKER_FILENAME).is_file()
}

/// Strict initialization guard: refuses any path outside `<DataRoot>\data\mysql\<instance-id>`,
/// refuses reparse points, refuses interrupted init markers, and refuses ANY non-empty directory.
pub fn validate_new_datadir_empty(
    paths: &StoragePaths,
    instance_id: &str,
    data_dir: &Path,
) -> Result<PathBuf, MysqlError> {
    validate_instance_id(instance_id)?;
    let mysql_data_root = paths.mysql_data_dir();
    fs::create_dir_all(&mysql_data_root).map_err(|source| MysqlError::Io {
        path: mysql_data_root.display().to_string(),
        source,
    })?;
    let expected = StoragePaths::ensure_within(&mysql_data_root, Path::new(instance_id))
        .map_err(|e| MysqlError::UnsafeDataDir(e.to_string()))?;
    let candidate = StoragePaths::ensure_within(&mysql_data_root, data_dir)
        .map_err(|e| MysqlError::UnsafeDataDir(e.to_string()))?;

    if candidate != expected {
        return Err(MysqlError::UnsafeDataDir(format!(
            "Instance '{instance_id}' data directory must be exactly {}.",
            expected.display()
        )));
    }

    if candidate.exists() {
        ensure_not_reparse_point(&candidate)
            .map_err(|e| MysqlError::UnsafeDataDir(e.to_string()))?;

        if is_init_interrupted(&candidate) {
            return Err(MysqlError::InterruptedInitialization(
                candidate.display().to_string(),
            ));
        }
        if is_instance_initialized(&candidate) {
            return Err(MysqlError::DataDirNotEmpty(format!(
                "{} already contains a MySQL database.",
                candidate.display()
            )));
        }
        let mut entries = fs::read_dir(&candidate).map_err(|source| MysqlError::Io {
            path: candidate.display().to_string(),
            source,
        })?;
        if entries.next().is_some() {
            return Err(MysqlError::DataDirNotEmpty(format!(
                "{} is not empty. Initialization requires a strictly empty directory.",
                candidate.display()
            )));
        }
    }

    Ok(strip_verbatim_path(&candidate))
}

/// Extracts the generated one-time password from `mysqld --initialize --console` output.
/// Example: `... A temporary password is generated for root@localhost: AbC123!xyz`
pub fn parse_temporary_root_password(output: &str) -> Option<String> {
    const NEEDLE: &str = "A temporary password is generated for root@localhost:";
    for line in output.lines() {
        if let Some(pos) = line.find(NEEDLE) {
            let pw = line[pos + NEEDLE.len()..].trim();
            if !pw.is_empty() {
                return Some(pw.to_string());
            }
        }
    }
    None
}

/// Registers a new uninitialized MySQL instance record in SQLite metadata.
/// Does NOT touch or initialize the data directory until `initialize_mysql_instance` is explicitly confirmed.
pub fn create_mysql_instance(
    paths: &StoragePaths,
    db: &MetadataDb,
    runtime_id: &str,
    instance_id: &str,
    bind_address: &str,
    port: u16,
) -> Result<MysqlInstanceDbRow, MysqlError> {
    validate_instance_id(instance_id)?;
    paths.ensure_layout()?;
    if db.get_mysql_instance(instance_id)?.is_some() {
        return Err(MysqlError::InstanceAlreadyExists(instance_id.to_string()));
    }
    let data_dir = paths.mysql_data_dir().join(instance_id);
    let clean_data = validate_new_datadir_empty(paths, instance_id, &data_dir)?;

    let row = MysqlInstanceDbRow {
        id: instance_id.to_string(),
        runtime_id: runtime_id.to_string(),
        data_dir: clean_data.display().to_string(),
        port,
        bind_address: bind_address.to_string(),
        pipe_name: None,
        credential_ref: None,
        initialized_at: None,
        last_clean_stop_at: None,
        last_pid: None,
        last_pid_start_time: None,
    };
    db.upsert_mysql_instance(&row)?;
    Ok(row)
}

/// Performs a safe one-time `mysqld --initialize --console` using a **minimal dedicated
/// initialization config** containing ONLY directory settings (`basedir`, `datadir`, `tmpdir`).
///
/// Security guarantees:
/// - Refuses MariaDB, non-empty dirs, reparse points, and interrupted markers.
/// - Never writes the temporary root password to logs or SQLite plaintext.
/// - Stores the captured temporary password immediately in Windows Credential Manager.
/// - Creates `.localdev-initializing` before init and removes it ONLY after full verification.
pub fn initialize_mysql_instance(
    paths: &StoragePaths,
    db: &MetadataDb,
    info: &MysqlBuildInfo,
    instance_id: &str,
    redactor: &SecretRedactor,
) -> Result<MysqlInitResult, MysqlError> {
    if info.engine != DatabaseEngine::MySql {
        return Err(MysqlError::UnsupportedEngine(
            "Only MySQL Community Server can be initialized.".into(),
        ));
    }

    let mut row = db
        .get_mysql_instance(instance_id)?
        .ok_or_else(|| MysqlError::InstanceNotFound(instance_id.to_string()))?;

    let data_dir = validate_new_datadir_empty(paths, instance_id, Path::new(&row.data_dir))?;
    let tmp_dir = managed_tmp_dir(paths, instance_id);
    fs::create_dir_all(&data_dir).map_err(|source| MysqlError::Io {
        path: data_dir.display().to_string(),
        source,
    })?;
    fs::create_dir_all(&tmp_dir).map_err(|source| MysqlError::Io {
        path: tmp_dir.display().to_string(),
        source,
    })?;

    // Write recovery marker BEFORE running mysqld --initialize!
    let init_marker = data_dir.join(INIT_MARKER_FILENAME);
    let now = Utc::now().to_rfc3339();
    fs::write(
        &init_marker,
        format!("initializing instance={instance_id} at={now}\n"),
    )
    .map_err(|source| MysqlError::Io {
        path: init_marker.display().to_string(),
        source,
    })?;

    // Minimal dedicated init config with ONLY directory settings inside owner-only SecureTempFile.
    let init_ini_content = render_minimal_init_ini(Path::new(&info.base_dir), &data_dir, &tmp_dir)?;
    let secure_init_ini = SecureTempFile::create(
        &paths.cache_ipc_dir(),
        "localdev-mysql-init",
        "cnf",
        init_ini_content.as_bytes(),
    )?;

    let mysqld_exe = strip_verbatim_path(Path::new(&info.mysqld_exe));
    let output = Command::new(&mysqld_exe)
        .arg(format!(
            "--defaults-file={}",
            strip_verbatim_path(secure_init_ini.path()).display()
        ))
        .arg("--initialize")
        .arg("--console")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| MysqlError::Io {
            path: mysqld_exe.display().to_string(),
            source,
        })?;

    // Drop secure temp init config immediately after mysqld exits.
    drop(secure_init_ini);

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    if !output.status.success() {
        // Leave `.localdev-initializing` in place so we NEVER blindly auto-reinitialize!
        let scrubbed = redactor.redact(combined.trim());
        return Err(MysqlError::OperationFailed(format!(
            "mysqld --initialize failed (exit {:?}): {scrubbed}",
            output.status.code()
        )));
    }

    let Some(mut temp_pw) = parse_temporary_root_password(&combined) else {
        return Err(MysqlError::OperationFailed(
            "mysqld --initialize exited 0, but no temporary root password was captured.".into(),
        ));
    };
    redactor.register_secret(&temp_pw);

    let cred_ref = root_credential_target(instance_id);
    let store_res = store_secret(&cred_ref, "root", &temp_pw);
    // Zero password buffer in memory immediately after storing in Credential Manager.
    unsafe {
        temp_pw.as_bytes_mut().fill(0);
    }
    store_res?;

    // Write ownership marker.
    let marker = InstanceMarker {
        schema: 1,
        instance_id: instance_id.to_string(),
        mysql_series: info.version.series.clone(),
        mysql_version: info.version.raw.clone(),
        created_at: now.clone(),
        initialized_by: "LocalDev Studio".into(),
        password_rotation_pending: true,
    };
    let marker_path = data_dir.join(INSTANCE_MARKER_FILENAME);
    let marker_json = serde_json::to_string_pretty(&marker)
        .map_err(|e| MysqlError::Validation(format!("Failed to serialize marker: {e}")))?;
    fs::write(&marker_path, marker_json).map_err(|source| MysqlError::Io {
        path: marker_path.display().to_string(),
        source,
    })?;

    // Remove `.localdev-initializing` ONLY after full verification & marker write!
    let _ = fs::remove_file(&init_marker);

    row.initialized_at = Some(now);
    row.credential_ref = Some(cred_ref.clone());
    db.upsert_mysql_instance(&row)?;

    tracing::info!(
        instance_id = %instance_id,
        mysql_version = %info.version.raw,
        "Initialized isolated MySQL data directory safely (root secret stored in Windows Credential Manager)"
    );

    Ok(MysqlInitResult {
        instance_id: instance_id.to_string(),
        data_dir: data_dir.display().to_string(),
        marker_path: marker_path.display().to_string(),
        credential_ref: cred_ref,
        temp_password_captured: true,
    })
}

/// Reads an instance ownership marker if present (used to guard against LTS series mismatches).
pub fn read_instance_marker(data_dir: &Path) -> Option<InstanceMarker> {
    let p = data_dir.join(INSTANCE_MARKER_FILENAME);
    let raw = fs::read_to_string(p).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Updates `password_rotation_pending = false` inside `.localdev-instance.json` atomically after
/// the initial expired temporary root password has been replaced with a CSPRNG password.
pub fn mark_instance_password_rotated(data_dir: &Path) -> Result<(), MysqlError> {
    let marker_path = data_dir.join(INSTANCE_MARKER_FILENAME);
    let Some(mut marker) = read_instance_marker(data_dir) else {
        return Ok(());
    };
    marker.password_rotation_pending = false;
    let json = serde_json::to_string_pretty(&marker)
        .map_err(|e| MysqlError::Validation(format!("Failed to serialize marker: {e}")))?;
    let tmp = data_dir.join(format!(
        ".localdev-instance.tmp-{}",
        uuid::Uuid::new_v4().simple()
    ));
    fs::write(&tmp, json).map_err(|source| MysqlError::Io {
        path: tmp.display().to_string(),
        source,
    })?;
    if let Err(source) = fs::rename(&tmp, &marker_path) {
        let _ = fs::remove_file(&tmp);
        return Err(MysqlError::Io {
            path: marker_path.display().to_string(),
            source,
        });
    }
    Ok(())
}
