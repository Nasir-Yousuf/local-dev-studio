pub mod error;
pub mod extract;
pub mod model;
pub mod registry;
pub mod verify;

pub use error::RuntimeError;
pub use extract::{
    ExtractionLimits, ExtractionReport, cleanup_staging_dir, extract_zip_securely,
    stage_single_file,
};
pub use model::{
    ChecksumAlgorithm, ChecksumInfo, DetectedArchive, DistributionSource, InstallStatus,
    OfficialVendorGuide, RUNTIME_MARKER_FILENAME, RuntimeArch, RuntimeKind, RuntimeMetadata,
    SignatureFormat, SignatureInfo, VerificationStatus, official_vendor_guides,
};
pub use registry::{
    ImportRuntimeRequest, RecoveryReport, ValidationReport, detect_downloaded_archives,
    discover_runtimes_from_disk, import_runtime_archive, kind_base_dir, list_registered_runtimes,
    recover_interrupted_imports, remove_managed_runtime, validate_runtime_installation,
};
pub use verify::{
    ArchiveFormat, compute_file_hash, inspect_signature_file, validate_archive_magic,
    verify_archive_checksum,
};
