pub mod catalog;
pub mod error;
pub mod extract;
pub mod model;
pub mod registry;
pub mod verify;

pub use catalog::{
    ALLOWED_DOWNLOAD_HOSTS, AvailableRuntimeOffer, MAX_CA_BUNDLE_DOWNLOAD_BYTES,
    MAX_COMPOSER_DOWNLOAD_BYTES, MAX_PHP_DOWNLOAD_BYTES, MAX_PHPMYADMIN_DOWNLOAD_BYTES,
    build_phpmyadmin_offer, download_verified_file, fetch_ca_bundle_latest, fetch_composer_latest,
    fetch_php_latest_nts_x64, fetch_phpmyadmin_latest, parse_composer_versions_json,
    parse_php_releases_json, parse_sha256_sum_line, validate_allowed_download_url,
};
pub use error::RuntimeError;
pub use extract::{
    ExtractionLimits, ExtractionReport, cleanup_staging_dir, extract_zip_securely,
    stage_single_file,
};
pub use model::{
    ChecksumAlgorithm, ChecksumInfo, DetectedArchive, DistributionSource, InstallStatus,
    OfficialVendorGuide, ParsedArchiveName, RUNTIME_MARKER_FILENAME, RuntimeArch, RuntimeKind,
    RuntimeMetadata, SignatureFormat, SignatureInfo, VerificationStatus, official_vendor_guides,
    parse_runtime_filename,
};
pub use registry::{
    ImportRuntimeRequest, RecoveryReport, ValidationReport, detect_downloaded_archives,
    detect_downloaded_archives_in_dirs, discover_runtimes_from_disk, import_runtime_archive,
    kind_base_dir, list_registered_runtimes, recover_interrupted_imports, remove_managed_runtime,
    unwrap_single_mysql_wrapper_dir, validate_runtime_installation,
};
pub use verify::{
    ArchiveFormat, compute_file_hash, inspect_signature_file, validate_archive_magic,
    verify_archive_checksum,
};
