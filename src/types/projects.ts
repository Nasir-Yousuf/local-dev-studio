import type { DomainState, VirtualHostApplyResult } from "./ipc";

export type ProjectHealthStatus =
  | "unknown"
  | "healthy"
  | "incomplete_install"
  | "missing_env"
  | "missing_app_key"
  | "php_incompatible"
  | "missing_extensions"
  | "runtime_missing"
  | "directory_missing"
  | "db_missing"
  | "invalid_project"
  | "untrusted_path"
  | "error";

export type CompatibilityStatus =
  | "compatible"
  | "warning"
  | "missing_requirement"
  | "incompatible";

export interface CompatibilityCheck {
  id: string;
  label: string;
  status: CompatibilityStatus;
  message: string;
  remediation: string | null;
}

export interface CompatibilityReport {
  overall: CompatibilityStatus;
  php_runtime_id: string | null;
  php_version: string | null;
  checks: CompatibilityCheck[];
}

export interface DatabaseIndicators {
  connection: string | null;
  host: string | null;
  port: string | null;
  database: string | null;
  username: string | null;
  has_password: boolean;
  is_mysql_like: boolean;
}

export interface ProjectDiscoveryReport {
  root_path: string;
  canonical_root_key: string;
  suggested_name: string;
  is_laravel_project: boolean;
  has_composer_json: boolean;
  composer_json_valid: boolean;
  has_composer_lock: boolean;
  has_artisan: boolean;
  artisan_signature_valid: boolean;
  has_vendor_autoload: boolean;
  has_public_dir: boolean;
  has_public_index: boolean;
  has_env_file: boolean;
  has_env_example: boolean;
  has_app_key: boolean;
  has_storage_logs_dir: boolean;
  has_bootstrap_app: boolean;
  has_legacy_http_kernel: boolean;
  laravel_requirement: string | null;
  laravel_installed_version: string | null;
  php_requirement: string | null;
  php_lock_requirement: string | null;
  required_extensions: string[];
  composer_runtime_requirement: string | null;
  apache_document_root: string | null;
  apache_docroot_compatible: boolean;
  apache_docroot_note: string | null;
  database: DatabaseIndicators;
  health_status: ProjectHealthStatus;
  warnings: string[];
  issues: string[];
}

export interface ProjectDbRow {
  id: string;
  name: string;
  root_path: string;
  canonical_root_key: string;
  project_type: string;
  laravel_version: string | null;
  php_requirement: string | null;
  php_runtime_id: string | null;
  composer_runtime_id: string | null;
  domain: string | null;
  serve_mode: "apache" | "artisan";
  vhost_id: string | null;
  mysql_instance_id: string | null;
  db_name: string | null;
  db_user: string | null;
  db_credential_ref: string | null;
  health_status: ProjectHealthStatus;
  last_health_check_at: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface ProjectSummaryView {
  id: string;
  name: string;
  root_path: string;
  project_type: string;
  laravel_version: string | null;
  php_requirement: string | null;
  php_runtime_id: string | null;
  composer_runtime_id: string | null;
  domain: string | null;
  effective_url: string | null;
  vhost_id: string | null;
  vhost_enabled: boolean;
  domain_state: DomainState | null;
  domain_detail: string | null;
  mysql_instance_id: string | null;
  db_name: string | null;
  db_user: string | null;
  has_db_credential: boolean;
  health_status: ProjectHealthStatus;
  last_health_check_at: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface LaravelLogFile {
  name: string;
  size_bytes: number;
  modified_at: string | null;
}

export interface LaravelLogTailResult {
  filename: string;
  file_size_bytes: number;
  total_lines_scanned: number;
  offset_from_end: number;
  lines: string[];
  has_more: boolean;
  truncated: boolean;
}

export interface ProjectDetailView {
  summary: ProjectSummaryView;
  discovery: ProjectDiscoveryReport;
  compatibility: CompatibilityReport;
  log_files: LaravelLogFile[];
}

export interface ProjectRegisterRequest {
  id?: string | null;
  name: string;
  root_path: string;
  php_runtime_id?: string | null;
  composer_runtime_id?: string | null;
}

export interface CreateLaravelProjectRequest {
  id?: string | null;
  name: string;
  folder_name: string;
  parent_dir?: string | null;
  laravel_version?: string | null;
  stability?: string | null;
  php_runtime_id: string;
  composer_runtime_id?: string | null;
}

export interface CreateLaravelProjectResult {
  project: ProjectDbRow;
  discovery: ProjectDiscoveryReport;
}

export interface ProjectSyncVhostRequest {
  project_id: string;
  domain: string;
  enabled: boolean;
}

export interface ProjectUnregisterRequest {
  project_id: string;
  remove_vhost: boolean;
  remove_credential: boolean;
}

export interface ProjectUnregisterResult {
  project_id: string;
  removed_name: string;
  vhost_removed: boolean;
  vhost_backup_path: string | null;
  credential_removed: boolean;
  note: string;
}

export interface ProjectHealthCheckResult {
  project_id: string;
  health_status: ProjectHealthStatus;
  discovery: ProjectDiscoveryReport;
  compatibility: CompatibilityReport;
  http_status_code: number | null;
  detail: string;
}

export type ArtisanAction =
  | { action: "about" }
  | { action: "route_list"; json?: boolean }
  | { action: "migrate_status" }
  | { action: "migrate"; confirmed: boolean }
  | { action: "migrate_fresh"; confirmed: boolean }
  | { action: "db_wipe"; confirmed: boolean }
  | { action: "migrate_refresh"; confirmed: boolean }
  | { action: "migrate_reset"; confirmed: boolean }
  | { action: "config_clear" }
  | { action: "cache_clear" }
  | { action: "route_clear" }
  | { action: "view_clear" }
  | { action: "optimize_clear" }
  | { action: "schedule_run" }
  | { action: "key_generate"; confirmed: boolean }
  | { action: "db_seed"; confirmed: boolean };

export interface DetectedEditor {
  id: string;
  name: string;
  executable_path: string;
}

export interface ErrorExplanation {
  matched: boolean;
  rule_id: string | null;
  title: string;
  explanation: string;
  likely_cause: string;
  remediation: string;
  target_section: string | null;
  remediation_label: string | null;
}

export interface DatabaseSnapshotResult {
  kind: "sqlite" | "mysql" | string;
  backup_path: string;
  size_bytes: number;
  backup_id: string | null;
}

export interface EnvDbSyncStatus {
  state: "matches" | "out_of_sync" | "unlinked";
  mismatches: string[];
  mysql_instance_id: string | null;
  db_host: string | null;
  db_port: number | null;
  db_name: string | null;
  db_user: string | null;
  has_credential: boolean;
}

export interface ProjectServerLogEntry {
  seq: number;
  stream: string;
  text: string;
}

export interface ProjectCreateProgressEvent {
  project_name: string;
  step: number;
  total: number;
  stage: "running" | "done" | "failed";
  message: string;
  detail?: string | null;
}

export interface ProjectServerLogsResult {
  project_id: string;
  running: boolean;
  lines: string[];
  entries?: ProjectServerLogEntry[];
  last_seq?: number;
}

export interface ArtisanExecutionResult {
  action: string;
  php_exe: string;
  project_root: string;
  exit_code: number | null;
  succeeded: boolean;
  duration_ms: number;
  stdout_lines: string[];
  stderr_lines: string[];
}

export interface EnvEntryView {
  key: string;
  value: string;
  is_secret: boolean;
  masked: boolean;
  line_number: number;
  quoted: string | null;
}

export interface EnvView {
  file_path: string;
  sha256: string;
  entries: EnvEntryView[];
  line_ending: string;
}

export interface EnvEdit {
  key: string;
  value: string;
  remove?: boolean;
}

export interface EnvDiffLine {
  kind: "add" | "modify" | "remove";
  key: string;
  before: string | null;
  after: string | null;
  is_secret: boolean;
}

export interface EnvDiffPreview {
  file_path: string;
  current_sha256: string;
  changes: EnvDiffLine[];
  has_changes: boolean;
}

export interface EnvApplyResult {
  file_path: string;
  backup_path: string | null;
  new_sha256: string;
  applied_changes: number;
}

export interface DbProvisionPreview {
  project_id: string;
  mysql_instance_id: string;
  db_name: string;
  db_user: string;
  db_host: string;
  db_port: number;
  credential_ref: string;
  privileges: string;
  env_preview: EnvDiffPreview | null;
}

export interface DbProvisionResult {
  project_id: string;
  db_name: string;
  db_user: string;
  db_host: string;
  credential_ref: string;
  database_created: boolean;
  user_created: boolean;
  privileges_granted: boolean;
  credential_stored: boolean;
  env_updated: boolean;
  env_backup_path: string | null;
  warnings: string[];
}

export type SyncVhostResponse = VirtualHostApplyResult;

export interface ProjectServerStatus {
  project_id: string;
  mode: string;
  running: boolean;
  state: string;
  port: number | null;
  url: string | null;
  pid: number | null;
  last_error: string | null;
}

export interface SqliteConfigureResult {
  db_path: string;
  created_file: boolean;
  env_updated: boolean;
  env_backup_path: string | null;
  env_created_from_example: boolean;
}
