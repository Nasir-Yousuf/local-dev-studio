use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::ProcessError;

/// Bounded stdout/stderr capture policy to prevent memory growth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputCaptureConfig {
    pub capture_stdout: bool,
    pub capture_stderr: bool,
    /// Maximum number of lines retained per stream in memory.
    pub max_retained_lines: usize,
    /// Maximum bytes retained per single line (longer lines are truncated safely).
    pub max_line_bytes: usize,
}

impl Default for OutputCaptureConfig {
    fn default() -> Self {
        Self {
            capture_stdout: true,
            capture_stderr: true,
            max_retained_lines: 500,
            max_line_bytes: 4096,
        }
    }
}

/// Bounded automatic restart policy evaluated after an unexpected exit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RestartPolicy {
    #[default]
    Never,
    OnFailure {
        max_retries: u32,
        backoff_ms: u64,
    },
    Always {
        max_retries: u32,
        backoff_ms: u64,
    },
}

/// How the supervisor attempts a graceful shutdown before consulting timeout policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShutdownStrategy {
    /// Close stdin (if piped) and wait for clean exit.
    #[default]
    StandardClose,
    /// Write a UTF-8 command line (e.g., `"quit\n"`) to stdin and close it.
    StdinLine { line: String },
    /// Signal a Win32 named event (`{pid}` is replaced with the live PID).
    NamedEvent { name_template: String },
    /// Execute a validated helper command directly (e.g., future `mysqladmin shutdown`).
    /// Never invokes a shell.
    GracefulCommand {
        executable: PathBuf,
        args: Vec<String>,
    },
}

/// Returns `true` if an environment variable key likely contains sensitive credentials.
/// Sensitive values are automatically registered into `SecretRedactor` and never logged.
pub fn is_sensitive_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    [
        "PASS",
        "SECRET",
        "TOKEN",
        "CRED",
        "API_KEY",
        "APP_KEY",
        "PRIVATE_KEY",
    ]
    .iter()
    .any(|needle| upper.contains(needle))
}

/// Complete validated specification for a supervised child process.
/// Uses direct executable invocation with structured arguments — zero shell execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessSpec {
    pub id: String,
    pub display_name: String,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub working_dir: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    pub expected_port: Option<u16>,
    pub startup_timeout_ms: u64,
    pub shutdown_timeout_ms: u64,
    pub restart_policy: RestartPolicy,
    pub shutdown_strategy: ShutdownStrategy,
    /// When `false` (mandatory for MySQL), a supervisor crash or exit will NOT
    /// abruptly terminate the process via `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    pub kill_on_job_close: bool,
    /// When `false` (mandatory for MySQL), normal shutdown timeout will transition
    /// to `Failed` and surface diagnostics instead of calling `TerminateProcess`.
    pub allow_force_kill_on_timeout: bool,
    pub output: OutputCaptureConfig,
}

impl ProcessSpec {
    pub fn new(
        id: impl Into<String>,
        display_name: impl Into<String>,
        executable: PathBuf,
    ) -> Self {
        Self {
            id: id.into(),
            display_name: display_name.into(),
            executable,
            args: Vec::new(),
            working_dir: None,
            env: BTreeMap::new(),
            expected_port: None,
            startup_timeout_ms: 15_000,
            shutdown_timeout_ms: 15_000,
            restart_policy: RestartPolicy::Never,
            shutdown_strategy: ShutdownStrategy::StandardClose,
            kill_on_job_close: true,
            allow_force_kill_on_timeout: true,
            output: OutputCaptureConfig::default(),
        }
    }

    pub fn validate(&self) -> Result<(), ProcessError> {
        if self.id.trim().is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(ProcessError::InvalidConfig(
                "Process id must be non-empty and contain only ASCII letters, digits, '-' or '_'."
                    .into(),
            ));
        }

        if self.display_name.trim().is_empty() {
            return Err(ProcessError::InvalidConfig(
                "Display name cannot be empty.".into(),
            ));
        }

        if self.executable.as_os_str().is_empty() {
            return Err(ProcessError::InvalidConfig(
                "Executable path cannot be empty.".into(),
            ));
        }

        if !self.executable.is_file() {
            return Err(ProcessError::InvalidConfig(format!(
                "Executable does not exist or is not a file: {}",
                self.executable.display()
            )));
        }

        for arg in &self.args {
            if arg.contains('\0') {
                return Err(ProcessError::InvalidConfig(
                    "Process arguments cannot contain null bytes.".into(),
                ));
            }
        }

        if let Some(ref wd) = self.working_dir {
            if !wd.is_absolute() {
                return Err(ProcessError::InvalidConfig(
                    "Working directory must be an absolute path.".into(),
                ));
            }
            if !wd.is_dir() {
                return Err(ProcessError::InvalidConfig(format!(
                    "Working directory does not exist: {}",
                    wd.display()
                )));
            }
        }

        for (k, v) in &self.env {
            if k.is_empty() || k.contains('=') || k.contains('\0') || v.contains('\0') {
                return Err(ProcessError::InvalidConfig(format!(
                    "Invalid environment variable entry for key '{k}'."
                )));
            }
        }

        if self.expected_port == Some(0) {
            return Err(ProcessError::InvalidConfig(
                "Expected port must be between 1 and 65535.".into(),
            ));
        }

        if self.startup_timeout_ms == 0 || self.shutdown_timeout_ms == 0 {
            return Err(ProcessError::InvalidConfig(
                "Startup and shutdown timeouts must be greater than zero.".into(),
            ));
        }

        if let ShutdownStrategy::GracefulCommand { executable, args } = &self.shutdown_strategy {
            if !executable.is_file() {
                return Err(ProcessError::InvalidConfig(format!(
                    "Graceful shutdown command does not exist: {}",
                    executable.display()
                )));
            }
            if args.iter().any(|a| a.contains('\0')) {
                return Err(ProcessError::InvalidConfig(
                    "Graceful shutdown arguments cannot contain null bytes.".into(),
                ));
            }
        }

        if let ShutdownStrategy::NamedEvent { name_template } = &self.shutdown_strategy
            && name_template.trim().is_empty()
        {
            return Err(ProcessError::InvalidConfig(
                "Named event template cannot be empty.".into(),
            ));
        }

        if self.output.max_retained_lines == 0 || self.output.max_line_bytes == 0 {
            return Err(ProcessError::InvalidConfig(
                "Output retention limits must be greater than zero.".into(),
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_real_executable_and_rejects_bad_inputs() {
        let exe = std::env::current_exe().unwrap();
        let valid = ProcessSpec::new("test-proc", "Test Proc", exe.clone());
        assert!(valid.validate().is_ok());

        let mut bad_id = valid.clone();
        bad_id.id = "bad id; calc".into();
        assert!(bad_id.validate().is_err());

        let mut missing_exe = valid.clone();
        missing_exe.executable = PathBuf::from(r"C:\nonexistent\missing.exe");
        assert!(missing_exe.validate().is_err());

        let mut null_arg = valid.clone();
        null_arg.args.push("hello\0world".into());
        assert!(null_arg.validate().is_err());

        let mut zero_port = valid;
        zero_port.expected_port = Some(0);
        assert!(zero_port.validate().is_err());
    }

    #[test]
    fn detects_sensitive_env_keys() {
        assert!(is_sensitive_env_key("DB_PASSWORD"));
        assert!(is_sensitive_env_key("mysql_pwd_token"));
        assert!(is_sensitive_env_key("API_KEY"));
        assert!(!is_sensitive_env_key("PHPRC"));
        assert!(!is_sensitive_env_key("PATH"));
    }
}
