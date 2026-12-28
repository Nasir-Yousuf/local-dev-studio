use localdev_win::{capture_process_identity, is_pid_alive};
use serde::{Deserialize, Serialize};

/// Persisted identity snapshot for a LocalDev-managed background service.
/// Never rely on numeric PID alone — always verify creation timestamp, normalized
/// executable path, runtime identity, and (for MySQL) actual `@@datadir`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedProcessRecord {
    pub service_name: String,
    pub runtime_id: Option<String>,
    pub pid: Option<u32>,
    pub creation_time_100ns: Option<u64>,
    pub exe_path: Option<String>,
    pub config_path: Option<String>,
    pub data_dir: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryStatus {
    /// Live process matches PID + creation timestamp + normalized exe path + runtime identity.
    /// NOTE: callers must still perform service-level readiness checks before marking Healthy!
    Reattached,
    /// No active PID recorded (cleanly stopped or never started).
    Stopped,
    /// Recorded PID no longer exists on the OS.
    StalePid,
    /// Recorded PID exists, but creation time / executable path / datadir does not match.
    /// Never attach to or terminate this process!
    IdentityMismatch,
    /// Process exists or metadata is incomplete so ownership cannot be verified safely.
    OrphanedUnknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryOutcome {
    pub service_name: String,
    pub runtime_id: Option<String>,
    pub pid: Option<u32>,
    pub status: RecoveryStatus,
    pub detail: String,
}

pub fn normalize_windows_path_for_match(path: &str) -> String {
    let trimmed = path.trim();
    let stripped = trimmed
        .strip_prefix(r"\\?\UNC\")
        .map(|r| format!(r"\\{r}"))
        .unwrap_or_else(|| trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed).to_string());
    stripped
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// Verifies a persisted managed process identity against the live OS without ever
/// attaching to or terminating an unverified/unrelated process.
pub fn verify_persisted_identity(record: &PersistedProcessRecord) -> RecoveryOutcome {
    let Some(pid) = record.pid else {
        return RecoveryOutcome {
            service_name: record.service_name.clone(),
            runtime_id: record.runtime_id.clone(),
            pid: None,
            status: RecoveryStatus::Stopped,
            detail: "No persisted running PID recorded.".into(),
        };
    };

    if !is_pid_alive(pid) {
        return RecoveryOutcome {
            service_name: record.service_name.clone(),
            runtime_id: record.runtime_id.clone(),
            pid: Some(pid),
            status: RecoveryStatus::StalePid,
            detail: format!("Recorded PID {pid} is no longer running."),
        };
    }

    let (Some(expected_time), Some(expected_exe), Some(runtime_id)) = (
        record.creation_time_100ns,
        record.exe_path.as_deref(),
        record.runtime_id.as_deref(),
    ) else {
        return RecoveryOutcome {
            service_name: record.service_name.clone(),
            runtime_id: record.runtime_id.clone(),
            pid: Some(pid),
            status: RecoveryStatus::OrphanedUnknown,
            detail: format!(
                "PID {pid} is alive, but persisted identity metadata is incomplete (missing creation time, executable path, or runtime ID). Refusing to attach or terminate."
            ),
        };
    };

    if runtime_id.trim().is_empty() || expected_exe.trim().is_empty() {
        return RecoveryOutcome {
            service_name: record.service_name.clone(),
            runtime_id: record.runtime_id.clone(),
            pid: Some(pid),
            status: RecoveryStatus::OrphanedUnknown,
            detail: format!(
                "PID {pid} has empty runtime or executable identity metadata. Refusing to attach or terminate."
            ),
        };
    }

    let actual = match capture_process_identity(pid) {
        Ok(id) => id,
        Err(err) => {
            return RecoveryOutcome {
                service_name: record.service_name.clone(),
                runtime_id: Some(runtime_id.to_string()),
                pid: Some(pid),
                status: RecoveryStatus::OrphanedUnknown,
                detail: format!(
                    "Unable to query live identity for PID {pid} ({err}). Refusing to attach or terminate."
                ),
            };
        }
    };

    if actual.creation_time_100ns != expected_time {
        return RecoveryOutcome {
            service_name: record.service_name.clone(),
            runtime_id: Some(runtime_id.to_string()),
            pid: Some(pid),
            status: RecoveryStatus::IdentityMismatch,
            detail: format!(
                "PID {pid} creation timestamp mismatch (expected {expected_time}, live {}). Possible PID reuse — refusing to attach or terminate.",
                actual.creation_time_100ns
            ),
        };
    }

    let expected_norm = normalize_windows_path_for_match(expected_exe);
    let actual_norm = normalize_windows_path_for_match(&actual.executable_path);
    if expected_norm != actual_norm {
        return RecoveryOutcome {
            service_name: record.service_name.clone(),
            runtime_id: Some(runtime_id.to_string()),
            pid: Some(pid),
            status: RecoveryStatus::IdentityMismatch,
            detail: format!(
                "PID {pid} executable mismatch (expected '{expected_exe}', live '{}'). Refusing to attach or terminate.",
                actual.executable_path
            ),
        };
    }

    RecoveryOutcome {
        service_name: record.service_name.clone(),
        runtime_id: Some(runtime_id.to_string()),
        pid: Some(pid),
        status: RecoveryStatus::Reattached,
        detail: format!(
            "Verified live process identity for PID {pid} ({runtime_id}). Run service health probe before marking Healthy."
        ),
    }
}

/// Validates live MySQL server identity during recovery: requires expected `@@datadir` match
/// and rejects MariaDB or mismatched server versions.
pub fn verify_mysql_recovery_server(
    expected_data_dir: &str,
    actual_datadir: &str,
    server_version: &str,
) -> Result<(), String> {
    let lower_ver = server_version.to_ascii_lowercase();
    if lower_ver.contains("mariadb") {
        return Err(format!(
            "Refused to attach: server reports MariaDB ({server_version}), not managed MySQL."
        ));
    }
    if !server_version.trim().starts_with("8.") {
        return Err(format!(
            "Refused to attach: unexpected MySQL server version '{server_version}'."
        ));
    }
    let exp = normalize_windows_path_for_match(expected_data_dir);
    let act = normalize_windows_path_for_match(actual_datadir);
    if exp.is_empty() || exp != act {
        return Err(format!(
            "Refused to attach: MySQL @@datadir mismatch (expected '{expected_data_dir}', live '{actual_datadir}')."
        ));
    }
    Ok(())
}
