use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use localdev_core::SecretRedactor;
use localdev_core::paths::{
    is_protected_system_path, is_reparse_point, resolve_candidate_path,
    validate_new_project_dir_in_data_root,
};
use localdev_process::is_sensitive_env_key;
use localdev_win::{CREATE_NO_WINDOW, JobObject, capture_process_identity};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::detect::strip_verbatim_path;
use crate::error::ComposerError;
use crate::model::{
    ComposerAction, ComposerConfigSettings, ComposerExecutionContext, ComposerExecutionResult,
};

const MAX_OUTPUT_LINES: usize = 500;
const MAX_LINE_BYTES: usize = 4096;
pub const ALLOWED_STABILITIES: &[&str] = &["stable", "RC", "beta", "alpha", "dev"];

/// Validates Composer stability allow-list (`stable`, `RC`, `beta`, `alpha`, `dev`).
pub fn validate_stability(stability: &str) -> Result<String, ComposerError> {
    let trimmed = stability.trim();
    if trimmed.is_empty() {
        return Err(ComposerError::Validation(
            "Stability value cannot be empty.".into(),
        ));
    }
    if trimmed.eq_ignore_ascii_case("rc") {
        return Ok("RC".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if ALLOWED_STABILITIES.contains(&lower.as_str()) {
        Ok(lower)
    } else {
        Err(ComposerError::Validation(format!(
            "Unsupported stability '{stability}'. Allowed: stable, RC, beta, alpha, dev."
        )))
    }
}

/// Strictly validates a standalone version constraint passed to `composer create-project`.
pub fn validate_version_constraint(version: &str) -> Result<String, ComposerError> {
    let trimmed = version.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || trimmed.starts_with('-')
        || !trimmed.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(
                    ch,
                    '.' | '-' | '^' | '~' | '*' | '<' | '>' | '=' | '|' | ','
                )
        })
    {
        return Err(ComposerError::Validation(format!(
            "Invalid version constraint: '{version}'."
        )));
    }
    Ok(trimmed.to_string())
}

/// Validates a target directory for `composer create-project`:
/// - Must be an absolute path without `..` traversal or null bytes
/// - Must not be a drive root or protected OS directory (`Windows`, `Program Files`, `ProgramData`)
/// - When `data_root` is provided, **must** reside strictly inside `<DataRoot>\projects\`
///   (permitting nested project dirs like `<DataRoot>\projects\team\app`), while rejecting
///   the Data Root itself, `projects` root itself, all internal LocalDev dirs (`data`, `config`,
///   `backups`, `logs`, `cache`, `runtimes`, `www`), and `%LOCALAPPDATA%\LocalDevStudio`
/// - Rejects symlinks and Windows reparse points (junctions) escaping the boundary
/// - If it already exists, it must be a **strictly empty** directory (never overwrites files!)
pub fn validate_create_project_target(
    target: &Path,
    data_root: Option<&Path>,
) -> Result<PathBuf, ComposerError> {
    if let Some(root) = data_root {
        return validate_new_project_dir_in_data_root(target, root)
            .map_err(|e| ComposerError::UnsafeProjectDir(e.to_string()));
    }

    let resolved = resolve_candidate_path(target)
        .map_err(|e| ComposerError::UnsafeProjectDir(e.to_string()))?;
    if is_protected_system_path(&resolved) {
        return Err(ComposerError::UnsafeProjectDir(format!(
            "Refused to create project inside protected system directory: {}",
            target.display()
        )));
    }
    if target.symlink_metadata().is_ok() {
        if is_reparse_point(target).map_err(|e| ComposerError::UnsafeProjectDir(e.to_string()))? {
            return Err(ComposerError::UnsafeProjectDir(format!(
                "Refused to create project at symlink or reparse point: {}",
                target.display()
            )));
        }
        if !target.is_dir() {
            return Err(ComposerError::UnsafeProjectDir(format!(
                "Target path exists and is not a directory: {}",
                target.display()
            )));
        }
        let mut entries = std::fs::read_dir(target).map_err(|source| ComposerError::Io {
            path: target.display().to_string(),
            source,
        })?;
        if entries.next().is_some() {
            return Err(ComposerError::UnsafeProjectDir(format!(
                "Refused to run create-project in non-empty directory (existing files are never overwritten): {}",
                target.display()
            )));
        }
    }

    Ok(resolved)
}

/// Strictly validates a Composer package specification (`vendor/package` or `vendor/package:^1.0`).
/// Rejects flag injection (leading `-`), shell metacharacters, whitespace, and null bytes.
pub fn validate_package_spec(spec: &str) -> Result<String, ComposerError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.len() > 160 || trimmed.starts_with('-') {
        return Err(ComposerError::Validation(format!(
            "Invalid Composer package specifier: '{spec}'."
        )));
    }
    let (pkg_name, constraint) = match trimmed.split_once(':') {
        Some((n, c)) => (n, Some(c)),
        None => (trimmed, None),
    };

    let mut parts = pkg_name.split('/');
    let vendor = parts.next().unwrap_or("");
    let pkg = parts.next().unwrap_or("");
    if parts.next().is_some()
        || vendor.is_empty()
        || pkg.is_empty()
        || !vendor
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'))
        || !pkg
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'))
    {
        return Err(ComposerError::Validation(format!(
            "Package name must be lowercase 'vendor/package': '{pkg_name}'."
        )));
    }

    if let Some(c) = constraint
        && (c.is_empty()
            || !c.chars().all(|ch| {
                ch.is_ascii_alphanumeric()
                    || matches!(
                        ch,
                        '.' | '-' | '^' | '~' | '*' | '<' | '>' | '=' | '|' | ','
                    )
            }))
    {
        return Err(ComposerError::Validation(format!(
            "Invalid version constraint in '{spec}'."
        )));
    }

    Ok(trimmed.to_string())
}

/// Refuses arbitrary system directories and requires `composer.json` for project actions.
pub fn validate_project_dir(
    dir: &Path,
    require_composer_json: bool,
) -> Result<PathBuf, ComposerError> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(ComposerError::UnsafeProjectDir(format!(
            "Project directory must be an existing absolute directory: {}",
            dir.display()
        )));
    }
    let canonical = dir.canonicalize().map_err(|source| ComposerError::Io {
        path: dir.display().to_string(),
        source,
    })?;
    let lower = canonical
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .unwrap_or(&canonical.to_string_lossy())
        .to_ascii_lowercase();

    // Block Windows drive roots (e.g. `c:\`) and protected OS directories.
    if lower.len() <= 3
        || lower.starts_with(r"c:\windows")
        || lower.starts_with(r"c:\program files")
        || lower.starts_with(r"c:\programdata")
    {
        return Err(ComposerError::UnsafeProjectDir(format!(
            "Refused to run Composer inside protected system directory: {}",
            dir.display()
        )));
    }

    if require_composer_json && !canonical.join("composer.json").is_file() {
        return Err(ComposerError::Validation(format!(
            "No composer.json found in {}.",
            dir.display()
        )));
    }
    Ok(canonical)
}

/// Converts a typed `ComposerAction` into a validated argument vector (zero shell!).
pub fn build_composer_args(
    ctx: &ComposerExecutionContext,
    action: &ComposerAction,
) -> Result<(String, Vec<String>), ComposerError> {
    build_composer_args_with_root(ctx, action, None)
}

/// Same as `build_composer_args`, enforcing `<data_root>\projects\` boundary when `data_root` is given.
pub fn build_composer_args_with_root(
    ctx: &ComposerExecutionContext,
    action: &ComposerAction,
    data_root: Option<&Path>,
) -> Result<(String, Vec<String>), ComposerError> {
    let mut args = Vec::new();
    if let Some(ref ini) = ctx.php_ini
        && Path::new(ini).is_file()
    {
        // Always pass `-n` before `-c <ini>` so Windows registry, C:\Windows\php.ini,
        // and PHP_INI_SCAN_DIR (e.g. from XAMPP/Laragon/Herd) are never loaded.
        args.push("-n".into());
        args.push("-c".into());
        args.push(strip_verbatim_path(Path::new(ini)).display().to_string());
    }
    args.push(
        strip_verbatim_path(Path::new(&ctx.composer_phar))
            .display()
            .to_string(),
    );

    let label = match action {
        ComposerAction::Version => {
            args.push("--version".into());
            "version"
        }
        ComposerAction::Diagnose => {
            args.push("diagnose".into());
            "diagnose"
        }
        ComposerAction::Validate => {
            args.push("validate".into());
            "validate"
        }
        ComposerAction::Install {
            no_dev,
            prefer_dist,
        } => {
            args.push("install".into());
            if *no_dev {
                args.push("--no-dev".into());
            }
            if *prefer_dist {
                args.push("--prefer-dist".into());
            }
            "install"
        }
        ComposerAction::Update { dry_run } => {
            args.push("update".into());
            if *dry_run {
                args.push("--dry-run".into());
            }
            "update"
        }
        ComposerAction::Require { package, dev } => {
            let pkg = validate_package_spec(package)?;
            args.push("require".into());
            if *dev {
                args.push("--dev".into());
            }
            args.push(pkg);
            "require"
        }
        ComposerAction::Remove { package, dev } => {
            let pkg = validate_package_spec(package)?;
            args.push("remove".into());
            if *dev {
                args.push("--dev".into());
            }
            args.push(pkg);
            "remove"
        }
        ComposerAction::CreateProject {
            package,
            target_dir,
            version,
            stability,
            prefer_dist,
        } => {
            let pkg = validate_package_spec(package)?;
            if version.is_some() && pkg.contains(':') {
                return Err(ComposerError::Validation(
                    "Do not include a version suffix in package when a separate version constraint is provided."
                        .into(),
                ));
            }
            let validated_target =
                validate_create_project_target(Path::new(target_dir), data_root)?;
            args.push("create-project".into());
            if *prefer_dist {
                args.push("--prefer-dist".into());
            }
            if let Some(stab) = stability
                && !stab.trim().is_empty()
            {
                let norm = validate_stability(stab)?;
                args.push(format!("--stability={norm}"));
            }
            args.push(pkg);
            args.push(validated_target.display().to_string());
            if let Some(ver) = version
                && !ver.trim().is_empty()
            {
                args.push(validate_version_constraint(ver)?);
            }
            "create-project"
        }
        ComposerAction::DumpAutoload { optimize } => {
            args.push("dump-autoload".into());
            if *optimize {
                args.push("--optimize".into());
            }
            "dump-autoload"
        }
        ComposerAction::ClearCache => {
            args.push("clear-cache".into());
            "clear-cache"
        }
    };

    args.push("--no-interaction".into());
    args.push("--no-ansi".into());
    Ok((label.to_string(), args))
}

/// Minimal Windows environment variables allowed into isolated Composer child processes.
/// Ambient secrets, credentials, conflicting `PHPRC`, and unrelated `PATH` entries are excluded.
pub const ALLOWED_AMBIENT_WINDOWS_ENV: &[&str] = &[
    "SystemRoot",
    "WINDIR",
    "SystemDrive",
    "TEMP",
    "TMP",
    "LOCALAPPDATA",
    "APPDATA",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "PATHEXT",
    "COMSPEC",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
];

/// Builds a strictly allow-listed environment map for Composer, paired with `Command::env_clear()`.
pub fn build_composer_env(
    ctx: &ComposerExecutionContext,
    cfg: &ComposerConfigSettings,
) -> BTreeMap<String, String> {
    let ambient: BTreeMap<String, String> = ALLOWED_AMBIENT_WINDOWS_ENV
        .iter()
        .filter_map(|&key| std::env::var(key).ok().map(|val| (key.to_string(), val)))
        .collect();
    build_composer_env_with_ambient(ctx, cfg, &ambient)
}

/// Pure testable allow-list environment builder (strips everything outside `ALLOWED_AMBIENT_WINDOWS_ENV`).
pub fn build_composer_env_with_ambient(
    ctx: &ComposerExecutionContext,
    cfg: &ComposerConfigSettings,
    ambient: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();

    for &allowed in ALLOWED_AMBIENT_WINDOWS_ENV {
        if let Some((_, val)) = ambient
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(allowed))
            && !val.is_empty()
        {
            env.insert(allowed.to_string(), val.clone());
        }
    }

    // Build minimal controlled PATH containing only the selected PHP directory and Windows core dirs.
    // Global Windows PATH is never read or modified.
    let sys_root = env
        .get("SystemRoot")
        .cloned()
        .unwrap_or_else(|| r"C:\Windows".into());
    let php_dir = strip_verbatim_path(Path::new(&ctx.php_exe))
        .parent()
        .map(|p| p.display().to_string());
    let mut path_parts = Vec::new();
    if let Some(dir) = php_dir
        && !dir.is_empty()
    {
        path_parts.push(dir);
    }
    path_parts.push(format!(r"{sys_root}\System32"));
    path_parts.push(sys_root.clone());
    path_parts.push(format!(r"{sys_root}\System32\Wbem"));
    env.insert("PATH".into(), path_parts.join(";"));

    // Explicitly omit PHPRC, PHP_INI_SCAN_DIR, and COMPOSER so ambient system configs
    // can never override `-n -c <managed_php_ini>`.
    env.insert("COMPOSER_HOME".into(), ctx.composer_home.clone());
    env.insert("COMPOSER_CACHE_DIR".into(), ctx.composer_cache_dir.clone());
    env.insert("COMPOSER_DISABLE_XDEBUG_WARN".into(), "1".into());
    env.insert("COMPOSER_NO_INTERACTION".into(), "1".into());
    env.insert("COMPOSER_ALLOW_SUPERUSER".into(), "0".into());
    env.insert(
        "COMPOSER_PROCESS_TIMEOUT".into(),
        cfg.process_timeout_secs.to_string(),
    );
    if let Some(ref p) = cfg.http_proxy
        && !p.trim().is_empty()
    {
        env.insert("HTTP_PROXY".into(), p.trim().to_string());
    }
    if let Some(ref p) = cfg.https_proxy
        && !p.trim().is_empty()
    {
        env.insert("HTTPS_PROXY".into(), p.trim().to_string());
    }
    env
}

fn push_bounded(buf: &mut Vec<String>, line: String, redactor: &SecretRedactor) {
    if buf.len() >= MAX_OUTPUT_LINES {
        return;
    }
    let mut scrubbed = redactor.redact(&line);
    if scrubbed.len() > MAX_LINE_BYTES {
        let mut end = MAX_LINE_BYTES;
        while !scrubbed.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        scrubbed.truncate(end);
        scrubbed.push_str("…[truncated]");
    }
    buf.push(scrubbed);
}

/// Executes a validated `ComposerAction` directly via the explicitly selected PHP binary.
/// Never invokes a shell, never relies on ambient `PATH`, enforces timeouts, cancellation,
/// secret redaction, and bounded output capture.
pub async fn run_composer_action(
    ctx: &ComposerExecutionContext,
    cfg: &ComposerConfigSettings,
    action: &ComposerAction,
    working_dir: Option<&Path>,
    timeout: Duration,
    redactor: &SecretRedactor,
    cancel: &CancellationToken,
) -> Result<ComposerExecutionResult, ComposerError> {
    run_composer_action_with_root(
        ctx,
        cfg,
        action,
        working_dir,
        None,
        timeout,
        redactor,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn run_composer_action_with_root(
    ctx: &ComposerExecutionContext,
    cfg: &ComposerConfigSettings,
    action: &ComposerAction,
    working_dir: Option<&Path>,
    data_root: Option<&Path>,
    timeout: Duration,
    redactor: &SecretRedactor,
    cancel: &CancellationToken,
) -> Result<ComposerExecutionResult, ComposerError> {
    let validated_wd = if let ComposerAction::CreateProject { target_dir, .. } = action {
        let _ = validate_create_project_target(Path::new(target_dir), data_root)?;
        None
    } else if action.requires_project_dir() {
        let dir = working_dir.ok_or_else(|| {
            ComposerError::Validation(
                "An explicit project directory containing composer.json is required.".into(),
            )
        })?;
        Some(validate_project_dir(dir, true)?)
    } else if let Some(dir) = working_dir {
        Some(validate_project_dir(dir, false)?)
    } else {
        None
    };

    let (action_label, args) = build_composer_args_with_root(ctx, action, data_root)?;
    let env = build_composer_env(ctx, cfg);
    for (k, v) in &env {
        if is_sensitive_env_key(k) {
            redactor.register_secret(v);
        }
    }

    let start = Instant::now();
    let mut cmd = Command::new(strip_verbatim_path(Path::new(&ctx.php_exe)));
    cmd.args(&args)
        .env_clear()
        .envs(&env)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(ref wd) = validated_wd {
        cmd.current_dir(strip_verbatim_path(wd));
    }

    // Wrap the spawned process tree in a KILL_ON_JOB_CLOSE Job Object so timeouts,
    // cancellation, or unexpected host termination clean up PHP AND any Composer script
    // grandchildren without ever affecting unrelated processes.
    let job = JobObject::new(true).ok();

    let mut child = cmd.spawn().map_err(|source| ComposerError::Io {
        path: ctx.php_exe.clone(),
        source,
    })?;

    if let (Some(job_ref), Some(pid)) = (job.as_ref(), child.id())
        && matches!(child.try_wait(), Ok(None))
        && let Ok(identity) = capture_process_identity(pid)
        && let Err(e) = job_ref.assign_process(&identity)
    {
        tracing::warn!(pid, error = %e, "Failed to assign Composer child to Job Object");
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let red_out = redactor.clone();
    let red_err = redactor.clone();

    let out_task = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(pipe) = stdout_pipe {
            let mut reader = BufReader::new(pipe).lines();
            while let Ok(Some(l)) = reader.next_line().await {
                push_bounded(&mut lines, l, &red_out);
            }
        }
        lines
    });
    let err_task = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(pipe) = stderr_pipe {
            let mut reader = BufReader::new(pipe).lines();
            while let Ok(Some(l)) = reader.next_line().await {
                push_bounded(&mut lines, l, &red_err);
            }
        }
        lines
    });

    let status = tokio::select! {
        res = tokio::time::timeout(timeout, child.wait()) => {
            match res {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    return Err(ComposerError::ExecutionFailed(format!("Wait error: {e}")));
                }
                Err(_) => {
                    if let Some(ref job_ref) = job {
                        let _ = job_ref.terminate(1);
                    }
                    let _ = child.start_kill();
                    let _ = child.wait().await;
                    drop(job);
                    return Err(ComposerError::Timeout(timeout.as_millis() as u64));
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
            return Err(ComposerError::Cancelled);
        }
    };
    drop(job);

    let stdout_lines = out_task.await.unwrap_or_default();
    let stderr_lines = err_task.await.unwrap_or_default();
    let duration_ms = start.elapsed().as_millis() as u64;

    Ok(ComposerExecutionResult {
        action: action_label,
        php_exe: ctx.php_exe.clone(),
        php_version: ctx.php_version.clone(),
        composer_phar: ctx.composer_phar.clone(),
        working_dir: validated_wd.map(|p| p.display().to_string()),
        exit_code: status.code(),
        succeeded: status.success(),
        duration_ms,
        stdout_lines,
        stderr_lines,
        modified_project: action.is_project_modifying(),
    })
}

/// Compares numeric semantic versions (`2.8.12` vs `2.10.3`) to detect update availability.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.trim()
            .trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .filter_map(|n| n.parse::<u32>().ok())
            .collect()
    };
    let c = parse(current);
    let n = parse(candidate);
    if c.is_empty() || n.is_empty() {
        return false;
    }
    for i in 0..c.len().max(n.len()) {
        let a = *c.get(i).unwrap_or(&0);
        let b = *n.get(i).unwrap_or(&0);
        if b != a {
            return b > a;
        }
    }
    false
}
