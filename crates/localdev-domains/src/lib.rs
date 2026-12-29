pub mod apply;
pub mod backup;
pub mod elevation;
pub mod error;
pub mod hosts_diff;
pub mod hosts_parser;
pub mod model;
pub mod resolve;
pub mod validate;

pub use apply::{
    EXIT_CONCURRENT_MOD, EXIT_CONFLICT, EXIT_DNS_FLUSH_WARN, EXIT_IO_ERROR, EXIT_MALFORMED_MARKERS,
    EXIT_OK, EXIT_REPARSE_POINT, EXIT_REQUEST_HASH, EXIT_VALIDATION, MAX_HELPER_RESPONSE_BYTES,
    SIBLING_BACKUP_NAME, apply_hosts_request_to_target, error_to_exit_code, secure_unlink_file,
    system_hosts_path, validate_helper_request_path, verify_helper_request_file,
    write_response_no_reparse,
};
pub use backup::{
    HOSTS_BACKUP_KIND, HOSTS_BACKUP_TARGET_ID, backup_hosts_snapshot, list_hosts_backups,
    load_backup_managed_entries,
};
pub use elevation::{
    HELPER_EXE_NAME, HELPER_IPC_PREFIX, build_helper_request, cleanup_stale_helper_ipc,
    invoke_elevated_helper, resolve_helper_executable,
};
pub use error::DomainError;
pub use hosts_diff::{build_hosts_diff_preview, detect_external_conflicts};
pub use hosts_parser::{ParsedHosts, compute_bytes_sha256, parse_hosts_bytes, render_hosts_bytes};
pub use model::{
    ConflictKind, DiffLineKind, DomainState, ExternalHostsEntry, HELPER_REQUEST_SCHEMA_VERSION,
    HELPER_REQUEST_TTL_SECS, HelperOperation, HelperRequest, HelperResponse, HostsConflict,
    HostsDiffLine, HostsDiffPreview, HostsEntry, MANAGED_BLOCK_END, MANAGED_BLOCK_START,
    MAX_HELPER_REQUEST_BYTES, MAX_MANAGED_ENTRIES,
};
pub use resolve::{DomainCheckResult, check_domain_resolution};
pub use validate::{
    ALLOWED_LOOPBACK_IPS, validate_helper_request, validate_hosts_entry, validate_local_domain,
    validate_loopback_ip, validate_sha256_hex,
};
