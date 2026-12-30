pub mod artisan;
pub mod compat;
pub mod create;
pub mod discover;
pub mod env_file;
pub mod error;
pub mod logs;
pub mod model;
pub mod provision;
pub mod sqlite;

pub use artisan::{
    ArtisanAction, ArtisanExecutionResult, build_artisan_args, build_artisan_env,
    preview_key_generate_env_diff, run_artisan_action,
};
pub use compat::{evaluate_project_compatibility, matches_php_constraint, parse_semver_tuple};
pub use create::{
    CreateLaravelProjectRequest, CreateLaravelProjectResult, create_laravel_project,
    create_laravel_project_with_context, plan_create_project_target, validate_project_folder_name,
    validate_project_id,
};
pub use discover::{discover_laravel_project, scan_projects_directory};
pub use env_file::{
    EnvDocument, apply_env_updates, compute_bytes_sha256, is_secret_env_key, preview_env_updates,
    read_env_view, validate_env_key,
};
pub use error::LaravelError;
pub use logs::{list_laravel_logs, read_laravel_log_tail};
pub use model::{
    CompatibilityCheck, CompatibilityReport, CompatibilityStatus, DatabaseIndicators,
    EnvApplyResult, EnvDiffKind, EnvDiffLine, EnvDiffPreview, EnvEdit, EnvEntryView, EnvView,
    LaravelLogFile, LaravelLogTailResult, ProjectDiscoveryReport,
};
pub use provision::{
    DbProvisionPreview, DbProvisionResult, ProvisionMysqlParams, preview_project_db_provisioning,
    project_db_credential_target, provision_project_mysql_db, suggest_project_db_identifiers,
};
pub use sqlite::{SQLITE_RELATIVE_PATH, SqliteConfigureResult, configure_project_sqlite};
