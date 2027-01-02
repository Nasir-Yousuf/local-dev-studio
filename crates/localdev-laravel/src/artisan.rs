use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use localdev_composer::ALLOWED_AMBIENT_WINDOWS_ENV;
use localdev_core::SecretRedactor;
use localdev_core::paths::is_reparse_point;
use localdev_win::{CREATE_NO_WINDOW, JobObject, capture_process_identity};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::discover::discover_laravel_project;
use crate::env_file::preview_env_updates;
use crate::error::LaravelError;
use crate::model::{EnvDiffPreview, EnvEdit};

const MAX_OUTPUT_LINES: usize = 500;
const MAX_LINE_BYTES: usize = 4096;

/// Strictly allow-listed Artisan commands. Zero unrestricted custom commands or shell strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ArtisanAction {
    About,
    RouteList {
        #[serde(default)]
        json: bool,
    },
    MigrateStatus,
    /// Requires explicit confirmation (`confirmed: true`) because it runs database migrations.
    Migrate {
        #[serde(default)]
        confirmed: bool,
    },
    /// Destructive: drops all tables and re-runs all migrations. Auto-snapshots DB first by default.
    MigrateFresh {
        #[serde(default)]
        confirmed: bool,
    },
    /// Destructive: drops all tables, views, and types. Auto-snapshots DB first by default.
    DbWipe {
        #[serde(default)]
        confirmed: bool,
    },
    /// Destructive: rolls back and re-runs all migrations. Auto-snapshots DB first by default.
    MigrateRefresh {
        #[serde(default)]
        confirmed: bool,
    },
    /// Destructive: rolls back all migrations. Auto-snapshots DB first by default.
    MigrateReset {
        #[serde(default)]
        confirmed: bool,
    },
    ConfigClear,
    CacheClear,
    RouteClear,
    ViewClear,
    OptimizeClear,
    /// Runs scheduled tasks once (`artisan schedule:run`).
    ScheduleRun,
    /// Requires explicit confirmation (`confirmed: true`) because it writes `APP_KEY` in `.env`.
    KeyGenerate {
        #[serde(default)]
        confirmed: bool,
    },
    /// Mandatory explicit confirmation (`confirmed: true`) because it mutates database rows.
    DbSeed {
        #[serde(default)]
        confirmed: bool,
    },
}

impl ArtisanAction {
    pub fn label(&self) -> &'static str {
        match self {
            ArtisanAction::About => "about",
            ArtisanAction::RouteList { .. } => "route:list",
            ArtisanAction::MigrateStatus => "migrate:status",
            ArtisanAction::Migrate { .. } => "migrate",
            ArtisanAction::MigrateFresh { .. } => "migrate:fresh",
            ArtisanAction::DbWipe { .. } => "db:wipe",
            ArtisanAction::MigrateRefresh { .. } => "migrate:refresh",
            ArtisanAction::MigrateReset { .. } => "migrate:reset",
            ArtisanAction::ConfigClear => "config:clear",
            ArtisanAction::CacheClear => "cache:clear",
            ArtisanAction::RouteClear => "route:clear",
            ArtisanAction::ViewClear => "view:clear",
            ArtisanAction::OptimizeClear => "optimize:clear",
            ArtisanAction::ScheduleRun => "schedule:run",
            ArtisanAction::KeyGenerate { .. } => "key:generate",
            ArtisanAction::DbSeed { .. } => "db:seed",
        }
    }

    pub fn is_destructive_db_action(&self) -> bool {
        matches!(
            self,
            ArtisanAction::MigrateFresh { .. }
                | ArtisanAction::DbWipe { .. }
                | ArtisanAction::MigrateRefresh { .. }
                | ArtisanAction::MigrateReset { .. }
        )
    }

    pub fn requires_confirmation(&self) -> bool {
        matches!(
            self,
            ArtisanAction::KeyGenerate { .. }
                | ArtisanAction::DbSeed { .. }
                | ArtisanAction::Migrate { .. }
                | ArtisanAction::MigrateFresh { .. }
                | ArtisanAction::DbWipe { .. }
                | ArtisanAction::MigrateRefresh { .. }
                | ArtisanAction::MigrateReset { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtisanExecutionResult {
    pub action: String,
    pub php_exe: String,
    pub project_root: String,
    pub exit_code: Option<i32>,
    pub succeeded: bool,
    pub duration_ms: u64,
    pub stdout_lines: Vec<String>,
    pub stderr_lines: Vec<String>,
}

fn strip_verbatim(p: &Path) -> &Path {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        // SAFETY-free safe copy via caller PathBuf when needed; helper used on str below.
        let _ = rest;
    }
    p
}

fn clean_path_str(p: &Path) -> String {
    let raw = p.display().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

/// Validates a typed `ArtisanAction` and builds a shell-free argument vector.
pub fn build_artisan_args(
    php_ini: Option<&Path>,
    artisan_path: &Path,
    action: &ArtisanAction,
) -> Result<Vec<String>, LaravelError> {
    let mut args = Vec::new();
    // Always pass `-n` before `-c <ini>` so Windows registry, C:\Windows\php.ini,
    // and PHP_INI_SCAN_DIR are never loaded.
    args.push("-n".into());
    if let Some(ini) = php_ini
        && ini.is_file()
    {
        args.push("-c".into());
        args.push(clean_path_str(ini));
    }
    args.push(clean_path_str(artisan_path));

    match action {
        ArtisanAction::About => args.push("about".into()),
        ArtisanAction::RouteList { json } => {
            args.push("route:list".into());
            if *json {
                args.push("--json".into());
            }
        }
        ArtisanAction::MigrateStatus => args.push("migrate:status".into()),
        ArtisanAction::Migrate { confirmed } => {
            if !*confirmed {
                return Err(LaravelError::Validation(
                    "Explicit confirmation is required before running 'artisan migrate'.".into(),
                ));
            }
            args.push("migrate".into());
            args.push("--force".into());
        }
        ArtisanAction::MigrateFresh { confirmed } => {
            if !*confirmed {
                return Err(LaravelError::Validation(
                    "Explicit confirmation is required before running 'artisan migrate:fresh' (drops all tables).".into(),
                ));
            }
            args.push("migrate:fresh".into());
            args.push("--force".into());
        }
        ArtisanAction::DbWipe { confirmed } => {
            if !*confirmed {
                return Err(LaravelError::Validation(
                    "Explicit confirmation is required before running 'artisan db:wipe' (drops all tables).".into(),
                ));
            }
            args.push("db:wipe".into());
            args.push("--force".into());
        }
        ArtisanAction::MigrateRefresh { confirmed } => {
            if !*confirmed {
                return Err(LaravelError::Validation(
                    "Explicit confirmation is required before running 'artisan migrate:refresh'."
                        .into(),
                ));
            }
            args.push("migrate:refresh".into());
            args.push("--force".into());
        }
        ArtisanAction::MigrateReset { confirmed } => {
            if !*confirmed {
                return Err(LaravelError::Validation(
                    "Explicit confirmation is required before running 'artisan migrate:reset'."
                        .into(),
                ));
            }
            args.push("migrate:reset".into());
            args.push("--force".into());
        }
        ArtisanAction::ConfigClear => args.push("config:clear".into()),
        ArtisanAction::CacheClear => args.push("cache:clear".into()),
        ArtisanAction::RouteClear => args.push("route:clear".into()),
        ArtisanAction::ViewClear => args.push("view:clear".into()),
        ArtisanAction::OptimizeClear => args.push("optimize:clear".into()),
        ArtisanAction::ScheduleRun => args.push("schedule:run".into()),
        ArtisanAction::KeyGenerate { confirmed } => {
            if !*confirmed {
                return Err(LaravelError::Validation(
                    "Explicit confirmation is required before running 'artisan key:generate' (modifies APP_KEY in .env)."
                        .into(),
                ));
            }
            args.push("key:generate".into());
        }
        ArtisanAction::DbSeed { confirmed } => {
            if !*confirmed {
                return Err(LaravelError::Validation(
                    "Mandatory explicit confirmation is required before running 'artisan db:seed' (mutates database records)."
                        .into(),
                ));
            }
            args.push("db:seed".into());
            args.push("--force".into());
        }
    }

    args.push("--no-interaction".into());
    args.push("--no-ansi".into());
    let _ = strip_verbatim;
    Ok(args)
}

/// Builds a strictly allow-listed environment map matching M0.3 Composer isolation,
/// setting `PHPRC` to the managed `php.ini` directory and clearing `PHP_INI_SCAN_DIR`
/// so child PHP workers (e.g. `php -S` spawned by `php artisan serve`) load the managed INI.
pub fn build_artisan_env(php_exe: &Path, php_ini: Option<&Path>) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for &allowed in ALLOWED_AMBIENT_WINDOWS_ENV {
        if let Ok(val) = std::env::var(allowed)
            && !val.is_empty()
        {
            env.insert(allowed.to_string(), val);
        }
    }
    let sys_root = env
        .get("SystemRoot")
        .cloned()
        .unwrap_or_else(|| r"C:\Windows".into());
    let mut parts = Vec::new();
    if let Some(dir) = php_exe.parent() {
        parts.push(clean_path_str(dir));
    }
    parts.push(format!(r"{sys_root}\System32"));
    parts.push(sys_root.clone());
    parts.push(format!(r"{sys_root}\System32\Wbem"));
    env.insert("PATH".into(), parts.join(";"));
    if let Some(ini_dir) = php_ini.and_then(|ini| ini.parent()) {
        env.insert("PHPRC".into(), clean_path_str(ini_dir));
        env.insert("PHP_INI_SCAN_DIR".into(), String::new());
    }
    env
}

/// Returns a redacted `.env` preview showing that `APP_KEY` will be updated by `key:generate`.
pub fn preview_key_generate_env_diff(project_root: &Path) -> Result<EnvDiffPreview, LaravelError> {
    preview_env_updates(
        project_root,
        &[EnvEdit {
            key: "APP_KEY".into(),
            value: "base64:placeholder-generated-by-artisan".into(),
            remove: false,
        }],
    )
}

fn push_bounded(buf: &mut Vec<String>, line: String, redactor: &SecretRedactor) {
    if buf.len() >= MAX_OUTPUT_LINES {
        return;
    }
    let mut scrubbed = redactor.redact(&line);
    if scrubbed.len() > MAX_LINE_BYTES {
        let mut cut = MAX_LINE_BYTES;
        while !scrubbed.is_char_boundary(cut) && cut > 0 {
            cut -= 1;
        }
        scrubbed.truncate(cut);
        scrubbed.push_str("…[truncated]");
    }
    buf.push(scrubbed);
}

/// Executes a curated `ArtisanAction` directly via the selected PHP binary (zero shell),
/// enforcing project validation, `env_clear()`, Job Object process-tree cleanup, timeouts,
/// cooperative cancellation, and secret redaction.
#[allow(clippy::too_many_arguments)]
pub async fn run_artisan_action(
    php_exe: &Path,
    php_ini: Option<&Path>,
    project_root: &Path,
    data_root: Option<&Path>,
    action: &ArtisanAction,
    timeout: Duration,
    redactor: &SecretRedactor,
    cancel: &CancellationToken,
) -> Result<ArtisanExecutionResult, LaravelError> {
    if !php_exe.is_file() {
        return Err(LaravelError::NotFound(format!(
            "Selected PHP executable not found: {}",
            php_exe.display()
        )));
    }
    let discovery = discover_laravel_project(project_root, data_root)?;
    if !discovery.has_artisan || !discovery.artisan_signature_valid {
        return Err(LaravelError::InvalidProject(format!(
            "No valid Laravel 'artisan' file found in {}.",
            project_root.display()
        )));
    }
    let artisan_path = Path::new(&discovery.root_path).join("artisan");
    if is_reparse_point(&artisan_path).map_err(|e| LaravelError::UnsafePath(e.to_string()))? {
        return Err(LaravelError::UnsafePath(
            "Refused to execute symlink or reparse-point artisan file.".into(),
        ));
    }

    let args = build_artisan_args(php_ini, &artisan_path, action)?;
    let env = build_artisan_env(php_exe, php_ini);

    let start = Instant::now();
    let mut cmd = Command::new(clean_path_str(php_exe));
    cmd.args(&args)
        .current_dir(&discovery.root_path)
        .env_clear()
        .envs(&env)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let job = JobObject::new(true).ok();
    let mut child = cmd.spawn().map_err(|source| LaravelError::Io {
        path: php_exe.display().to_string(),
        source,
    })?;

    if let (Some(job_ref), Some(pid)) = (job.as_ref(), child.id())
        && matches!(child.try_wait(), Ok(None))
        && let Ok(identity) = capture_process_identity(pid)
        && let Err(e) = job_ref.assign_process(&identity)
    {
        tracing::warn!(pid, error = %e, "Failed to assign Artisan child to Job Object");
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let r_out = redactor.clone();
    let r_err = redactor.clone();

    let out_task = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(pipe) = stdout_pipe {
            let mut reader = BufReader::new(pipe).lines();
            while let Ok(Some(l)) = reader.next_line().await {
                push_bounded(&mut lines, l, &r_out);
            }
        }
        lines
    });
    let err_task = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(pipe) = stderr_pipe {
            let mut reader = BufReader::new(pipe).lines();
            while let Ok(Some(l)) = reader.next_line().await {
                push_bounded(&mut lines, l, &r_err);
            }
        }
        lines
    });

    let status = tokio::select! {
        res = tokio::time::timeout(timeout, child.wait()) => {
            match res {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    return Err(LaravelError::Validation(format!("Artisan wait error: {e}")));
                }
                Err(_) => {
                    if let Some(ref job_ref) = job {
                        let _ = job_ref.terminate(1);
                    }
                    let _ = child.start_kill();
                    let _ = child.wait().await;
                    drop(job);
                    return Err(LaravelError::Validation(format!(
                        "Artisan '{}' timed out after {} ms.",
                        action.label(),
                        timeout.as_millis()
                    )));
                }
            }
        }
        _ = cancel.cancelled() => {
            if let Some(ref job_ref) = job {
                let _ = job_ref.terminate(1);
            }
            let _ = child.start_kill();
            let _ = child.wait().await;
            drop(job);
            return Err(LaravelError::Validation(format!(
                "Artisan '{}' cancelled.",
                action.label()
            )));
        }
    };
    drop(job);

    Ok(ArtisanExecutionResult {
        action: action.label().into(),
        php_exe: clean_path_str(php_exe),
        project_root: discovery.root_path,
        exit_code: status.code(),
        succeeded: status.success(),
        duration_ms: start.elapsed().as_millis() as u64,
        stdout_lines: out_task.await.unwrap_or_default(),
        stderr_lines: err_task.await.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_artisan_env_sets_phprc_and_clears_scan_dir_when_ini_provided() {
        let php_exe = Path::new(r"\\?\C:\LocalDev\runtimes\php\8.4\php.exe");
        let php_ini = Path::new(r"\\?\C:\LocalDev\config\php\8.4\php.ini");
        let env = build_artisan_env(php_exe, Some(php_ini));
        assert_eq!(
            env.get("PHPRC").map(String::as_str),
            Some(r"C:\LocalDev\config\php\8.4")
        );
        assert_eq!(env.get("PHP_INI_SCAN_DIR").map(String::as_str), Some(""));
        assert!(
            env.get("PATH")
                .is_some_and(|p| p.starts_with(r"C:\LocalDev\runtimes\php\8.4;"))
        );

        let env_no_ini = build_artisan_env(php_exe, None);
        assert!(!env_no_ini.contains_key("PHPRC"));
        assert!(!env_no_ini.contains_key("PHP_INI_SCAN_DIR"));
    }
}
