pub mod detect;
pub mod error;
pub mod model;

pub use detect::{
    detect_external_php_installations, discover_managed_php_installations, probe_php_binary,
    validate_extension_dll_compatibility, validate_php_installation,
};
pub use error::PhpError;
pub use model::{
    ExtensionStatus, LARAVEL_EXTENSIONS, PhpBuildInfo, PhpCliSelection, PhpValidationReport,
};
