use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use localdev_core::{ApiError, ErrorCode, SecretRedactor};
use localdev_laravel::{ArtisanExecutionResult, build_artisan_env};
use localdev_process::ProcessManager;
use localdev_win::{CREATE_NO_WINDOW, JobObject, capture_process_identity};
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

/// Builds shell-free argv for `php -v` / `php -m` using an isolated managed `php.ini`.
pub fn build_php_info_args(php_ini: Option<&Path>, flag: PhpInfoFlag) -> Vec<String> {
    let mut args = vec!["-n".into()];
    if let Some(ini) = php_ini
        && ini.is_file()
    {
        args.push("-c".into());
        args.push(clean_path_str(ini));
    }
    args.push(flag.as_arg().into());
    args
}

const BLOCKED_TERMINAL_ARTISAN_COMMANDS: &[&str] = &[
    "migrate:fresh",
    "migrate:refresh",
    "migrate:reset",
    "db:wipe",
    "db:seed",
    "key:generate",
    "tinker",
    "serve",
];

const ALLOWED_TERMINAL_COMPOSER_SUBCOMMANDS: &[&str] = &[
    "--version",
    "-V",
    "about",
    "diagnose",
    "validate",
    "show",
    "status",
    "outdated",
    "check-platform-reqs",
    "dump-autoload",
    "dumpautoload",
    "clear-cache",
    "clearcache",
    "install",
    "update",
    "require",
    "remove",
    "fund",
    "licenses",
    "depends",
    "why",
    "prohibits",
    "why-not",
    "suggests",
];

fn reject_shell_metacharacters(arg: &str) -> Result<(), ApiError> {
    if arg.is_empty() || arg.len() > 128 {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Command argument must be between 1 and 128 characters.",
        ));
    }
    if arg.contains("..") {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Command arguments may not contain path traversal ('..').",
        ));
    }
    let bad = arg.chars().any(|c| {
        matches!(
            c,
            ';' | '&'
                | '|'
                | '`'
                | '$'
                | '('
                | ')'
                | '<'
                | '>'
                | '\r'
                | '\n'
                | '\0'
                | '"'
                | '\''
                | '\\'
        )
    });
    if bad {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            format!("Disallowed shell character in argument '{arg}'."),
        ));
    }
    Ok(())
}

/// Validates freeform `php artisan <args>` tokens for the embedded terminal (zero shell).
/// Blocks mutating/destructive Artisan commands so UI confirmation gates remain enforced.
pub fn validate_terminal_artisan_args(raw_args: &[String]) -> Result<Vec<String>, ApiError> {
    if raw_args.is_empty() || raw_args.len() > 16 {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Provide between 1 and 16 Artisan arguments.",
        ));
    }
    let cmd_name = raw_args[0].trim().to_ascii_lowercase();
    if BLOCKED_TERMINAL_ARTISAN_COMMANDS.contains(&cmd_name.as_str()) {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            format!(
                "'artisan {cmd_name}' is blocked in the freeform terminal input. Use the confirmed button or External PowerShell."
            ),
        ));
    }
    let mut out = Vec::with_capacity(raw_args.len());
    for a in raw_args {
        let trimmed = a.trim();
        reject_shell_metacharacters(trimmed)?;
        if !trimmed.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '/' | '=' | '+' | '-')
        }) {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Disallowed character in Artisan argument '{trimmed}'."),
            ));
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

/// Validates `composer <args>` tokens for the embedded terminal (zero shell).
pub fn validate_terminal_composer_args(raw_args: &[String]) -> Result<Vec<String>, ApiError> {
    if raw_args.is_empty() || raw_args.len() > 16 {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Provide between 1 and 16 Composer arguments.",
        ));
    }
    let sub = raw_args[0].trim();
    let sub_lower = sub.to_ascii_lowercase();
    if !ALLOWED_TERMINAL_COMPOSER_SUBCOMMANDS
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(sub))
    {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            format!(
                "Composer subcommand '{sub}' is not in the embedded terminal allow-list. Use External PowerShell for unrestricted Composer commands."
            ),
        ));
    }
    let mut out = Vec::with_capacity(raw_args.len());
    for (idx, a) in raw_args.iter().enumerate() {
        let trimmed = a.trim();
        reject_shell_metacharacters(trimmed)?;
        if idx > 0
            && (trimmed.starts_with("--working-dir")
                || trimmed.eq_ignore_ascii_case("-d")
                || trimmed.eq_ignore_ascii_case("--script")
                || trimmed.to_ascii_lowercase().starts_with("--script="))
        {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Flag '{trimmed}' is not permitted in the embedded terminal."),
            ));
        }
        if !trimmed.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    ':' | '_'
                        | '.'
                        | '/'
                        | '='
                        | '@'
                        | '^'
                        | '~'
                        | ','
                        | '*'
                        | '+'
                        | '<'
                        | '>'
                        | '-'
                )
        }) {
            return Err(ApiError::new(
                ErrorCode::ValidationFailed,
                format!("Disallowed character in Composer argument '{trimmed}'."),
            ));
        }
        out.push(trimmed.to_string());
    }
    let _ = sub_lower;
    Ok(out)
}

/// Runs a validated `php artisan <args>` command directly without a shell inside `project_root`.
pub async fn run_project_terminal_artisan(
    php_exe: &Path,
    php_ini: Option<&Path>,
    project_root: &Path,
    raw_args: &[String],
    redactor: &SecretRedactor,
) -> Result<ArtisanExecutionResult, ApiError> {
    let validated = validate_terminal_artisan_args(raw_args)?;
    let artisan = project_root.join("artisan");
    if !artisan.is_file() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("No 'artisan' file found in {}.", project_root.display()),
        ));
    }
    let mut args = vec!["-n".to_string()];
    if let Some(ini) = php_ini
        && ini.is_file()
    {
        args.push("-c".into());
        args.push(clean_path_str(ini));
    }
    args.push(clean_path_str(&artisan));
    args.extend(validated.iter().cloned());
    args.push("--no-interaction".into());
    args.push("--no-ansi".into());

    let started = Instant::now();
    let env = build_artisan_env(php_exe, php_ini);
    let mut cmd = Command::new(clean_path_str(php_exe));
    cmd.args(&args)
        .current_dir(project_root)
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    let job = JobObject::new(true).ok();
    let child = cmd.spawn().map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to invoke PHP artisan.")
            .with_detail(e.to_string())
    })?;
    if let (Some(j), Some(pid)) = (job.as_ref(), child.id())
        && let Ok(ident) = capture_process_identity(pid)
    {
        let _ = j.assign_process(&ident);
    }
    let output = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .map_err(|_| ApiError::new(ErrorCode::InternalError, "Artisan command timed out (60s)."))?
        .map_err(|e| ApiError::new(ErrorCode::IoError, e.to_string()))?;
    drop(job);

    Ok(ArtisanExecutionResult {
        action: format!("artisan {}", validated.join(" ")),
        php_exe: clean_path_str(php_exe),
        project_root: clean_path_str(project_root),
        exit_code: output.status.code(),
        succeeded: output.status.success(),
        duration_ms: started.elapsed().as_millis() as u64,
        stdout_lines: String::from_utf8_lossy(&output.stdout)
            .lines()
            .take(MAX_LINES)
            .map(|l| redactor.redact(l))
            .collect(),
        stderr_lines: String::from_utf8_lossy(&output.stderr)
            .lines()
            .take(MAX_LINES)
            .map(|l| redactor.redact(l))
            .collect(),
    })
}

/// Runs a validated `composer <args>` command directly without a shell inside `project_root`.
pub async fn run_project_terminal_composer(
    ctx: &localdev_composer::ComposerExecutionContext,
    cfg: &localdev_composer::ComposerConfigSettings,
    project_root: &Path,
    raw_args: &[String],
    redactor: &SecretRedactor,
) -> Result<ArtisanExecutionResult, ApiError> {
    let validated = validate_terminal_composer_args(raw_args)?;
    let mut args = vec!["-n".to_string()];
    if let Some(ref ini) = ctx.php_ini
        && Path::new(ini).is_file()
    {
        args.push("-c".into());
        args.push(clean_path_str(Path::new(ini)));
    }
    args.push(clean_path_str(Path::new(&ctx.composer_phar)));
    args.extend(validated.iter().cloned());
    args.push("--no-interaction".into());
    args.push("--no-ansi".into());

    let started = Instant::now();
    let env = localdev_composer::build_composer_env(ctx, cfg);
    let mut cmd = Command::new(clean_path_str(Path::new(&ctx.php_exe)));
    cmd.args(&args)
        .current_dir(project_root)
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    let job = JobObject::new(true).ok();
    let child = cmd.spawn().map_err(|e| {
        ApiError::new(ErrorCode::IoError, "Failed to invoke Composer.").with_detail(e.to_string())
    })?;
    if let (Some(j), Some(pid)) = (job.as_ref(), child.id())
        && let Ok(ident) = capture_process_identity(pid)
    {
        let _ = j.assign_process(&ident);
    }
    let output = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output())
        .await
        .map_err(|_| {
            ApiError::new(
                ErrorCode::InternalError,
                "Composer command timed out (120s).",
            )
        })?
        .map_err(|e| ApiError::new(ErrorCode::IoError, e.to_string()))?;
    drop(job);

    Ok(ArtisanExecutionResult {
        action: format!("composer {}", validated.join(" ")),
        php_exe: ctx.php_exe.clone(),
        project_root: clean_path_str(project_root),
        exit_code: output.status.code(),
        succeeded: output.status.success(),
        duration_ms: started.elapsed().as_millis() as u64,
        stdout_lines: String::from_utf8_lossy(&output.stdout)
            .lines()
            .take(MAX_LINES)
            .map(|l| redactor.redact(l))
            .collect(),
        stderr_lines: String::from_utf8_lossy(&output.stderr)
            .lines()
            .take(MAX_LINES)
            .map(|l| redactor.redact(l))
            .collect(),
    })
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
        assert_eq!(args, vec!["-n", "-v"]);
        let mods = build_php_info_args(None, PhpInfoFlag::Modules);
        assert_eq!(mods, vec!["-n", "-m"]);
    }

    #[test]
    fn validates_terminal_artisan_and_composer_args_strictly() {
        assert!(validate_terminal_artisan_args(&["about".into()]).is_ok());
        assert!(validate_terminal_artisan_args(&["route:list".into(), "--compact".into()]).is_ok());
        assert!(validate_terminal_artisan_args(&["migrate:fresh".into()]).is_err());
        assert!(validate_terminal_artisan_args(&["about;calc".into()]).is_err());
        assert!(validate_terminal_artisan_args(&["about".into(), "../etc".into()]).is_err());

        assert!(validate_terminal_composer_args(&["--version".into()]).is_ok());
        assert!(
            validate_terminal_composer_args(&["show".into(), "laravel/framework".into()]).is_ok()
        );
        assert!(validate_terminal_composer_args(&["exec".into(), "cmd".into()]).is_err());
        assert!(
            validate_terminal_composer_args(&["install".into(), "--working-dir=C:/".into()])
                .is_err()
        );
        assert!(
            validate_terminal_composer_args(&["require".into(), "a/b&&whoami".into()]).is_err()
        );
    }
}
