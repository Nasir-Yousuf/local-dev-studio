pub mod compat;
pub mod discover;
pub mod env_file;
pub mod error;
pub mod logs;
pub mod model;

pub use compat::{evaluate_project_compatibility, matches_php_constraint, parse_semver_tuple};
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
