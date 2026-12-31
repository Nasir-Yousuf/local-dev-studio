use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use localdev_apache::{
    ApacheBuildInfo, VirtualHostApplyResult, VirtualHostSpec, remove_virtual_host,
    set_virtual_host_enabled, upsert_virtual_host,
};
use localdev_composer::ALLOWED_AMBIENT_WINDOWS_ENV;
use localdev_core::paths::{is_reparse_point, normalize_path_key, resolve_candidate_path};
use localdev_core::{
    ApiError, ErrorCode, MetadataDb, ProjectDbRow, ProjectHealthStatus, ProjectServeMode,
    ProjectUpdate, StoragePaths,
};
use localdev_domains::{DomainState, check_domain_resolution, validate_local_domain};
use localdev_laravel::{
    CompatibilityReport, EnvEdit, LaravelError, LaravelLogFile, ProjectDiscoveryReport,
    discover_laravel_project, evaluate_project_compatibility, list_laravel_logs,
};
use localdev_mysql::{DatabaseVersion, discover_managed_mysql_installations};
use localdev_php::{PhpBuildInfo, discover_managed_php_installations};
use localdev_win::delete_secret;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domains_ipc::{build_domain_status_list, format_effective_url};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSummaryView {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub project_type: String,
    pub laravel_version: Option<String>,
    pub php_requirement: Option<String>,
    pub php_runtime_id: Option<String>,
    pub composer_runtime_id: Option<String>,
    pub domain: Option<String>,
    pub effective_url: Option<String>,
    pub vhost_id: Option<String>,
    pub vhost_enabled: bool,
    pub domain_state: Option<DomainState>,
    pub domain_detail: Option<String>,
    pub mysql_instance_id: Option<String>,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    pub has_db_credential: bool,
    pub health_status: ProjectHealthStatus,
    pub last_health_check_at: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDetailView {
    pub summary: ProjectSummaryView,
    pub discovery: ProjectDiscoveryReport,
    pub compatibility: CompatibilityReport,
    pub log_files: Vec<LaravelLogFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRegisterRequest {
    pub id: Option<String>,
    pub name: String,
    pub root_path: String,
    pub php_runtime_id: Option<String>,
    pub composer_runtime_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSyncVhostRequest {
    pub project_id: String,
    pub domain: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectEnvApplyRequest {
    pub project_id: String,
    pub expected_sha256: String,
    pub edits: Vec<EnvEdit>,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectUnregisterRequest {
    pub project_id: String,
    pub remove_vhost: bool,
    pub remove_credential: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectUnregisterResult {
    pub project_id: String,
    pub removed_name: String,
    pub vhost_removed: bool,
    pub vhost_backup_path: Option<String>,
    pub credential_removed: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectHealthCheckResult {
    pub project_id: String,
    pub health_status: ProjectHealthStatus,
    pub discovery: ProjectDiscoveryReport,
    pub compatibility: CompatibilityReport,
    pub http_status_code: Option<u16>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalLaunchPlan {
    pub executable: String,
    pub args: Vec<String>,
    pub working_dir: String,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDbProvisionRequest {
    pub project_id: String,
    pub mysql_instance_id: String,
    pub db_name: String,
    pub db_user: String,
    pub db_host: String,
    pub update_env: bool,
    pub expected_env_sha256: Option<String>,
    pub confirmed: bool,
}

fn generate_id_from_name(name: &str) -> String {
    let slug: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-');
    let head: String = (if trimmed.is_empty() {
        "project"
    } else {
        trimmed
    })
    .chars()
    .take(40)
    .collect();
    let short = Uuid::new_v4().simple().to_string();
    format!("{head}-{}", &short[..8])
}

pub fn project_vhost_id(project_id: &str) -> String {
    let clean: String = project_id
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .take(56)
        .collect();
    format!("proj-{clean}")
}

fn build_summary(
    row: &ProjectDbRow,
    apache_port: u16,
    domain_views: &[crate::domains_ipc::DomainStatusView],
) -> ProjectSummaryView {
    let matched_vh = row
        .vhost_id
        .as_deref()
        .and_then(|vid| domain_views.iter().find(|d| d.id == vid))
        .or_else(|| {
            domain_views
                .iter()
                .find(|d| d.project_id.as_deref() == Some(&row.id))
        });

    let effective_domain = matched_vh
        .map(|d| d.domain.clone())
        .or_else(|| row.domain.clone());
    let effective_url = effective_domain
        .as_deref()
        .map(|d| format_effective_url(d, apache_port));

    ProjectSummaryView {
        id: row.id.clone(),
        name: row.name.clone(),
        root_path: row.root_path.clone(),
        project_type: row.project_type.clone(),
        laravel_version: row.laravel_version.clone(),
        php_requirement: row.php_requirement.clone(),
        php_runtime_id: row.php_runtime_id.clone(),
        composer_runtime_id: row.composer_runtime_id.clone(),
        domain: effective_domain,
        effective_url,
        vhost_id: matched_vh
            .map(|d| d.id.clone())
            .or_else(|| row.vhost_id.clone()),
        vhost_enabled: matched_vh.is_some_and(|d| d.vhost_enabled),
        domain_state: matched_vh.map(|d| d.state),
        domain_detail: matched_vh.map(|d| d.state_detail.clone()),
        mysql_instance_id: row.mysql_instance_id.clone(),
        db_name: row.db_name.clone(),
        db_user: row.db_user.clone(),
        has_db_credential: row.db_credential_ref.is_some(),
        health_status: row.health_status,
        last_health_check_at: row.last_health_check_at.clone(),
        last_error: row.last_error.clone(),
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
    }
}

pub fn list_project_summaries_impl(
    db: &MetadataDb,
    apache_port: u16,
    raw_hosts: Option<&[u8]>,
) -> Result<Vec<ProjectSummaryView>, ApiError> {
    let projects = db.list_projects().map_err(ApiError::from)?;
    let domain_views = build_domain_status_list(db, apache_port, raw_hosts)?;
    Ok(projects
        .iter()
        .map(|p| build_summary(p, apache_port, &domain_views))
        .collect())
}

pub fn discover_project_impl(
    paths: &StoragePaths,
    candidate_path: &str,
) -> Result<ProjectDiscoveryReport, ApiError> {
    let trimmed = candidate_path.trim();
    if trimmed.is_empty() {
        return Err(ApiError::new(
            ErrorCode::ValidationFailed,
            "Project directory path cannot be empty.",
        ));
    }
    discover_laravel_project(Path::new(trimmed), Some(paths.data_root())).map_err(ApiError::from)
}

pub fn register_project_impl(
    paths: &StoragePaths,
    db: &mut MetadataDb,
    req: ProjectRegisterRequest,
) -> Result<ProjectDbRow, ApiError> {
    let discovery = discover_laravel_project(Path::new(&req.root_path), Some(paths.data_root()))
        .map_err(ApiError::from)?;
    if !discovery.is_laravel_project {
        return Err(ApiError::from(LaravelError::InvalidProject(format!(
            "Directory '{}' is not a valid Laravel project: {}",
            req.root_path,
            discovery.issues.join(" ")
        ))));
    }

    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| generate_id_from_name(&req.name));

    let row = ProjectDbRow {
        id,
        name: req.name.trim().to_string(),
        root_path: discovery.root_path.clone(),
        canonical_root_key: normalize_path_key(Path::new(&discovery.root_path)),
        project_type: "laravel".into(),
        laravel_version: discovery
            .laravel_installed_version
            .or(discovery.laravel_requirement),
        php_requirement: discovery.php_requirement,
        php_runtime_id: req.php_runtime_id.filter(|s| !s.trim().is_empty()),
        composer_runtime_id: req.composer_runtime_id.filter(|s| !s.trim().is_empty()),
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

    db.register_project(&row).map_err(ApiError::from)
}

fn find_managed_php(
    paths: &StoragePaths,
    db: &MetadataDb,
    php_runtime_id: Option<&str>,
) -> Option<PhpBuildInfo> {
    let target = php_runtime_id?;
    discover_managed_php_installations(paths, db)
        .ok()?
        .into_iter()
        .find(|p| p.runtime_id.as_deref() == Some(target))
}

fn find_mysql_version(
    paths: &StoragePaths,
    db: &MetadataDb,
    mysql_instance_id: Option<&str>,
) -> Option<DatabaseVersion> {
    let inst_id = mysql_instance_id?;
    let inst = db.get_mysql_instance(inst_id).ok()??;
    discover_managed_mysql_installations(paths, db)
        .ok()?
        .into_iter()
        .find(|m| m.id == inst.runtime_id)
        .map(|m| m.info.version)
}

pub fn project_detail_impl(
    paths: &StoragePaths,
    db: &MetadataDb,
    project_id: &str,
    apache_info: Option<&ApacheBuildInfo>,
    apache_port: u16,
    raw_hosts: Option<&[u8]>,
) -> Result<ProjectDetailView, ApiError> {
    let row = db
        .get_project(project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let discovery = discover_laravel_project(Path::new(&row.root_path), Some(paths.data_root()))
        .map_err(ApiError::from)?;
    let php = find_managed_php(paths, db, row.php_runtime_id.as_deref());
    let mysql_ver = find_mysql_version(paths, db, row.mysql_instance_id.as_deref());
    let composer_ver = row
        .composer_runtime_id
        .as_deref()
        .and_then(|cid| db.get_runtime(cid).ok().flatten())
        .map(|r| r.version);
    let compatibility = evaluate_project_compatibility(
        &discovery,
        php.as_ref(),
        composer_ver.as_deref(),
        apache_info,
        None,
        mysql_ver.as_ref(),
    );
    let log_files = list_laravel_logs(Path::new(&row.root_path)).unwrap_or_default();
    let domain_views = build_domain_status_list(db, apache_port, raw_hosts)?;
    let summary = build_summary(&row, apache_port, &domain_views);

    Ok(ProjectDetailView {
        summary,
        discovery,
        compatibility,
        log_files,
    })
}

/// Synchronizes ONE primary RFC 2606 `.test` domain & managed Apache VirtualHost for a project.
/// - Reuses `localdev-apache::upsert_virtual_host` (enforcing M0 fail-closed FastCGI).
/// - Requires the project's `public/` directory as DocumentRoot.
/// - Never modifies Windows `hosts` (use Phase 4 diff preview + UAC modal!).
pub fn sync_project_vhost_impl(
    paths: &StoragePaths,
    db: &mut MetadataDb,
    apache_info: &ApacheBuildInfo,
    apache_port: u16,
    req: ProjectSyncVhostRequest,
) -> Result<VirtualHostApplyResult, ApiError> {
    let clean_domain = validate_local_domain(&req.domain).map_err(ApiError::from)?;
    let project = db
        .get_project(&req.project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{}' not found.", req.project_id),
            )
        })?;

    // Reject duplicate primary domain owned by another VirtualHost/project.
    let vhost_id = project
        .vhost_id
        .clone()
        .unwrap_or_else(|| project_vhost_id(&project.id));
    for existing in db.list_virtual_hosts().map_err(ApiError::from)? {
        if existing.domain.eq_ignore_ascii_case(&clean_domain) && existing.id != vhost_id {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                format!(
                    "Domain '{clean_domain}' is already assigned to VirtualHost '{}'.",
                    existing.id
                ),
            ));
        }
    }

    let php_id = project.php_runtime_id.clone().ok_or_else(|| {
        ApiError::new(
            ErrorCode::PrerequisiteMissing,
            "Assign a managed PHP NTS x64 runtime to this project before creating its Apache VirtualHost.",
        )
    })?;
    let php_info = find_managed_php(paths, db, Some(&php_id)).ok_or_else(|| {
        ApiError::new(
            ErrorCode::NotFound,
            format!("Managed PHP runtime '{php_id}' not found."),
        )
    })?;

    let discovery =
        discover_laravel_project(Path::new(&project.root_path), Some(paths.data_root()))
            .map_err(ApiError::from)?;
    let public_docroot = discovery.apache_document_root.ok_or_else(|| {
        ApiError::new(
            ErrorCode::ValidationFailed,
            "Project must contain a valid public/ directory before configuring an Apache VirtualHost.",
        )
    })?;

    let spec = VirtualHostSpec {
        id: vhost_id.clone(),
        project_id: Some(project.id.clone()),
        server_name: clean_domain.clone(),
        document_root: public_docroot,
        port: apache_port,
        php_runtime_id: Some(php_id),
        allow_override: "All".into(),
        enable_directory_listing: false,
        enabled: req.enabled,
    };

    let applied = upsert_virtual_host(paths, db, apache_info, &spec, Some(&php_info), None)
        .map_err(ApiError::from)?;

    db.update_project(
        &project.id,
        &ProjectUpdate {
            domain: Some(Some(clean_domain)),
            vhost_id: Some(Some(vhost_id)),
            ..Default::default()
        },
    )
    .map_err(ApiError::from)?;

    Ok(applied)
}

pub fn set_project_vhost_enabled_impl(
    paths: &StoragePaths,
    db: &MetadataDb,
    apache_info: &ApacheBuildInfo,
    project_id: &str,
    enabled: bool,
) -> Result<VirtualHostApplyResult, ApiError> {
    let project = db
        .get_project(project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let vhost_id = project.vhost_id.ok_or_else(|| {
        ApiError::new(
            ErrorCode::NotFound,
            format!("Project '{project_id}' has no linked Apache VirtualHost."),
        )
    })?;
    set_virtual_host_enabled(paths, db, apache_info, &vhost_id, enabled).map_err(ApiError::from)
}

/// Safely unregisters a project from SQLite metadata.
/// - NEVER deletes project files.
/// - NEVER drops MySQL databases or users.
/// - NEVER edits the Windows `hosts` file automatically.
pub fn unregister_project_impl(
    paths: &StoragePaths,
    db: &mut MetadataDb,
    apache_info: Option<&ApacheBuildInfo>,
    req: ProjectUnregisterRequest,
) -> Result<ProjectUnregisterResult, ApiError> {
    let existing = db
        .get_project(&req.project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{}' not found.", req.project_id),
            )
        })?;

    let mut vhost_removed = false;
    let mut vhost_backup_path = None;
    if req.remove_vhost
        && let Some(ref vid) = existing.vhost_id
        && let Some(ap) = apache_info
    {
        vhost_backup_path = remove_virtual_host(paths, db, ap, vid).map_err(ApiError::from)?;
        vhost_removed = true;
    }

    let mut credential_removed = false;
    if req.remove_credential
        && let Some(ref cred_ref) = existing.db_credential_ref
    {
        delete_secret(cred_ref).map_err(ApiError::from)?;
        credential_removed = true;
    }

    db.unregister_project(&req.project_id)
        .map_err(ApiError::from)?;

    Ok(ProjectUnregisterResult {
        project_id: existing.id,
        removed_name: existing.name,
        vhost_removed,
        vhost_backup_path,
        credential_removed,
        note: "Project files and any MySQL database were NOT deleted. If you synced a .test domain in Windows hosts, use Local Domains → Preview Hosts Sync to remove it via UAC.".into(),
    })
}

pub fn check_project_health_impl(
    paths: &StoragePaths,
    db: &MetadataDb,
    project_id: &str,
    apache_info: Option<&ApacheBuildInfo>,
    apache_port: u16,
) -> Result<ProjectHealthCheckResult, ApiError> {
    let project = db
        .get_project(project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let discovery =
        discover_laravel_project(Path::new(&project.root_path), Some(paths.data_root()))
            .map_err(ApiError::from)?;
    let php = find_managed_php(paths, db, project.php_runtime_id.as_deref());
    let mysql_ver = find_mysql_version(paths, db, project.mysql_instance_id.as_deref());
    let compatibility = evaluate_project_compatibility(
        &discovery,
        php.as_ref(),
        None,
        apache_info,
        None,
        mysql_ver.as_ref(),
    );

    let final_status = if discovery.health_status == ProjectHealthStatus::Healthy
        && compatibility.overall == localdev_laravel::CompatibilityStatus::Incompatible
    {
        ProjectHealthStatus::PhpIncompatible
    } else if project.php_runtime_id.is_some() && php.is_none() {
        ProjectHealthStatus::RuntimeMissing
    } else {
        discovery.health_status
    };

    let http_status_code = project
        .domain
        .as_deref()
        .filter(|d| validate_local_domain(d).is_ok())
        .and_then(|d| check_domain_resolution(d, apache_port).http_status_code);

    let last_err = if !discovery.issues.is_empty() {
        Some(discovery.issues.join(" "))
    } else {
        None
    };
    db.update_project_health(project_id, final_status, last_err.as_deref())
        .map_err(ApiError::from)?;

    let detail = match http_status_code {
        Some(code) => format!("Health: {:?} · HTTP {code}.", final_status),
        None => format!("Health: {:?}.", final_status),
    };

    Ok(ProjectHealthCheckResult {
        project_id: project.id,
        health_status: final_status,
        discovery,
        compatibility,
        http_status_code,
        detail,
    })
}

/// Resolves and validates a registered project's directory strictly from SQLite ID
/// (never accepts arbitrary paths from the frontend) and rejects reparse points.
pub fn resolve_validated_project_folder(
    db: &MetadataDb,
    project_id: &str,
) -> Result<PathBuf, ApiError> {
    let row = db
        .get_project(project_id)
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::NotFound,
                format!("Project '{project_id}' not found."),
            )
        })?;
    let p = Path::new(&row.root_path);
    if !p.is_dir() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("Project directory does not exist: {}", row.root_path),
        ));
    }
    if is_reparse_point(p).map_err(ApiError::from)? {
        return Err(ApiError::new(
            ErrorCode::PathOutsideBoundary,
            "Refused to open a symlink or reparse-point project directory.",
        ));
    }
    resolve_candidate_path(p).map_err(ApiError::from)
}

/// Pure testable builder for launching a project terminal using a known Windows shell binary,
/// direct argv (zero interpolated commands!), validated working directory, and child-only env
/// (prepending the project's PHP & Composer dirs without modifying global Windows `PATH`).
pub fn build_terminal_launch_plan(
    project_root: &Path,
    php_exe: Option<&Path>,
    php_ini: Option<&Path>,
    composer_dir: Option<&Path>,
) -> Result<TerminalLaunchPlan, ApiError> {
    let clean_root = resolve_candidate_path(project_root).map_err(ApiError::from)?;
    if !clean_root.is_dir() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("Project directory does not exist: {}", clean_root.display()),
        ));
    }
    if is_reparse_point(project_root).map_err(ApiError::from)? {
        return Err(ApiError::new(
            ErrorCode::PathOutsideBoundary,
            "Refused to launch terminal in a symlink or reparse-point directory.",
        ));
    }

    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let ps_exe = PathBuf::from(&sys_root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if !ps_exe.is_file() {
        return Err(ApiError::new(
            ErrorCode::PrerequisiteMissing,
            format!(
                "Windows PowerShell executable not found at {}",
                ps_exe.display()
            ),
        ));
    }

    let mut env = BTreeMap::new();
    for &key in ALLOWED_AMBIENT_WINDOWS_ENV {
        if let Ok(val) = std::env::var(key)
            && !val.is_empty()
        {
            env.insert(key.to_string(), val);
        }
    }

    let strip_v = |p: &Path| -> String {
        let raw = p.display().to_string();
        raw.strip_prefix(r"\\?\UNC\")
            .map(|r| format!(r"\\{r}"))
            .unwrap_or_else(|| raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string())
    };
    let mut path_parts = Vec::new();
    if let Some(php) = php_exe
        && let Some(dir) = php.parent()
    {
        path_parts.push(strip_v(dir));
    }
    if let Some(cdir) = composer_dir {
        path_parts.push(strip_v(cdir));
    }
    path_parts.push(format!(r"{sys_root}\System32"));
    path_parts.push(sys_root.clone());
    path_parts.push(format!(r"{sys_root}\System32\WindowsPowerShell\v1.0"));
    env.insert("PATH".into(), path_parts.join(";"));

    if let Some(ini) = php_ini
        && let Some(ini_dir) = ini.parent()
    {
        env.insert("PHPRC".into(), strip_v(ini_dir));
    }

    Ok(TerminalLaunchPlan {
        executable: ps_exe.display().to_string(),
        args: vec!["-NoExit".into(), "-NoProfile".into()],
        working_dir: strip_v(&clean_root),
        env,
    })
}

pub fn spawn_project_terminal(plan: &TerminalLaunchPlan) -> Result<(), ApiError> {
    Command::new(&plan.executable)
        .args(&plan.args)
        .current_dir(&plan.working_dir)
        .env_clear()
        .envs(&plan.env)
        .spawn()
        .map_err(|e| {
            ApiError::new(ErrorCode::IoError, "Failed to launch project terminal.")
                .with_detail(e.to_string())
        })?;
    Ok(())
}
