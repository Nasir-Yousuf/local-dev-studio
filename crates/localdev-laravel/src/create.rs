use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use localdev_composer::{
    ComposerAction, ComposerConfigSettings, ComposerExecutionContext, ComposerExecutionResult,
    build_execution_context, read_managed_composer_config, run_composer_action_with_root,
    validate_create_project_target, validate_stability, validate_version_constraint,
};
use localdev_core::paths::normalize_path_key;
use localdev_core::{MetadataDb, ProjectDbRow, ProjectServeMode, SecretRedactor, StoragePaths};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::discover::discover_laravel_project;
use crate::error::LaravelError;
use crate::model::ProjectDiscoveryReport;

const RESERVED_WIN_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateLaravelProjectRequest {
    pub id: Option<String>,
    pub name: String,
    pub folder_name: String,
    pub parent_dir: Option<String>,
    pub laravel_version: Option<String>,
    pub stability: Option<String>,
    pub php_runtime_id: String,
    pub composer_runtime_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateLaravelProjectResult {
    pub project: ProjectDbRow,
    pub discovery: ProjectDiscoveryReport,
    pub composer: ComposerExecutionResult,
}

/// Validates a single folder name segment for a new Laravel project directory.
pub fn validate_project_folder_name(raw: &str) -> Result<String, LaravelError> {
    if raw.is_empty()
        || raw.len() > 80
        || raw != raw.trim()
        || raw.ends_with('.')
        || raw.ends_with(' ')
        || raw.contains('/')
        || raw.contains('\\')
        || raw.contains(':')
        || raw.contains('\0')
        || raw.contains('\r')
        || raw.contains('\n')
    {
        return Err(LaravelError::Validation(format!(
            "Invalid project folder name '{raw}'."
        )));
    }
    let trimmed = raw;
    let upper = trimmed.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or(&upper);
    if RESERVED_WIN_NAMES.contains(&stem) {
        return Err(LaravelError::Validation(format!(
            "Folder name '{raw}' is a reserved Windows device name."
        )));
    }
    let p = Path::new(trimmed);
    if p.components().count() != 1 || !matches!(p.components().next(), Some(Component::Normal(_))) {
        return Err(LaravelError::UnsafePath(format!(
            "Project folder name escapes parent directory: '{raw}'."
        )));
    }
    Ok(trimmed.to_string())
}

/// Computes and validates the target directory strictly inside `<DataRoot>\projects\`.
pub fn plan_create_project_target(
    paths: &StoragePaths,
    req: &CreateLaravelProjectRequest,
) -> Result<PathBuf, LaravelError> {
    let folder = validate_project_folder_name(&req.folder_name)?;
    if req.name.trim().is_empty() || req.name.trim().len() > 120 {
        return Err(LaravelError::Validation(
            "Project display name must be between 1 and 120 characters.".into(),
        ));
    }
    if let Some(ref ver) = req.laravel_version
        && !ver.trim().is_empty()
    {
        validate_version_constraint(ver).map_err(|e| LaravelError::Validation(e.to_string()))?;
    }
    if let Some(ref stab) = req.stability
        && !stab.trim().is_empty()
    {
        validate_stability(stab).map_err(|e| LaravelError::Validation(e.to_string()))?;
    }

    let base = match req.parent_dir.as_deref().map(str::trim) {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => paths.default_projects_dir(),
    };
    let target = base.join(folder);
    validate_create_project_target(&target, Some(paths.data_root()))
        .map_err(|e| LaravelError::UnsafePath(e.to_string()))
}

/// Strictly validates a project ID before using it in SQLite or backup filenames.
/// Allows 1–64 ASCII letters, digits, `-`, or `_` (blocks traversal, slashes, colons, dots).
pub fn validate_project_id(raw: &str) -> Result<String, LaravelError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(LaravelError::Validation(format!(
            "Invalid project ID '{raw}'. Use 1–64 ASCII letters, digits, '-', or '_'."
        )));
    }
    let upper = trimmed.to_ascii_uppercase();
    if RESERVED_WIN_NAMES.contains(&upper.as_str()) {
        return Err(LaravelError::Validation(format!(
            "Project ID '{raw}' is a reserved Windows device name."
        )));
    }
    Ok(trimmed.to_string())
}

fn generate_project_id(req: &CreateLaravelProjectRequest) -> Result<String, LaravelError> {
    if let Some(ref raw) = req.id
        && !raw.trim().is_empty()
    {
        return validate_project_id(raw);
    }
    let slug: String = req
        .folder_name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let short = Uuid::new_v4().simple().to_string();
    let prefix = slug.trim_matches('-');
    let head = if prefix.is_empty() { "laravel" } else { prefix };
    let max_head = 50usize;
    let trimmed_head: String = head.chars().take(max_head).collect();
    Ok(format!("{trimmed_head}-{}", &short[..8]))
}

/// Full guarded Laravel project creation using the existing `localdev-composer` execution engine.
/// Registers the project in SQLite **only after** Composer succeeds and read-only discovery
/// confirms the resulting folder is a valid Laravel project.
#[allow(clippy::too_many_arguments)]
pub async fn create_laravel_project(
    paths: &StoragePaths,
    db_path: &Path,
    req: &CreateLaravelProjectRequest,
    timeout: Duration,
    redactor: &SecretRedactor,
    cancel: &CancellationToken,
) -> Result<CreateLaravelProjectResult, LaravelError> {
    let db_p = db_path.to_path_buf();
    let paths_c = paths.clone();
    let php_id = req.php_runtime_id.clone();
    let comp_id = req.composer_runtime_id.clone();
    let (ctx, cfg) = tokio::task::spawn_blocking(move || {
        let db = MetadataDb::open(&db_p).map_err(LaravelError::from)?;
        let ctx = build_execution_context(&paths_c, &db, Some(&php_id), comp_id.as_deref())
            .map_err(|e| LaravelError::Validation(e.to_string()))?;
        let cfg = read_managed_composer_config(&paths_c)
            .map_err(|e| LaravelError::Validation(e.to_string()))?;
        Ok::<_, LaravelError>((ctx, cfg))
    })
    .await
    .map_err(|e| LaravelError::Validation(format!("Composer context setup failed: {e}")))??;

    create_laravel_project_with_context(paths, db_path, req, &ctx, &cfg, timeout, redactor, cancel)
        .await
}

/// Testable core accepting an explicit `ComposerExecutionContext` (never downloads binaries
/// automatically; reuses `run_composer_action_with_root` with Job Object + `env_clear()`).
#[allow(clippy::too_many_arguments)]
pub async fn create_laravel_project_with_context(
    paths: &StoragePaths,
    db_path: &Path,
    req: &CreateLaravelProjectRequest,
    ctx: &ComposerExecutionContext,
    cfg: &ComposerConfigSettings,
    timeout: Duration,
    redactor: &SecretRedactor,
    cancel: &CancellationToken,
) -> Result<CreateLaravelProjectResult, LaravelError> {
    let project_id = generate_project_id(req)?;
    let target = plan_create_project_target(paths, req)?;
    let target_str = target.display().to_string();

    let action = ComposerAction::CreateProject {
        package: "laravel/laravel".into(),
        target_dir: target_str.clone(),
        version: req.laravel_version.clone().filter(|s| !s.trim().is_empty()),
        stability: req.stability.clone().filter(|s| !s.trim().is_empty()),
        prefer_dist: true,
    };

    let composer_res = run_composer_action_with_root(
        ctx,
        cfg,
        &action,
        None,
        Some(paths.data_root()),
        timeout,
        redactor,
        cancel,
    )
    .await
    .map_err(|e| {
        if target.exists() {
            LaravelError::Validation(format!(
                "Project creation failed or was cancelled ({e}). Target directory was left intact for inspection: {target_str}"
            ))
        } else {
            LaravelError::Validation(format!("Project creation failed or was cancelled: {e}"))
        }
    })?;

    if !composer_res.succeeded {
        let tail = composer_res
            .stderr_lines
            .last()
            .or_else(|| composer_res.stdout_lines.last())
            .cloned()
            .unwrap_or_else(|| format!("exit code {:?}", composer_res.exit_code));
        return Err(LaravelError::Validation(format!(
            "Composer create-project failed ({tail}). Project was NOT registered in SQLite. Existing/partial files left intact at: {target_str}"
        )));
    }

    // Post-creation read-only validation before registering in SQLite!
    let discovery = discover_laravel_project(&target, Some(paths.data_root()))?;
    if !discovery.is_laravel_project {
        return Err(LaravelError::InvalidProject(format!(
            "Composer completed, but '{target_str}' did not pass Laravel structure validation ({}). Project was NOT registered.",
            discovery.issues.join(" ")
        )));
    }

    let laravel_ver = discovery
        .laravel_installed_version
        .clone()
        .or_else(|| discovery.laravel_requirement.clone());
    let db_row = ProjectDbRow {
        id: project_id,
        name: req.name.trim().to_string(),
        root_path: discovery.root_path.clone(),
        canonical_root_key: normalize_path_key(Path::new(&discovery.root_path)),
        project_type: "laravel".into(),
        laravel_version: laravel_ver,
        php_requirement: discovery.php_requirement.clone(),
        php_runtime_id: Some(ctx.php_runtime_id.clone()),
        composer_runtime_id: Some(ctx.composer_id.clone()),
        domain: None,
        serve_mode: ProjectServeMode::Apache,
        vhost_id: None,
        mysql_instance_id: None,
        db_name: None,
        db_user: None,
        db_credential_ref: None,
        health_status: discovery.health_status,
        last_health_check_at: None,
        last_error: None,
        created_at: String::new(),
        updated_at: String::new(),
    };

    let db_p = db_path.to_path_buf();
    let registered = tokio::task::spawn_blocking(move || {
        let mut db = MetadataDb::open(&db_p).map_err(LaravelError::from)?;
        db.register_project(&db_row).map_err(LaravelError::from)
    })
    .await
    .map_err(|e| LaravelError::Validation(format!("Failed to persist project row: {e}")))??;

    Ok(CreateLaravelProjectResult {
        project: registered,
        discovery,
        composer: composer_res,
    })
}
