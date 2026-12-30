use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use localdev_core::{ApiError, ErrorCode, SecretRedactor};
use localdev_laravel::{ArtisanExecutionResult, build_artisan_env};
use localdev_process::ProcessManager;
use localdev_win::CREATE_NO_WINDOW;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::dev_server::dev_server_process_id;

const MAX_LINES: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhpInfoFlag {
    Version,
    Modules,
}

impl PhpInfoFlag {
    pub fn as_arg(self) -> &'static str {
        match self {
            PhpInfoFlag::Version => "-v",
            PhpInfoFlag::Modules => "-m",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PhpInfoFlag::Version => "php -v",
            PhpInfoFlag::Modules => "php -m",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectServerLogsResult {
    pub project_id: String,
    pub running: bool,
    pub lines: Vec<String>,
    #[serde(default)]
    pub entries: Vec<localdev_process::SequencedLogLine>,
    #[serde(default)]
    pub last_seq: u64,
}

fn clean_path_str(p: &Path) -> String {
    let raw = p.display().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

/// Builds shell-free argv for `php -v` / `php -m` using an optional managed `php.ini`.
pub fn build_php_info_args(php_ini: Option<&Path>, flag: PhpInfoFlag) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(ini) = php_ini
        && ini.is_file()
    {
        args.push("-c".into());
        args.push(clean_path_str(ini));
    }
    args.push(flag.as_arg().into());
    args
}

/// Runs `php.exe -v` or `php.exe -m` strictly without a shell inside the validated project root.
pub async fn run_project_php_info(
    php_exe: &Path,
    php_ini: Option<&Path>,
    project_root: &Path,
    flag: PhpInfoFlag,
    redactor: &SecretRedactor,
) -> Result<ArtisanExecutionResult, ApiError> {
    let started = Instant::now();
    let args = build_php_info_args(php_ini, flag);
    let env = build_artisan_env(php_exe, php_ini);

    let mut cmd = Command::new(php_exe);
    cmd.args(&args)
        .current_dir(project_root)
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "PHP info command timed out."))?
        .map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to invoke PHP executable.")
                .with_detail(e.to_string())
        })?;

    let stdout_lines = String::from_utf8_lossy(&output.stdout)
        .lines()
        .take(MAX_LINES)
        .map(|l| redactor.redact(l))
        .collect();
    let stderr_lines = String::from_utf8_lossy(&output.stderr)
        .lines()
        .take(MAX_LINES)
        .map(|l| redactor.redact(l))
        .collect();

    Ok(ArtisanExecutionResult {
        action: flag.label().to_string(),
        php_exe: clean_path_str(php_exe),
        project_root: clean_path_str(project_root),
        exit_code: output.status.code(),
        succeeded: output.status.success(),
        duration_ms: started.elapsed().as_millis() as u64,
        stdout_lines,
        stderr_lines,
    })
}

/// Returns redacted live console lines captured from the project's managed `artisan serve` process.
pub async fn get_project_server_logs(
    manager: &ProcessManager,
    project_id: &str,
) -> ProjectServerLogsResult {
    let proc_id = dev_server_process_id(project_id);
    match manager.diagnostics(&proc_id).await {
        Ok(diag) => {
            let mut entries = diag.log_entries;
            if entries.len() > MAX_LINES {
                let start = entries.len() - MAX_LINES;
                entries = entries.split_off(start);
            }
            let last_seq = diag.last_log_seq;
            let lines = entries.iter().map(|e| e.text.clone()).collect();
            let running = matches!(
                diag.summary.state,
                localdev_process::ProcessState::Starting
                    | localdev_process::ProcessState::Running
                    | localdev_process::ProcessState::Healthy
                    | localdev_process::ProcessState::Degraded
            );
            ProjectServerLogsResult {
                project_id: project_id.to_string(),
                running,
                lines,
                entries,
                last_seq,
            }
        }
        Err(_) => ProjectServerLogsResult {
            project_id: project_id.to_string(),
            running: false,
            lines: Vec::new(),
            entries: Vec::new(),
            last_seq: 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_safe_php_info_argv_without_shell() {
        let args = build_php_info_args(None, PhpInfoFlag::Version);
        assert_eq!(args, vec!["-v"]);
        let mods = build_php_info_args(None, PhpInfoFlag::Modules);
        assert_eq!(mods, vec!["-m"]);
    }
}
