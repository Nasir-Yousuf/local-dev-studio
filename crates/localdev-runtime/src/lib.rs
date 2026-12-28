pub mod error;
pub mod model;
pub mod verify;

pub use error::RuntimeError;
pub use model::{
    ChecksumAlgorithm, ChecksumInfo, DetectedArchive, DistributionSource, InstallStatus,
    OfficialVendorGuide, RUNTIME_MARKER_FILENAME, RuntimeArch, RuntimeKind, RuntimeMetadata,
    SignatureFormat, SignatureInfo, VerificationStatus, official_vendor_guides,
};
pub use verify::{
    ArchiveFormat, compute_file_hash, inspect_signature_file, validate_archive_magic,
    verify_archive_checksum,
};
