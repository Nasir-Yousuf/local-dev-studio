export type ErrorCode =
  | "VALIDATION_FAILED"
  | "PATH_OUTSIDE_BOUNDARY"
  | "IO_ERROR"
  | "DATABASE_ERROR"
  | "CONFIG_ERROR"
  | "PORT_CONFLICT"
  | "PREREQUISITE_MISSING"
  | "NOT_FOUND"
  | "CANCELLED"
  | "PERMISSION_DENIED"
  | "ELEVATION_CANCELLED"
  | "CONFLICT"
  | "INTERNAL_ERROR";

export const ALL_ERROR_CODES: readonly ErrorCode[] = [
  "VALIDATION_FAILED",
  "PATH_OUTSIDE_BOUNDARY",
  "IO_ERROR",
  "DATABASE_ERROR",
  "CONFIG_ERROR",
  "PORT_CONFLICT",
  "PREREQUISITE_MISSING",
  "NOT_FOUND",
  "CANCELLED",
  "PERMISSION_DENIED",
  "ELEVATION_CANCELLED",
  "CONFLICT",
  "INTERNAL_ERROR",
] as const;

export interface TaskSnapshot {
  id: string;
  kind: string;
  project_id: string | null;
  status: "running" | "succeeded" | "failed" | "cancelled";
  summary: string;
  progress: number | null;
  progress_message: string | null;
  log_path: string | null;
  error_message: string | null;
  started_at: string;
  finished_at: string | null;
  cancellable: boolean;
}

export interface ApiError {
  code: ErrorCode;
  message: string;
  detail?: string;
  remediation?: string;
  retryable: boolean;
}

export type ThemePreference = "system" | "light" | "dark";

export interface AppSettings {
  data_root: string;
  bind_address: string;
  apache_port: number;
  mysql_port: number;
  graceful_mysql_timeout_secs: number;
  auto_start_apache: boolean;
  auto_start_mysql: boolean;
  theme: ThemePreference;
  default_php_runtime_id: string | null;
  default_composer_runtime_id?: string | null;
  default_apache_runtime_id?: string | null;
  apache_fastcgi_enabled?: boolean;
  apache_php_runtime_id?: string | null;
  apache_document_root?: string | null;
  default_mysql_runtime_id?: string | null;
  active_mysql_instance_id?: string | null;
  onboarding_completed?: boolean;
  apache_auto_port_from?: number | null;
  mysql_auto_port_from?: number | null;
  nginx_port?: number;
  nginx_auto_port_from?: number | null;
  default_nginx_runtime_id?: string | null;
  auto_start_nginx?: boolean;
}

export interface PathWarnings {
  has_spaces: boolean;
  exceeds_recommended_length: boolean;
  in_program_files: boolean;
}

export type PrerequisiteState = "ready" | "warning" | "missing";

export interface PrerequisiteCheck {
  id: string;
  label: string;
  state: PrerequisiteState;
  detected_version: string | null;
  detail: string;
  instructions?: string;
  official_url?: string;
}

export interface PortOwner {
  pid: number;
  process_name: string | null;
  executable_path: string | null;
  addresses: string[];
}

export interface PortConflictReport {
  service: string;
  configured_port: number;
  in_use: boolean;
  owners: PortOwner[];
  suggested_port?: number;
  explanation?: string;
}

export interface DoctorSnapshot {
  data_root: string;
  metadata_dir: string;
  app_logs_dir: string;
  path_warnings: PathWarnings;
  prerequisites: PrerequisiteCheck[];
  port_conflicts: PortConflictReport[];
  is_loopback_bind: boolean;
}

export interface LogTailResult {
  file_path: string | null;
  lines: string[];
  truncated: boolean;
}

export type ProcessState =
  | "NotStarted"
  | "Starting"
  | "Running"
  | "Healthy"
  | "Degraded"
  | "Stopping"
  | "Stopped"
  | "Crashed"
  | "Failed";

export interface ProcessIdentity {
  pid: number;
  creation_time_100ns: number;
  executable_path: string;
}

export interface HealthSnapshot {
  ok: boolean;
  latency_ms: number;
  message: string;
  checked_at: string;
  consecutive_successes: number;
  consecutive_failures: number;
}

export interface StateTransition {
  from: ProcessState;
  to: ProcessState;
  reason: string;
  timestamp: string;
}

export interface ProcessSummary {
  id: string;
  display_name: string;
  state: ProcessState;
  identity: ProcessIdentity | null;
  exit_code: number | null;
  restart_count: number;
  startup_duration_ms: number | null;
  shutdown_duration_ms: number | null;
  last_failure_reason: string | null;
  last_health: HealthSnapshot | null;
  job_active_processes: number | null;
  kill_on_job_close: boolean;
  allow_force_kill_on_timeout: boolean;
  expected_port: number | null;
}

export interface ProcessDiagnostics {
  summary: ProcessSummary;
  stdout_lines: string[];
  stderr_lines: string[];
  transitions: StateTransition[];
}

export type RuntimeKind = "php" | "apache" | "nginx" | "mysql" | "composer";
export type RuntimeArch = "x64" | "x86";
export type ChecksumAlgorithm = "sha256" | "sha384";
export type DistributionSource = "official_guide" | "local_import" | "external_detected";
export type InstallStatus =
  | "staging"
  | "installed"
  | "validating"
  | "invalid"
  | "interrupted"
  | "removing";
export type VerificationStatus =
  | "verified"
  | "checksum_mismatch"
  | "unverified"
  | "signature_invalid"
  | "signature_unavailable";

export interface ChecksumInfo {
  algorithm: ChecksumAlgorithm;
  expected: string | null;
  actual: string;
  matched: boolean | null;
}

export interface SignatureInfo {
  format: "gpg_asc" | "open_ssl_sig" | "none";
  signature_path: string | null;
  verified: boolean;
  note: string;
}

export interface RuntimeMetadata {
  schema: number;
  id: string;
  kind: RuntimeKind;
  version: string;
  arch: RuntimeArch;
  os: string;
  source: DistributionSource;
  install_dir: string;
  import_source_filename: string | null;
  checksum: ChecksumInfo;
  signature: SignatureInfo;
  install_status: InstallStatus;
  verification_status: VerificationStatus;
  created_at: string;
  verified_at: string | null;
  notes: string | null;
}

export interface OfficialVendorGuide {
  kind: RuntimeKind;
  display_name: string;
  official_url: string;
  license: string;
  filename_hint: string;
  verification_note: string;
}

export interface DetectedArchive {
  path: string;
  filename: string;
  size_bytes: number;
  guessed_kind: RuntimeKind | null;
  guessed_version: string | null;
  guessed_arch: RuntimeArch | null;
  suggested_id: string | null;
  source_label: string;
  has_adjacent_signature: boolean;
}

export interface AvailableRuntimeOffer {
  offer_kind: "php" | "composer" | "ca_bundle" | string;
  display_name: string;
  id: string;
  version: string;
  arch: string;
  filename: string;
  download_url: string;
  checksum_algorithm: ChecksumAlgorithm;
  expected_checksum: string;
  license: string;
  notes: string;
}

export interface QuickInstallResult {
  offer_kind: string;
  runtime_id: string;
  version: string;
  set_as_default: boolean;
  ca_wired: boolean;
  message: string;
}

export interface CoreBundleInstallResult {
  php_runtime_id: string | null;
  composer_runtime_id: string | null;
  ca_bundle_certs: number | null;
  ca_wired: boolean;
  installed_items: string[];
  skipped_items: string[];
  message: string;
}

export interface ImportRuntimeRequest {
  id: string;
  kind: RuntimeKind;
  version: string;
  arch: RuntimeArch;
  archive_path: string;
  signature_path: string | null;
  checksum_algorithm: ChecksumAlgorithm;
  expected_checksum: string | null;
  allow_unverified: boolean;
  required_relative_files: string[];
  notes: string | null;
  source: DistributionSource;
}

export interface RecoveryReport {
  staging_dirs_cleaned: number;
  interrupted_rows_marked: number;
}

export interface ValidationReport {
  runtime_id: string;
  valid: boolean;
  status: InstallStatus;
  issues: string[];
}

export interface ExtensionStatus {
  name: string;
  dll_name: string;
  enabled: boolean;
  dll_present: boolean;
  built_in: boolean;
  laravel_required: boolean;
}

export interface PhpBuildInfo {
  executable_path: string;
  cgi_executable_path: string | null;
  version: string;
  major: number;
  minor: number;
  patch: number;
  thread_safe: boolean;
  is_nts: boolean;
  arch: string;
  vc_tag: string | null;
  banner: string;
  loaded_ini: string | null;
  managed_ini: string | null;
  extension_dir: string | null;
  enabled_extensions: string[];
  available_extension_dlls: string[];
  is_managed: boolean;
  runtime_id: string | null;
  source_label: string;
}

export interface PhpValidationReport {
  is_valid: boolean;
  meets_target_version: boolean;
  is_nts: boolean;
  is_x64: boolean;
  vc_runtime_ok: boolean;
  has_php_cgi: boolean;
  extensions_dir_exists: boolean;
  laravel_extensions: ExtensionStatus[];
  warnings: string[];
  errors: string[];
}

export interface PhpInspection {
  info: PhpBuildInfo;
  validation: PhpValidationReport;
}

export interface PhpCliSelection {
  runtime_id: string | null;
  php_exe: string;
  php_cgi_exe: string | null;
  php_ini: string | null;
  version: string;
  is_nts: boolean;
  arch: string;
  verified: boolean;
  verified_banner: string;
}

export interface PhpOverview {
  managed: PhpInspection[];
  external: PhpInspection[];
  active_selection: PhpCliSelection | null;
}

export interface ExtensionToggle {
  name: string;
  enabled: boolean;
}

export interface IniUpdateResult {
  ini_path: string;
  backup_path: string | null;
  validation_output: string;
}

export type ComposerState =
  | "NotInstalled"
  | "DetectedExternal"
  | "Downloading"
  | "Verifying"
  | "Installed"
  | "Failed"
  | "UpdateAvailable";

export interface ComposerInstallation {
  id: string;
  state: ComposerState;
  version: string | null;
  phar_path: string;
  size_bytes: number;
  is_managed: boolean;
  source_label: string;
  verified_with_php: string | null;
  checksum: ChecksumInfo | null;
  signature: SignatureInfo | null;
  verification_status: VerificationStatus;
  warnings: string[];
}

export interface ComposerOverview {
  managed: ComposerInstallation[];
  external: ComposerInstallation[];
  active_composer_id: string | null;
  active_php: PhpCliSelection | null;
  config_path: string;
}

export interface InstallComposerRequest {
  id: string;
  phar_path: string;
  expected_sha384: string | null;
  signature_path: string | null;
  public_key_path: string | null;
  allow_unverified: boolean;
  notes: string | null;
}

export type ComposerAction =
  | { action: "version" }
  | { action: "diagnose" }
  | { action: "validate" }
  | { action: "install"; no_dev?: boolean; prefer_dist?: boolean }
  | { action: "update"; dry_run?: boolean }
  | { action: "require"; package: string; dev?: boolean }
  | { action: "remove"; package: string; dev?: boolean }
  | {
      action: "create_project";
      package: string;
      target_dir: string;
      version?: string | null;
      stability?: string | null;
      prefer_dist?: boolean;
    }
  | { action: "dump_autoload"; optimize?: boolean }
  | { action: "clear_cache" };

export interface ComposerExecutionResult {
  action: string;
  php_exe: string;
  php_version: string;
  composer_phar: string;
  working_dir: string | null;
  exit_code: number | null;
  succeeded: boolean;
  duration_ms: number;
  stdout_lines: string[];
  stderr_lines: string[];
  modified_project: boolean;
}

export interface ComposerConfigSettings {
  process_timeout_secs: number;
  cache_ttl_secs: number;
  preferred_install: string;
  http_proxy: string | null;
  https_proxy: string | null;
  extra_repositories: string[];
}

export interface ComposerConfigUpdateResult {
  config_path: string;
  backup_path: string | null;
}

export interface CaBundleInfo {
  path: string;
  exists: boolean;
  size_bytes: number;
  certificate_count: number;
  sha256: string | null;
}

export interface CaBundleImportResult {
  bundle_path: string;
  backup_path: string | null;
  certificate_count: number;
  sha256: string;
  verification_status: VerificationStatus;
}

export interface VirtualHostSpec {
  id: string;
  project_id: string | null;
  server_name: string;
  document_root: string;
  port: number;
  php_runtime_id: string | null;
  allow_override: string;
  enable_directory_listing: boolean;
  enabled: boolean;
}

export interface VirtualHostDbRow {
  id: string;
  project_id: string | null;
  domain: string;
  document_root: string;
  php_runtime_id: string | null;
  enabled: boolean;
  config_path: string;
  hosts_synced: boolean;
}

export interface VirtualHostApplyResult {
  row: VirtualHostDbRow;
  backup_path: string | null;
  validation_syntax: string;
  validation_vhosts: string;
}

export type RecoveryStatus =
  | "reattached"
  | "stopped"
  | "stale_pid"
  | "identity_mismatch"
  | "orphaned_unknown";

export interface RecoveryOutcome {
  service_name: string;
  runtime_id: string | null;
  pid: number | null;
  status: RecoveryStatus;
  detail: string;
}

export interface StackStepResult {
  step: string;
  succeeded: boolean;
  detail: string;
}

export interface StackOperationReport {
  operation: string;
  succeeded: boolean;
  partial_failure: boolean;
  steps: StackStepResult[];
  message: string;
}

export interface StackStatus {
  mysql_instance_id: string | null;
  mysql_port: number | null;
  mysql_auto_port_from?: number | null;
  mysql_state: string;
  mysql_pid: number | null;
  apache_port: number | null;
  apache_auto_port_from?: number | null;
  apache_state: string;
  apache_pid: number | null;
  nginx_port?: number | null;
  nginx_auto_port_from?: number | null;
  nginx_state?: string;
  nginx_pid?: number | null;
  any_running: boolean;
  active_services: string[];
  recovery_outcomes: RecoveryOutcome[];
}

export type DomainState =
  | "Draft"
  | "VhostOnly"
  | "Active"
  | "Disabled"
  | "Conflict"
  | "Drifted"
  | "Error";

export interface HostsEntry {
  ip: string;
  domain: string;
}

export interface HostsConflict {
  domain: string;
  existing_ip: string;
  line_number: number;
  kind: "external_loopback" | "external_non_loopback";
  detail: string;
}

export interface HostsDiffLine {
  kind: "add" | "remove" | "context";
  text: string;
}

export interface HostsDiffPreview {
  has_changes: boolean;
  expected_hosts_sha256: string;
  candidate_hosts_sha256: string;
  current_managed_entries: HostsEntry[];
  desired_managed_entries: HostsEntry[];
  added: HostsEntry[];
  removed: HostsEntry[];
  conflicts: HostsConflict[];
  diff_lines: HostsDiffLine[];
  can_apply: boolean;
}

export interface DomainStatusView {
  id: string;
  project_id: string | null;
  domain: string;
  document_root: string;
  php_runtime_id: string | null;
  vhost_enabled: boolean;
  config_path: string;
  include_ipv6: boolean;
  hosts_synced: boolean;
  desired_hosts_sync: boolean;
  effective_port: number;
  effective_url: string;
  state: DomainState;
  state_detail: string;
  last_synced_at: string | null;
}

export interface DomainCheckResult {
  domain: string;
  port: number;
  resolves: boolean;
  resolved_ips: string[];
  is_loopback_only: boolean;
  http_status_code: number | null;
  detail: string;
}

export interface HelperResponse {
  ok: boolean;
  exit_code: number;
  previous_hosts_sha256: string | null;
  new_hosts_sha256: string | null;
  entry_count: number;
  dns_flushed: boolean;
  message: string;
}

export interface HostsBackupRow {
  id: string;
  kind: string;
  target_id: string;
  file_path: string;
  size_bytes: number;
  sha256: string;
  created_at: string;
  notes: string | null;
}

export interface PhpMyAdminStatus {
  installed: boolean;
  version: string | null;
  install_dir: string;
  running: boolean;
  port: number | null;
  url: string | null;
  mysql_port: number;
  chrome_detected: boolean;
  chrome_path: string | null;
  last_error: string | null;
}

export interface HostsApplyResult {
  helper: HelperResponse;
  backup: HostsBackupRow;
  new_hosts_sha256: string | null;
}

export type ApacheState =
  | "NotInstalled"
  | "DetectedExternal"
  | "Importing"
  | "Verifying"
  | "Installed"
  | "Configured"
  | "Starting"
  | "Running"
  | "Healthy"
  | "Degraded"
  | "Stopping"
  | "Stopped"
  | "Crashed"
  | "Failed";

export interface ApacheBuildInfo {
  server_root: string;
  httpd_exe: string;
  version: string;
  major: number;
  minor: number;
  patch: number;
  arch: string;
  distribution_label: string;
  vc_tag: string | null;
  mpm: string | null;
  module_magic_number: string | null;
  apr_info: string | null;
  banner: string;
  conf_dir_exists: boolean;
  mime_types_exists: boolean;
  missing_core_dlls: string[];
  modules_count: number;
  fcgid_module_path: string | null;
  is_managed: boolean;
  runtime_id: string | null;
  source_label: string;
}

export interface ApacheValidationReport {
  is_valid: boolean;
  is_x64: boolean;
  is_2_4: boolean;
  vc_runtime_ok: boolean;
  core_dlls_ok: boolean;
  mime_types_ok: boolean;
  has_mod_fcgid: boolean;
  warnings: string[];
  errors: string[];
}

export interface ApacheInstallation {
  id: string;
  state: ApacheState;
  info: ApacheBuildInfo;
  validation: ApacheValidationReport;
  verification_status: VerificationStatus;
}

export interface FastCgiValidationReport {
  compatible: boolean;
  apache_runtime_id: string | null;
  fcgid_module_path: string | null;
  fcgid_arch: string | null;
  php_runtime_id: string | null;
  php_version: string | null;
  php_arch: string | null;
  php_is_nts: boolean;
  php_cgi_exe: string | null;
  php_ini_path: string | null;
  errors: string[];
  warnings: string[];
}

export interface ApacheConfigSettings {
  bind_address: string;
  port: number;
  server_name: string;
  document_root: string;
  directory_index: string;
  allow_override: string;
  enable_directory_listing: boolean;
  fastcgi_enabled: boolean;
  fcgid_module_path: string | null;
  php_runtime_id: string | null;
  fcgid_max_processes: number;
  fcgid_max_processes_per_class: number;
  fcgid_max_request_len: number;
  fcgid_io_timeout_secs: number;
  fcgid_connect_timeout_secs: number;
  fcgid_max_requests_per_process: number;
}

export interface ApacheConfigUpdateResult {
  config_path: string;
  fcgid_config_path: string | null;
  backup_path: string | null;
  validation_output: string;
}

export interface ApacheStatusSnapshot {
  state: ApacheState;
  active_runtime_id: string | null;
  version: string | null;
  httpd_exe: string | null;
  server_root: string | null;
  config_path: string;
  bind_address: string;
  port: number;
  document_root: string;
  fastcgi_enabled: boolean;
  selected_php_runtime_id: string | null;
  selected_php_cgi: string | null;
  pid: number | null;
  http_healthy: boolean;
  last_health_message: string | null;
  process: ProcessSummary | null;
}

export interface ApacheDiagnostics {
  status: ApacheStatusSnapshot;
  loaded_modules: string[];
  vhost_dump: string;
  syntax_ok: boolean;
  syntax_output: string;
  orphan_php_cgi_pids: number[];
  fastcgi: FastCgiValidationReport | null;
}

export interface ApacheLogResult {
  log_kind: string;
  file_path: string;
  lines: string[];
  truncated: boolean;
}

export interface ApacheOverview {
  managed: ApacheInstallation[];
  external: ApacheInstallation[];
  status: ApacheStatusSnapshot;
  config_settings: ApacheConfigSettings;
  fastcgi_report: FastCgiValidationReport | null;
}

export type DatabaseEngine = "my_sql" | "maria_db_unsupported";

export type MysqlState =
  | "NotInstalled"
  | "DetectedExternal"
  | "Importing"
  | "Verifying"
  | "Installed"
  | "Uninitialized"
  | "Initializing"
  | "Configured"
  | "Starting"
  | "Running"
  | "Healthy"
  | "Degraded"
  | "Stopping"
  | "Stopped"
  | "Crashed"
  | "Failed";

export interface DatabaseVersion {
  raw: string;
  major: number;
  minor: number;
  patch: number;
  series: string;
  is_lts: boolean;
}

export interface DatabaseCapabilities {
  engine: DatabaseEngine;
  supports_validate_config: boolean;
  uses_redo_log_capacity: boolean;
  has_mysqldump: boolean;
  has_mysqladmin: boolean;
  default_auth_plugin: string;
}

export interface MysqlBuildInfo {
  engine: DatabaseEngine;
  base_dir: string;
  mysqld_exe: string;
  mysql_exe: string | null;
  mysqladmin_exe: string | null;
  mysqldump_exe: string | null;
  version: DatabaseVersion;
  arch: string;
  banner: string;
  has_errmsg_sys: boolean;
  is_managed: boolean;
  runtime_id: string | null;
  source_label: string;
  capabilities: DatabaseCapabilities;
}

export interface MysqlValidationReport {
  is_valid: boolean;
  is_supported_engine: boolean;
  is_x64: boolean;
  is_supported_series: boolean;
  vc_runtime_ok: boolean;
  has_required_tools: boolean;
  has_errmsg_sys: boolean;
  warnings: string[];
  errors: string[];
}

export interface MysqlInstallation {
  id: string;
  state: MysqlState;
  info: MysqlBuildInfo;
  validation: MysqlValidationReport;
  verification_status: VerificationStatus;
}

export interface MysqlInstanceSummary {
  id: string;
  runtime_id: string;
  version: string | null;
  data_dir: string;
  config_path: string;
  error_log_path: string;
  bind_address: string;
  port: number;
  initialized: boolean;
  initialization_interrupted: boolean;
  has_root_credential: boolean;
  state: MysqlState;
  pid: number | null;
  db_healthy: boolean;
  last_health_message: string | null;
  process: ProcessSummary | null;
}

export interface MysqlOverview {
  managed: MysqlInstallation[];
  external: MysqlInstallation[];
  instances: MysqlInstanceSummary[];
  active_runtime_id: string | null;
  active_instance_id: string | null;
}

export interface MysqlConfigSettings {
  bind_address: string;
  port: number;
  character_set_server: string;
  collation_server: string;
  max_connections: number;
  max_allowed_packet_mb: number;
  innodb_buffer_pool_size_mb: number;
  innodb_redo_log_capacity_mb: number;
  default_storage_engine: string;
  sql_mode: string;
}

export interface MysqlIdentityProbe {
  ping_ok: boolean;
  server_version: string;
  server_datadir: string;
  datadir_matches_expected: boolean;
  database_count: number;
}

export interface DatabaseInfo {
  name: string;
  charset: string | null;
  collation: string | null;
  table_count: number;
  size_bytes: number;
  is_system: boolean;
}

export interface MysqlUserInfo {
  user: string;
  host: string;
  plugin: string | null;
  account_locked: boolean;
}

export interface BackupRecord {
  id: string;
  instance_id: string;
  database_name: string | null;
  file_path: string;
  size_bytes: number;
  sha256: string;
  created_at: string;
  notes: string | null;
}

export interface MysqlLogResult {
  file_path: string;
  lines: string[];
  truncated: boolean;
}

export interface DataRootMarker {
  schema: number;
  root_id: string;
  created_at: string;
  app_version: string;
}

export interface DataRootInspection {
  path: string;
  exists: boolean;
  is_directory: boolean;
  has_marker: boolean;
  marker: DataRootMarker | null;
  marker_error: string | null;
  has_existing_layout: boolean;
  detected_subdirs: string[];
  warnings: PathWarnings;
  valid: boolean;
  validation_error: string | null;
}

export type HelperStatusState =
  | "ready"
  | "missing"
  | "incompatible_version"
  | "invalid_binary";

export interface HelperStatus {
  state: HelperStatusState;
  path: string | null;
  expected_version: string;
  detected_version: string | null;
  message: string;
  remediation?: string;
}

export type RuntimeReadinessState =
  | "ready"
  | "warning"
  | "incomplete"
  | "not_installed";

export interface RuntimeReadinessItem {
  kind: RuntimeKind;
  label: string;
  required_for: string;
  optional: boolean;
  state: RuntimeReadinessState;
  managed_count: number;
  incomplete_count: number;
  external_count: number;
  active_label: string | null;
  detail: string;
  remediation?: string;
}

export interface CaBundleReadinessItem {
  state: RuntimeReadinessState;
  certificate_count: number;
  detail: string;
  remediation?: string;
}

export interface OnboardingStatus {
  app_version: string;
  needs_onboarding: boolean;
  has_saved_settings: boolean;
  onboarding_completed: boolean;
  data_root: string;
  metadata_dir: string;
  data_root_missing: boolean;
  data_root_inspection: DataRootInspection;
  existing_root_detected: boolean;
  helper: HelperStatus;
  prerequisites: PrerequisiteCheck[];
  port_conflicts: PortConflictReport[];
  runtimes: RuntimeReadinessItem[];
  ca_bundle: CaBundleReadinessItem;
  detected_archives_count: number;
  setup_warnings: string[];
}

export interface OnboardingCompleteResult {
  settings: AppSettings;
  marker: DataRootMarker;
  inspection: DataRootInspection;
  discovered_runtimes_count: number;
  incomplete_runtimes_count: number;
  helper: HelperStatus;
}

export interface NginxBuildInfo {
  runtime_id: string | null;
  install_dir: string;
  nginx_exe: string;
  conf_dir: string;
  version: string;
  valid: boolean;
  issues: string[];
}

export interface NginxInstallation {
  id: string;
  version: string;
  install_dir: string;
  source: string;
  is_default: boolean;
  info: NginxBuildInfo;
}

export interface NginxValidationReport {
  valid: boolean;
  conf_path: string;
  output: string;
}

export interface NginxLogResult {
  log_kind: string;
  file_path: string;
  lines: string[];
  truncated: boolean;
}
