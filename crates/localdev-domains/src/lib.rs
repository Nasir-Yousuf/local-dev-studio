pub mod apply;
pub mod backup;
pub mod elevation;
pub mod error;
pub mod hosts_diff;
pub mod hosts_parser;
pub mod model;
pub mod pipe;
pub mod resolve;
pub mod validate;

pub use apply::{
    EXIT_CONCURRENT_MOD, EXIT_CONFLICT, EXIT_DNS_FLUSH_WARN, EXIT_IO_ERROR, EXIT_MALFORMED_MARKERS,
    EXIT_OK, EXIT_REPARSE_POINT, EXIT_REQUEST_HASH, EXIT_UNAUTHORIZED_SERVER, EXIT_VALIDATION,
    MAX_HELPER_RESPONSE_BYTES, SIBLING_BACKUP_NAME, apply_hosts_bytes_to_target,
    error_to_exit_code, read_regular_no_reparse_file, restore_hosts_from_backup, system_hosts_path,
    validate_regular_no_reparse_entry, verify_helper_request_bytes, write_sibling_backup_atomic,
};
pub use backup::{
    HOSTS_BACKUP_KIND, HOSTS_BACKUP_TARGET_ID, backup_hosts_snapshot, list_hosts_backups,
    load_backup_managed_entries,
};
pub use elevation::{
    HELPER_EXE_NAME, HELPER_VERSION_PREFIX, HelperStatus, HelperStatusState, build_helper_request,
    check_bundled_helper, invoke_elevated_helper, parse_helper_version_output,
    resolve_helper_executable, validate_helper_response_consistency,
    validate_launched_helper_handle, verify_helper_executable,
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
pub use pipe::{
    DEFAULT_STUDIO_EXE_NAME, PIPE_BUFFER_BYTES, PIPE_ID_HEX_LEN, PIPE_NAME_PREFIX, PipeClient,
    PipeServer, build_pipe_sddl, expected_studio_executable, generate_pipe_name,
    normalize_exe_path, query_pipe_dacl_sddl, validate_expected_server_executable,
    validate_nonce_uuid_v4, validate_pipe_name, verify_pipe_server_identity,
};
pub use resolve::{DomainCheckResult, check_domain_resolution};
pub use validate::{
    ALLOWED_LOOPBACK_IPS, validate_helper_request, validate_hosts_entry, validate_local_domain,
    validate_loopback_ip, validate_sha256_hex,
};
