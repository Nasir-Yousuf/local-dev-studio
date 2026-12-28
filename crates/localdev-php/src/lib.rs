pub mod ca_bundle;
pub mod detect;
pub mod error;
pub mod ini;
pub mod model;
pub mod selection;

pub use ca_bundle::{
    CA_BUNDLE_FILENAME, CaBundleImportResult, CaBundleInfo, import_ca_bundle,
    inspect_managed_ca_bundle, managed_ca_bundle_path, validate_pem_bundle,
    wire_ca_bundle_into_php_ini,
};

pub use detect::{
    detect_external_php_installations, discover_managed_php_installations, probe_php_binary,
    validate_extension_dll_compatibility, validate_php_installation,
};
pub use error::PhpError;
pub use ini::{
    EDITABLE_INI_KEYS, ExtensionToggle, IniUpdateResult, apply_ini_edits,
    ensure_managed_ini_from_template, parse_ini_directives, update_managed_php_ini,
    validate_ini_with_php,
};
pub use model::{
    ExtensionStatus, LARAVEL_EXTENSIONS, PhpBuildInfo, PhpCliSelection, PhpValidationReport,
};
pub use selection::{get_composer_php_context, resolve_and_verify_cli_php, set_default_cli_php};
