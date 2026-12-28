use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::IpAddr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use chrono::Utc;
use localdev_core::{BackupDbRow, MetadataDb, SecretRedactor, StoragePaths};
use localdev_win::{CREATE_NO_WINDOW, SecureTempFile, read_secret};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::admin::validate_sql_identifier;
use crate::detect::strip_verbatim_path;
use crate::error::MysqlError;
use crate::instance::{root_credential_target, validate_instance_id};
use crate::model::{BackupRecord, MysqlBuildInfo, is_system_database};
use crate::supervision::build_client_cnf_content;

const DUMP_COMPLETION_MARKER: &str = "-- Dump completed on";

pub struct MysqlBackupParams<'a> {
    pub info: &'a MysqlBuildInfo,
    pub instance_id: &'a str,
    pub database_name: Option<&'a str>,
    pub bind_address: &'a str,
    pub port: u16,
    pub notes: Option<&'a str>,
    pub explicit_password: Option<&'a str>,
}

pub struct MysqlRestoreParams<'a> {
    pub info: &'a MysqlBuildInfo,
    pub instance_id: &'a str,
    pub backup_id: &'a str,
    pub bind_address: &'a str,
    pub port: u16,
    pub pre_restore_database: Option<&'a str>,
    pub explicit_password: Option<&'a str>,
}

pub fn managed_instance_backups_dir(paths: &StoragePaths, instance_id: &str) -> PathBuf {
    paths.backups_mysql_dir().join(instance_id)
}

fn loopback_host(bind_address: &str) -> String {
    match bind_address.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) if !v6.is_unspecified() => v6.to_string(),
        Ok(IpAddr::V6(_)) => "::1".into(),
        Ok(IpAddr::V4(v4)) if !v4.is_unspecified() => v4.to_string(),
        _ => "127.0.0.1".into(),
    }
}

fn compute_sha256_file(path: &Path) -> Result<String, MysqlError> {
    let mut f = File::open(path).map_err(|source| MysqlError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|source| MysqlError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

/// Checks the tail of a SQL dump file for mysqldump's official completion marker.
pub fn verify_dump_completion_marker(path: &Path) -> Result<bool, MysqlError> {
    let mut f = File::open(path).map_err(|source| MysqlError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let len = f
        .metadata()
        .map_err(|source| MysqlError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();
    if len == 0 {
        return Ok(false);
    }
    let seek_back = len.min(4096) as i64;
    f.seek(SeekFrom::End(-seek_back))
        .map_err(|source| MysqlError::Io {
            path: path.display().to_string(),
            source,
        })?;
    let mut tail = Vec::new();
    f.read_to_end(&mut tail).map_err(|source| MysqlError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(String::from_utf8_lossy(&tail).contains(DUMP_COMPLETION_MARKER))
}

/// Lists cataloged backups for `instance_id` from SQLite.
pub fn list_mysql_backups(
    db: &MetadataDb,
    instance_id: &str,
) -> Result<Vec<BackupRecord>, MysqlError> {
    validate_instance_id(instance_id)?;
    let rows = db.list_backups("mysql", instance_id)?;
    Ok(rows
        .into_iter()
        .map(|r| BackupRecord {
            id: r.id,
            instance_id: r.target_id,
            database_name: None,
            file_path: r.file_path,
            size_bytes: r.size_bytes,
            sha256: r.sha256,
            created_at: r.created_at,
            notes: r.notes,
        })
        .collect())
}

/// Creates a consistent logical backup using real `mysqldump.exe` + owner-only `--defaults-extra-file`.
/// Writes to a `.tmp` file first, verifies exit code 0 + completion marker + SHA-256, then
/// promotes atomically (never overwrites an existing backup!).
pub async fn create_mysql_backup(
    paths: &StoragePaths,
    db_path: &Path,
    redactor: &SecretRedactor,
    params: MysqlBackupParams<'_>,
    cancel: &CancellationToken,
) -> Result<BackupRecord, MysqlError> {
    validate_instance_id(params.instance_id)?;
    let mysqldump = params
        .info
        .mysqldump_exe
        .as_deref()
        .ok_or_else(|| MysqlError::InvalidInstallation("mysqldump.exe not found.".into()))?;

    let validated_db = if let Some(name) = params.database_name {
        let clean = validate_sql_identifier(name, "database")?;
        if is_system_database(&clean) {
            return Err(MysqlError::ProtectedSystemDatabase(clean));
        }
        Some(clean)
    } else {
        None
    };

    let backup_dir = managed_instance_backups_dir(paths, params.instance_id);
    fs::create_dir_all(&backup_dir).map_err(|source| MysqlError::Io {
        path: backup_dir.display().to_string(),
        source,
    })?;

    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let tag = validated_db.as_deref().unwrap_or("all");
    let final_path = backup_dir.join(format!("{tag}-{stamp}.sql"));
    if final_path.exists() {
        return Err(MysqlError::BackupFailed(format!(
            "Backup file already exists (refusing overwrite): {}",
            final_path.display()
        )));
    }
    let tmp_path = backup_dir.join(format!("{tag}-{stamp}.sql.tmp"));

    let mut pw = match params.explicit_password {
        Some(p) => p.to_string(),
        None => read_secret(&root_credential_target(params.instance_id))?
            .ok_or_else(|| MysqlError::AuthError("Root credential missing.".into()))?,
    };
    redactor.register_secret(&pw);
    let host = loopback_host(params.bind_address);
    let mut cnf = build_client_cnf_content("root", &pw, &host, params.port)?;
    unsafe {
        pw.as_bytes_mut().fill(0);
    }

    let secure_cnf = SecureTempFile::create(
        &paths.cache_ipc_dir(),
        "localdev-mysql-dump",
        "cnf",
        cnf.as_bytes(),
    )?;
    unsafe {
        cnf.as_bytes_mut().fill(0);
    }

    let mut args = vec![
        format!(
            "--defaults-extra-file={}",
            strip_verbatim_path(secure_cnf.path()).display()
        ),
        "--single-transaction".into(),
        "--quick".into(),
        "--routines".into(),
        "--triggers".into(),
        "--events".into(),
        "--hex-blob".into(),
        "--default-character-set=utf8mb4".into(),
        "--set-gtid-purged=OFF".into(),
    ];
    if let Some(ref db_name) = validated_db {
        args.push("--databases".into());
        args.push(db_name.clone());
    } else {
        args.push("--all-databases".into());
    }

    let mut child = Command::new(strip_verbatim_path(Path::new(mysqldump)))
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| MysqlError::Io {
            path: mysqldump.to_string(),
            source,
        })?;

    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let mut out_file = File::create(&tmp_path).map_err(|source| MysqlError::Io {
        path: tmp_path.display().to_string(),
        source,
    })?;

    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        buf
    });

    let mut chunk = [0u8; 64 * 1024];
    let stream_res: Result<(), MysqlError> = loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                break Err(MysqlError::Cancelled);
            }
            n = stdout.read(&mut chunk) => match n {
                Ok(0) => break Ok(()),
                Ok(read_n) => {
                    if let Err(source) = out_file.write_all(&chunk[..read_n]) {
                        let _ = child.start_kill();
                        let _ = child.wait().await;
                        break Err(MysqlError::Io {
                            path: tmp_path.display().to_string(),
                            source,
                        });
                    }
                }
                Err(source) => {
                    let _ = child.start_kill();
                    let _ = child.wait().await;
                    break Err(MysqlError::Io {
                        path: tmp_path.display().to_string(),
                        source,
                    });
                }
            }
        }
    };

    if let Err(e) = stream_res {
        drop(out_file);
        drop(secure_cnf);
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    let _ = out_file.sync_all();
    drop(out_file);
    let status = child
        .wait()
        .await
        .map_err(|e| MysqlError::BackupFailed(format!("mysqldump wait failed: {e}")))?;
    drop(secure_cnf);

    let stderr_bytes = err_task.await.unwrap_or_default();
    let stderr_text = redactor.redact(&String::from_utf8_lossy(&stderr_bytes));

    if !status.success() {
        let _ = fs::remove_file(&tmp_path);
        return Err(MysqlError::BackupFailed(format!(
            "mysqldump exited {:?}: {}",
            status.code(),
            stderr_text.trim()
        )));
    }

    if !verify_dump_completion_marker(&tmp_path)? {
        let _ = fs::remove_file(&tmp_path);
        return Err(MysqlError::BackupFailed(
            "Dump file is missing mysqldump completion marker ('-- Dump completed on').".into(),
        ));
    }

    let sha256 = compute_sha256_file(&tmp_path)?;
    let size_bytes = fs::metadata(&tmp_path)
        .map_err(|source| MysqlError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?
        .len();

    fs::rename(&tmp_path, &final_path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        MysqlError::Io {
            path: final_path.display().to_string(),
            source,
        }
    })?;

    let now = Utc::now().to_rfc3339();
    let backup_id = Uuid::new_v4().to_string();
    let clean_final = strip_verbatim_path(&final_path).display().to_string();
    let note_str = params
        .notes
        .map(ToString::to_string)
        .or_else(|| validated_db.as_ref().map(|d| format!("db:{d}")));

    let db_row = BackupDbRow {
        id: backup_id.clone(),
        kind: "mysql".into(),
        target_id: params.instance_id.to_string(),
        file_path: clean_final.clone(),
        size_bytes,
        sha256: sha256.clone(),
        created_at: now.clone(),
        notes: note_str.clone(),
    };
    let db_path_owned = db_path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path_owned)?;
        db.insert_backup(&db_row)
    })
    .await
    .map_err(|e| MysqlError::BackupFailed(format!("SQLite catalog task failed: {e}")))??;

    Ok(BackupRecord {
        id: backup_id,
        instance_id: params.instance_id.to_string(),
        database_name: validated_db,
        file_path: clean_final,
        size_bytes,
        sha256,
        created_at: now,
        notes: note_str,
    })
}

/// Safely restores a cataloged backup into `instance_id` after verifying:
/// 1. Backup stays strictly inside `<DataRoot>\backups\mysql\<instance-id>\`.
/// 2. SHA-256 matches catalog record (refuses corrupted/tampered dumps!).
/// 3. Completion marker `-- Dump completed on` is present.
/// 4. Optional pre-restore safety backup succeeds before touching existing data.
pub async fn restore_mysql_backup(
    paths: &StoragePaths,
    db_path: &Path,
    redactor: &SecretRedactor,
    params: MysqlRestoreParams<'_>,
    cancel: &CancellationToken,
) -> Result<Option<BackupRecord>, MysqlError> {
    validate_instance_id(params.instance_id)?;
    let mysql_exe = params
        .info
        .mysql_exe
        .as_deref()
        .ok_or_else(|| MysqlError::InvalidInstallation("mysql.exe not found.".into()))?;

    let db_path_owned = db_path.to_path_buf();
    let backup_id_owned = params.backup_id.to_string();
    let row = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_path_owned)?;
        db.get_backup(&backup_id_owned)
    })
    .await
    .map_err(|e| MysqlError::BackupFailed(format!("SQLite lookup task failed: {e}")))??
    .ok_or_else(|| MysqlError::BackupFailed(format!("Backup '{}' not found.", params.backup_id)))?;
    if row.kind != "mysql" || row.target_id != params.instance_id {
        return Err(MysqlError::BackupFailed(
            "Backup does not belong to the selected MySQL instance.".into(),
        ));
    }

    let backup_dir = managed_instance_backups_dir(paths, params.instance_id);
    let backup_path = StoragePaths::ensure_within(&backup_dir, Path::new(&row.file_path))
        .map_err(|e| MysqlError::UnsafeDataDir(e.to_string()))?;
    if !backup_path.is_file() {
        return Err(MysqlError::BackupFailed(format!(
            "Backup file missing on disk: {}",
            backup_path.display()
        )));
    }

    let actual_sha = compute_sha256_file(&backup_path)?;
    if !actual_sha.eq_ignore_ascii_case(&row.sha256) {
        return Err(MysqlError::BackupFailed(format!(
            "Backup SHA-256 mismatch! Expected {}, got {}. Refusing to restore corrupted backup.",
            row.sha256, actual_sha
        )));
    }
    if !verify_dump_completion_marker(&backup_path)? {
        return Err(MysqlError::BackupFailed(
            "Backup file is missing completion marker. Refusing restore.".into(),
        ));
    }

    // Create a pre-restore safety backup if requested.
    let pre_restore = if let Some(target_db) = params.pre_restore_database {
        Some(
            create_mysql_backup(
                paths,
                db_path,
                redactor,
                MysqlBackupParams {
                    info: params.info,
                    instance_id: params.instance_id,
                    database_name: Some(target_db),
                    bind_address: params.bind_address,
                    port: params.port,
                    notes: Some("automatic pre-restore safety backup"),
                    explicit_password: params.explicit_password,
                },
                cancel,
            )
            .await?,
        )
    } else {
        None
    };

    if cancel.is_cancelled() {
        return Err(MysqlError::Cancelled);
    }

    let mut pw = match params.explicit_password {
        Some(p) => p.to_string(),
        None => read_secret(&root_credential_target(params.instance_id))?
            .ok_or_else(|| MysqlError::AuthError("Root credential missing.".into()))?,
    };
    redactor.register_secret(&pw);
    let host = loopback_host(params.bind_address);
    let mut cnf = build_client_cnf_content("root", &pw, &host, params.port)?;
    unsafe {
        pw.as_bytes_mut().fill(0);
    }

    let secure_cnf = SecureTempFile::create(
        &paths.cache_ipc_dir(),
        "localdev-mysql-restore",
        "cnf",
        cnf.as_bytes(),
    )?;
    unsafe {
        cnf.as_bytes_mut().fill(0);
    }

    let dump_file = File::open(&backup_path).map_err(|source| MysqlError::Io {
        path: backup_path.display().to_string(),
        source,
    })?;
    let exe_clean = strip_verbatim_path(Path::new(mysql_exe));
    let cnf_clean = strip_verbatim_path(secure_cnf.path());

    let output = tokio::task::spawn_blocking(move || {
        std::process::Command::new(&exe_clean)
            .arg(format!("--defaults-extra-file={}", cnf_clean.display()))
            .arg("--default-character-set=utf8mb4")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::from(dump_file))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
    })
    .await
    .map_err(|e| MysqlError::BackupFailed(format!("Restore task failed: {e}")))?
    .map_err(|source| MysqlError::Io {
        path: mysql_exe.to_string(),
        source,
    })?;

    drop(secure_cnf);

    if !output.status.success() {
        let stderr = redactor.redact(&String::from_utf8_lossy(&output.stderr));
        return Err(MysqlError::BackupFailed(format!(
            "mysql restore failed (exit {:?}): {}",
            output.status.code(),
            stderr.trim()
        )));
    }

    Ok(pre_restore)
}
