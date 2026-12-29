use serde::{Deserialize, Serialize};

/// Canonical managed marker block boundaries in `%WINDIR%\System32\drivers\etc\hosts`.
pub const MANAGED_BLOCK_START: &str =
    "# >>> LocalDev Studio Managed Start (do not edit inside this block)";
pub const MANAGED_BLOCK_END: &str = "# <<< LocalDev Studio Managed End";

/// Hard upper limits enforced independently by `localdev-domains` and `localdev-helper.exe`.
pub const MAX_MANAGED_ENTRIES: usize = 500;
pub const MAX_HELPER_REQUEST_BYTES: usize = 64 * 1024;
pub const HELPER_REQUEST_SCHEMA_VERSION: u32 = 1;
pub const HELPER_REQUEST_TTL_SECS: i64 = 60;

/// Explicit lifecycle state of a LocalDev-managed local domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DomainState {
    Draft,
    VhostOnly,
    Active,
    Disabled,
    Conflict,
    Drifted,
    Error,
}

/// Strictly validated mapping placed inside the LocalDev managed hosts block.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostsEntry {
    pub ip: String,
    pub domain: String,
}

/// Parsed external (unmanaged) hosts entry detected outside LocalDev's marker block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalHostsEntry {
    pub line_number: usize,
    pub ip: String,
    pub domain: String,
    pub is_loopback: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    ExternalLoopback,
    ExternalNonLoopback,
}

/// Conflict between a desired managed domain and an existing unmanaged hosts entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostsConflict {
    pub domain: String,
    pub existing_ip: String,
    pub line_number: usize,
    pub kind: ConflictKind,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Add,
    Remove,
    Context,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostsDiffLine {
    pub kind: DiffLineKind,
    pub text: String,
}

/// Read-only preview returned to the frontend before any UAC elevation is requested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostsDiffPreview {
    pub has_changes: bool,
    pub expected_hosts_sha256: String,
    pub candidate_hosts_sha256: String,
    pub current_managed_entries: Vec<HostsEntry>,
    pub desired_managed_entries: Vec<HostsEntry>,
    pub added: Vec<HostsEntry>,
    pub removed: Vec<HostsEntry>,
    pub conflicts: Vec<HostsConflict>,
    pub diff_lines: Vec<HostsDiffLine>,
    pub can_apply: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperOperation {
    ApplyManagedHosts,
    RemoveManagedHosts,
}

/// Strict, self-contained request JSON passed to `localdev-helper.exe`.
/// Contains **zero** caller-supplied target paths or backup paths!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperRequest {
    pub schema: u32,
    pub nonce: String,
    pub created_at: String,
    pub expires_at: String,
    pub operation: HelperOperation,
    pub expected_hosts_sha256: String,
    pub entries: Vec<HostsEntry>,
}

/// Structured response produced by `localdev-helper.exe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperResponse {
    pub ok: bool,
    pub exit_code: i32,
    pub previous_hosts_sha256: Option<String>,
    pub new_hosts_sha256: Option<String>,
    pub entry_count: usize,
    pub dns_flushed: bool,
    pub message: String,
}
