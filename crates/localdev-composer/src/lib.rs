pub mod config;
pub mod detect;
pub mod error;
pub mod execution;
pub mod install;
pub mod model;
pub mod selection;
pub mod verify;

pub use config::{
    ComposerConfigUpdateResult, managed_composer_config_path, read_managed_composer_config,
    validate_composer_config, write_managed_composer_config,
};
pub use detect::{
    detect_external_composers, discover_managed_composers, parse_composer_version,
    probe_composer_with_php, validate_phar_file,
};
pub use error::ComposerError;
pub use execution::{
    ALLOWED_AMBIENT_WINDOWS_ENV, ALLOWED_STABILITIES, build_composer_args,
    build_composer_args_with_root, build_composer_env, build_composer_env_with_ambient,
    is_newer_version, run_composer_action, run_composer_action_with_root,
    validate_create_project_target, validate_package_spec, validate_project_dir,
    validate_stability, validate_version_constraint,
};
pub use install::{InstallComposerRequest, install_composer_from_phar};
pub use model::{
    COMPOSER_LICENSE, ComposerAction, ComposerConfigSettings, ComposerExecutionContext,
    ComposerExecutionResult, ComposerInstallation, ComposerState, ComposerUpdateCheck,
    MAX_COMPOSER_PHAR_BYTES, OFFICIAL_COMPOSER_DOWNLOAD_URL, OFFICIAL_COMPOSER_HOME_URL,
    OFFICIAL_COMPOSER_INSTALLER_SIG_URL, OFFICIAL_COMPOSER_PUBKEYS_URL,
};
pub use selection::{build_execution_context, set_default_composer};
pub use verify::{verify_composer_sha384, verify_composer_signature};
