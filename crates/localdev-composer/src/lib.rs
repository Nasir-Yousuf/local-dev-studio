pub mod detect;
pub mod error;
pub mod model;
pub mod verify;

pub use detect::{
    detect_external_composers, discover_managed_composers, parse_composer_version,
    probe_composer_with_php, validate_phar_file,
};
pub use error::ComposerError;
pub use model::{
    COMPOSER_LICENSE, ComposerAction, ComposerConfigSettings, ComposerExecutionContext,
    ComposerExecutionResult, ComposerInstallation, ComposerState, ComposerUpdateCheck,
    MAX_COMPOSER_PHAR_BYTES, OFFICIAL_COMPOSER_DOWNLOAD_URL, OFFICIAL_COMPOSER_HOME_URL,
    OFFICIAL_COMPOSER_INSTALLER_SIG_URL, OFFICIAL_COMPOSER_PUBKEYS_URL,
};
pub use verify::{verify_composer_sha384, verify_composer_signature};
