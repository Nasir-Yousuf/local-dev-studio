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
  | "INTERNAL_ERROR";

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
