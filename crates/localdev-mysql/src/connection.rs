use std::io::Write;
use std::net::IpAddr;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use localdev_core::SecretRedactor;
use localdev_win::{CREATE_NO_WINDOW, SecureTempFile, read_secret, store_secret};
use mysql_async::prelude::*;
use mysql_async::{Conn, OptsBuilder, SslOpts};

use crate::detect::strip_verbatim_path;
use crate::error::MysqlError;
use crate::instance::root_credential_target;
use crate::model::MysqlBuildInfo;
use crate::supervision::build_client_cnf_content;

/// Result of a real SQL readiness + identity probe against a running MySQL instance.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MysqlIdentityProbe {
    pub ping_ok: bool,
    pub server_version: String,
    pub server_datadir: String,
    pub datadir_matches_expected: bool,
    pub database_count: u64,
}

fn normalize_dir_for_compare(p: &str) -> String {
    let trimmed = p.trim().strip_prefix(r"\\?\").unwrap_or(p.trim());
    trimmed
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn loopback_host(bind_address: &str) -> String {
    match bind_address.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) if !v6.is_unspecified() => v6.to_string(),
        Ok(IpAddr::V6(_)) => "::1".into(),
        Ok(IpAddr::V4(v4)) if !v4.is_unspecified() => v4.to_string(),
        _ => "127.0.0.1".into(),
    }
}

/// Builds `mysql_async::OptsBuilder` using the instance's own `ca.pem` for TLS
/// (satisfies MySQL 8.4 `caching_sha2_password` encryption without OpenSSL DLLs).
/// Domain validation is skipped solely because MySQL's auto-generated cert lacks an IP SAN
/// for `127.0.0.1`; we additionally verify `SELECT @@datadir` matches our managed directory.
pub fn build_opts(
    bind_address: &str,
    port: u16,
    user: &str,
    password: &str,
    data_dir: Option<&Path>,
) -> OptsBuilder {
    let host = loopback_host(bind_address);
    let mut ssl = SslOpts::default().with_danger_skip_domain_validation(true);
    if let Some(dir) = data_dir {
        let ca = strip_verbatim_path(&dir.join("ca.pem"));
        if ca.is_file() {
            ssl = ssl.with_root_certs(vec![ca.into()]);
        } else {
            ssl = ssl.with_danger_accept_invalid_certs(true);
        }
    } else {
        ssl = ssl.with_danger_accept_invalid_certs(true);
    }

    OptsBuilder::default()
        .ip_or_hostname(host)
        .tcp_port(port)
        .user(Some(user))
        .pass(Some(password))
        .ssl_opts(ssl)
}

/// Opens an authenticated TLS loopback connection via `mysql_async`.
pub async fn connect_instance(
    instance_id: &str,
    bind_address: &str,
    port: u16,
    data_dir: &Path,
    redactor: &SecretRedactor,
    explicit_password: Option<&str>,
) -> Result<Conn, MysqlError> {
    let mut pw = match explicit_password {
        Some(p) => p.to_string(),
        None => read_secret(&root_credential_target(instance_id))?.ok_or_else(|| {
            MysqlError::AuthError("Root credential missing from Credential Manager.".into())
        })?,
    };
    redactor.register_secret(&pw);
    let opts = build_opts(bind_address, port, "root", &pw, Some(data_dir));
    unsafe {
        pw.as_bytes_mut().fill(0);
    }

    let conn = Conn::new(opts).await.map_err(|e| {
        let msg = redactor.redact(&e.to_string());
        if msg.to_ascii_lowercase().contains("access denied") {
            MysqlError::AuthError(msg)
        } else {
            MysqlError::ConnectionFailed(msg)
        }
    })?;
    Ok(conn)
}

/// Executes a harmless readiness & identity query (`SELECT 1, @@version, @@datadir`)
/// to prove we are connected to the *intended* managed MySQL instance (not a rogue server).
pub async fn verify_instance_identity(
    conn: &mut Conn,
    expected_data_dir: &Path,
) -> Result<MysqlIdentityProbe, MysqlError> {
    let row: Option<(i32, String, String)> = conn
        .query_first("SELECT 1, @@version, @@datadir")
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))?;
    let (ping_val, server_version, server_datadir) =
        row.ok_or_else(|| MysqlError::QueryFailed("Empty identity probe response.".into()))?;

    let db_count: Option<u64> = conn
        .query_first("SELECT COUNT(*) FROM information_schema.SCHEMATA")
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))?;

    let expected_norm = normalize_dir_for_compare(&expected_data_dir.display().to_string());
    let actual_norm = normalize_dir_for_compare(&server_datadir);

    Ok(MysqlIdentityProbe {
        ping_ok: ping_val == 1,
        server_version,
        server_datadir,
        datadir_matches_expected: expected_norm == actual_norm,
        database_count: db_count.unwrap_or(0),
    })
}

/// Escapes a SQL string literal safely for `ALTER USER` / `CREATE USER` DDL statements
/// that MySQL does not allow as prepared-statement placeholders.
fn escape_sql_literal(s: &str) -> Result<String, MysqlError> {
    if s.contains('\0') {
        return Err(MysqlError::InvalidIdentifier(
            "SQL literal cannot contain null bytes.".into(),
        ));
    }
    Ok(s.replace('\\', "\\\\").replace('\'', "''"))
}

/// Generates a strong random password (32 ASCII characters, URL/INI-safe) using CSPRNG `uuid` v4.
pub fn generate_strong_password() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    let b = uuid::Uuid::new_v4().simple().to_string();
    format!("Ld!{}{}9a", &a[..16], &b[..12])
}

/// Rotates an expired temporary root password immediately after first boot using
/// `mysql.exe --defaults-extra-file=<owner-only-cnf> --connect-expired-password`
/// with SQL piped via **stdin** (zero passwords on process argv or logs!).
/// Also ensures `'root'@'127.0.0.1'` exists for strict loopback TCP connections.
pub async fn rotate_expired_root_password(
    ipc_dir: &Path,
    info: &MysqlBuildInfo,
    instance_id: &str,
    bind_address: &str,
    port: u16,
    new_password: &str,
    redactor: &SecretRedactor,
) -> Result<(), MysqlError> {
    if new_password.len() < 8 {
        return Err(MysqlError::Validation(
            "Root password must be at least 8 characters (empty root passwords are prohibited)."
                .into(),
        ));
    }
    let mysql_exe = info
        .mysql_exe
        .as_deref()
        .ok_or_else(|| MysqlError::InvalidInstallation("mysql.exe not found.".into()))?;

    let mut current_pw = read_secret(&root_credential_target(instance_id))?
        .ok_or_else(|| MysqlError::AuthError("Temporary root credential missing.".into()))?;
    redactor.register_secret(&current_pw);
    redactor.register_secret(new_password);

    let host = loopback_host(bind_address);
    let mut cnf = build_client_cnf_content("root", &current_pw, &host, port)?;
    unsafe {
        current_pw.as_bytes_mut().fill(0);
    }

    let secure_cnf =
        SecureTempFile::create(ipc_dir, "localdev-mysql-rotate", "cnf", cnf.as_bytes())?;
    unsafe {
        cnf.as_bytes_mut().fill(0);
    }

    let escaped_pw = escape_sql_literal(new_password)?;
    let mut sql = format!(
        "ALTER USER 'root'@'localhost' IDENTIFIED BY '{escaped_pw}';\n\
         CREATE USER IF NOT EXISTS 'root'@'127.0.0.1' IDENTIFIED BY '{escaped_pw}';\n\
         ALTER USER 'root'@'127.0.0.1' IDENTIFIED BY '{escaped_pw}';\n\
         GRANT ALL PRIVILEGES ON *.* TO 'root'@'127.0.0.1' WITH GRANT OPTION;\n\
         FLUSH PRIVILEGES;\n"
    );

    let exe_path = strip_verbatim_path(Path::new(mysql_exe));
    let cnf_path = strip_verbatim_path(secure_cnf.path());
    let sql_bytes = sql.as_bytes().to_vec();
    unsafe {
        sql.as_bytes_mut().fill(0);
    }

    let output = tokio::task::spawn_blocking(move || {
        let mut child = Command::new(&exe_path)
            .arg(format!("--defaults-extra-file={}", cnf_path.display()))
            .arg("--connect-expired-password")
            .arg("--batch")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            let mut buf = sql_bytes;
            let _ = stdin.write_all(&buf);
            buf.fill(0);
        }
        child.wait_with_output()
    })
    .await
    .map_err(|e| MysqlError::OperationFailed(format!("root rotation task failed: {e}")))?
    .map_err(|source| MysqlError::Io {
        path: mysql_exe.to_string(),
        source,
    })?;

    drop(secure_cnf);

    if !output.status.success() {
        let stderr = redactor.redact(&String::from_utf8_lossy(&output.stderr));
        return Err(MysqlError::AuthError(format!(
            "Failed to rotate expired root password (exit {:?}): {}",
            output.status.code(),
            stderr.trim()
        )));
    }

    store_secret(&root_credential_target(instance_id), "root", new_password)?;
    Ok(())
}
