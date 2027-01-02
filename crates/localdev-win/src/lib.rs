pub mod credentials;
pub mod ports;
pub mod prerequisites;
pub mod process;
pub mod secure_file;

pub use credentials::{delete_secret, read_secret, store_secret};
pub use ports::{
    ListeningPort, PortConflictReport, PortOwner, allocate_loopback_port, inspect_service_ports,
    inspect_service_ports_for_web, is_loopback_port_available, list_listening_tcp_ports,
    pick_free_loopback_port,
};
pub use prerequisites::{
    BuildToolsReport, DiskSpaceReport, OFFICIAL_MSVC_BUILD_TOOLS_URL, OFFICIAL_VC_REDIST_URL,
    PrerequisiteCheck, PrerequisiteState, check_build_tools, check_dir_writable, check_disk_space,
    check_vc_redist_x64, check_webview2, run_prerequisite_checks,
};
pub use process::{
    CREATE_NO_WINDOW, JobObject, ProcessIdentity, capture_process_identity, is_pid_alive,
    signal_named_event, terminate_verified_process, verify_process_identity,
};
pub use secure_file::{
    SecureTempFile, cleanup_stale_secure_files, current_user_sid_string, ensure_not_reparse_point,
    windows_system32_dir,
};
