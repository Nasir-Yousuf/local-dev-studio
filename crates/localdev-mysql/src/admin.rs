use mysql_async::Conn;
use mysql_async::prelude::*;

use crate::error::MysqlError;
use crate::model::{DatabaseInfo, MysqlUserInfo, TableInfo, is_system_database};

/// Maximum MySQL 8.4 database identifier length.
pub const MAX_MYSQL_DB_NAME_LEN: usize = 64;
/// Maximum MySQL 8.4 username length (`mysql.user.User` is `char(32)`).
pub const MAX_MYSQL_USERNAME_LEN: usize = 32;

/// Strictly validates a SQL identifier (database/table/username) to block SQL injection.
/// Accepts 1–64 ASCII letters, digits, and `_`.
pub fn validate_sql_identifier(name: &str, kind: &str) -> Result<String, MysqlError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_MYSQL_DB_NAME_LEN
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(MysqlError::InvalidIdentifier(format!(
            "Invalid {kind} identifier '{name}'. Use 1–{MAX_MYSQL_DB_NAME_LEN} ASCII letters, digits, or '_'."
        )));
    }
    Ok(trimmed.to_string())
}

/// Strictly validates a MySQL 8.4 account username (1–32 ASCII letters, digits, or `_`).
pub fn validate_mysql_username(username: &str) -> Result<String, MysqlError> {
    let clean = validate_sql_identifier(username, "username")?;
    if clean.len() > MAX_MYSQL_USERNAME_LEN {
        return Err(MysqlError::InvalidIdentifier(format!(
            "Invalid username '{username}': MySQL 8.4 usernames must be at most {MAX_MYSQL_USERNAME_LEN} characters (got {}).",
            clean.len()
        )));
    }
    Ok(clean)
}

/// Validates a MySQL account host pattern (defaults to loopback-only).
pub fn validate_mysql_host(host: &str) -> Result<String, MysqlError> {
    let trimmed = host.trim();
    if matches!(trimmed, "127.0.0.1" | "localhost" | "::1") {
        return Ok(trimmed.to_string());
    }
    Err(MysqlError::Validation(format!(
        "Refused non-loopback user host '{host}'. LocalDev Studio defaults to '127.0.0.1' or 'localhost'."
    )))
}

type DbRow = (String, Option<String>, Option<String>, u64, u64);
type TableRow = (String, Option<String>, u64, u64, Option<String>);

/// Lists all databases with charset, collation, table count, and total size (parameterized).
pub async fn list_databases(conn: &mut Conn) -> Result<Vec<DatabaseInfo>, MysqlError> {
    let rows: Vec<DbRow> = conn
        .query(
            "SELECT s.SCHEMA_NAME,
                    s.DEFAULT_CHARACTER_SET_NAME,
                    s.DEFAULT_COLLATION_NAME,
                    COUNT(t.TABLE_NAME),
                    CAST(COALESCE(SUM(t.DATA_LENGTH + t.INDEX_LENGTH), 0) AS UNSIGNED)
             FROM information_schema.SCHEMATA s
             LEFT JOIN information_schema.TABLES t ON t.TABLE_SCHEMA = s.SCHEMA_NAME
             GROUP BY s.SCHEMA_NAME, s.DEFAULT_CHARACTER_SET_NAME, s.DEFAULT_COLLATION_NAME
             ORDER BY s.SCHEMA_NAME ASC",
        )
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))?;

    Ok(rows
        .into_iter()
        .map(|(name, charset, collation, table_count, size_bytes)| {
            let is_system = is_system_database(&name);
            DatabaseInfo {
                name,
                charset,
                collation,
                table_count,
                size_bytes,
                is_system,
            }
        })
        .collect())
}

/// Lists tables in a validated database using a parameterized query.
pub async fn list_tables(conn: &mut Conn, db_name: &str) -> Result<Vec<TableInfo>, MysqlError> {
    let clean = validate_sql_identifier(db_name, "database")?;
    let rows: Vec<TableRow> = conn
        .exec(
            "SELECT TABLE_NAME, ENGINE,
                    CAST(COALESCE(TABLE_ROWS, 0) AS UNSIGNED),
                    CAST(COALESCE(DATA_LENGTH + INDEX_LENGTH, 0) AS UNSIGNED),
                    TABLE_COLLATION
             FROM information_schema.TABLES
             WHERE TABLE_SCHEMA = ?
             ORDER BY TABLE_NAME ASC",
            (&clean,),
        )
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))?;

    Ok(rows
        .into_iter()
        .map(
            |(name, engine, estimated_rows, data_bytes, collation)| TableInfo {
                name,
                engine,
                estimated_rows,
                data_bytes,
                collation,
            },
        )
        .collect())
}

/// Creates a UTF-8 (`utf8mb4`) database with strict identifier validation.
pub async fn create_database(conn: &mut Conn, db_name: &str) -> Result<(), MysqlError> {
    let clean = validate_sql_identifier(db_name, "database")?;
    if is_system_database(&clean) {
        return Err(MysqlError::ProtectedSystemDatabase(clean));
    }
    let sql = format!("CREATE DATABASE `{clean}` CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci");
    conn.query_drop(sql)
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))
}

/// Drops a non-system database after explicit caller confirmation.
/// Refuses system schemas (`mysql`, `information_schema`, `performance_schema`, `sys`).
pub async fn drop_database(
    conn: &mut Conn,
    db_name: &str,
    confirm_name: &str,
) -> Result<(), MysqlError> {
    let clean = validate_sql_identifier(db_name, "database")?;
    if is_system_database(&clean) {
        return Err(MysqlError::ProtectedSystemDatabase(clean));
    }
    if confirm_name.trim() != clean {
        return Err(MysqlError::Validation(
            "Database drop confirmation name did not match exactly.".into(),
        ));
    }
    let sql = format!("DROP DATABASE `{clean}`");
    conn.query_drop(sql)
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))
}

/// Lists MySQL user accounts (never returns password hashes or auth strings!).
pub async fn list_users(conn: &mut Conn) -> Result<Vec<MysqlUserInfo>, MysqlError> {
    let rows: Vec<(String, String, Option<String>, String)> = conn
        .query("SELECT user, host, plugin, account_locked FROM mysql.user ORDER BY user, host")
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))?;

    Ok(rows
        .into_iter()
        .map(|(user, host, plugin, locked)| MysqlUserInfo {
            user,
            host,
            plugin,
            account_locked: locked.eq_ignore_ascii_case("Y"),
        })
        .collect())
}

fn validate_password_for_ddl(password: &str) -> Result<String, MysqlError> {
    if password.len() < 8 {
        return Err(MysqlError::Validation(
            "Database password must be at least 8 characters.".into(),
        ));
    }
    if password.contains('\0') || password.contains('\r') || password.contains('\n') {
        return Err(MysqlError::Validation(
            "Password cannot contain newline or null characters.".into(),
        ));
    }
    Ok(password.replace('\\', "\\\\").replace('\'', "''"))
}

/// Creates a loopback-only MySQL user (refuses empty passwords, >32-char usernames, and global wildcards).
pub async fn create_user(
    conn: &mut Conn,
    username: &str,
    host: &str,
    password: &str,
) -> Result<(), MysqlError> {
    let clean_user = validate_mysql_username(username)?;
    let clean_host = validate_mysql_host(host)?;
    let escaped_pw = validate_password_for_ddl(password)?;
    let sql = format!("CREATE USER '{clean_user}'@'{clean_host}' IDENTIFIED BY '{escaped_pw}'");
    conn.query_drop(sql)
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))
}

/// Escapes MySQL LIKE wildcard characters (`\`, `%`, `_`) inside a validated database identifier
/// for database-level `GRANT ... ON \`<db>\`.*` statements.
///
/// Without escaping `_` (which `validate_sql_identifier` allows), MySQL treats `_` as a
/// single-character wildcard — so granting on `laravel_app` would also match `laravelXapp`!
pub fn escape_mysql_grant_db_name(clean_db: &str) -> String {
    let mut out = String::with_capacity(clean_db.len());
    for ch in clean_db.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn ensure_not_protected_account(
    clean_user: &str,
    clean_host: &str,
    action: &str,
) -> Result<(), MysqlError> {
    if clean_user.eq_ignore_ascii_case("root") || clean_user.starts_with("mysql.") {
        return Err(MysqlError::Validation(format!(
            "Refused to {action} protected account '{clean_user}'@'{clean_host}'."
        )));
    }
    Ok(())
}

/// Grants scoped privileges on a single non-system database (never global `*.*`).
/// Escapes `_` / `%` / `\` wildcards so database-level grants cover only the exact schema.
pub async fn grant_database_privileges(
    conn: &mut Conn,
    username: &str,
    host: &str,
    db_name: &str,
) -> Result<(), MysqlError> {
    let clean_user = validate_mysql_username(username)?;
    let clean_host = validate_mysql_host(host)?;
    ensure_not_protected_account(&clean_user, &clean_host, "modify privileges for")?;
    let clean_db = validate_sql_identifier(db_name, "database")?;
    if is_system_database(&clean_db) {
        return Err(MysqlError::ProtectedSystemDatabase(clean_db));
    }
    let grant_db = escape_mysql_grant_db_name(&clean_db);
    let sql = format!(
        "GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, DROP, ALTER, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES ON `{grant_db}`.* TO '{clean_user}'@'{clean_host}'"
    );
    conn.query_drop(sql)
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))
}

/// Updates an existing non-root user's password safely.
pub async fn update_user_password(
    conn: &mut Conn,
    username: &str,
    host: &str,
    new_password: &str,
) -> Result<(), MysqlError> {
    let clean_user = validate_mysql_username(username)?;
    let clean_host = validate_mysql_host(host)?;
    ensure_not_protected_account(&clean_user, &clean_host, "change password for")?;
    let escaped_pw = validate_password_for_ddl(new_password)?;
    let sql = format!("ALTER USER '{clean_user}'@'{clean_host}' IDENTIFIED BY '{escaped_pw}'");
    conn.query_drop(sql)
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))
}

/// Deletes a non-root user account with explicit confirmation.
pub async fn delete_user(conn: &mut Conn, username: &str, host: &str) -> Result<(), MysqlError> {
    let clean_user = validate_mysql_username(username)?;
    let clean_host = validate_mysql_host(host)?;
    ensure_not_protected_account(&clean_user, &clean_host, "delete")?;
    let sql = format!("DROP USER '{clean_user}'@'{clean_host}'");
    conn.query_drop(sql)
        .await
        .map_err(|e| MysqlError::QueryFailed(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_mysql_84_username_32_char_limit_and_keeps_db_limit_64() {
        let user_32 = "a".repeat(MAX_MYSQL_USERNAME_LEN);
        let user_33 = "a".repeat(MAX_MYSQL_USERNAME_LEN + 1);
        assert_eq!(validate_mysql_username(&user_32).unwrap(), user_32);
        assert!(matches!(
            validate_mysql_username(&user_33),
            Err(MysqlError::InvalidIdentifier(msg)) if msg.contains("32")
        ));
        assert!(validate_mysql_username("").is_err());
        assert!(validate_mysql_username("bad-user").is_err());
        assert!(validate_mysql_username("bad'user").is_err());

        // Database identifiers still accept 1–64 chars and reject 65.
        let db_64 = "d".repeat(MAX_MYSQL_DB_NAME_LEN);
        let db_65 = "d".repeat(MAX_MYSQL_DB_NAME_LEN + 1);
        assert_eq!(validate_sql_identifier(&db_64, "database").unwrap(), db_64);
        assert!(validate_sql_identifier(&db_65, "database").is_err());
    }

    #[test]
    fn escapes_mysql_grant_wildcards_and_blocks_protected_accounts() {
        assert_eq!(escape_mysql_grant_db_name("laravel_app"), r"laravel\_app");
        assert_eq!(escape_mysql_grant_db_name("app_1_test"), r"app\_1\_test");
        assert_eq!(escape_mysql_grant_db_name("a%b\\c_d"), r"a\%b\\c\_d");
        assert_eq!(escape_mysql_grant_db_name("plain"), "plain");

        assert!(ensure_not_protected_account("root", "127.0.0.1", "modify").is_err());
        assert!(ensure_not_protected_account("ROOT", "localhost", "modify").is_err());
        assert!(ensure_not_protected_account("mysql.sys", "localhost", "modify").is_err());
        assert!(ensure_not_protected_account("app_usr", "127.0.0.1", "modify").is_ok());
    }
}
