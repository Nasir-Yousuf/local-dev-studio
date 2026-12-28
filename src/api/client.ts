import { invoke } from "@tauri-apps/api/core";
import type {
  ApacheConfigSettings,
  ApacheConfigUpdateResult,
  ApacheDiagnostics,
  ApacheLogResult,
  ApacheOverview,
  AppSettings,
  ComposerAction,
  ComposerConfigSettings,
  ComposerConfigUpdateResult,
  ComposerExecutionResult,
  ComposerInstallation,
  ComposerOverview,
  DetectedArchive,
  DoctorSnapshot,
  ExtensionToggle,
  FastCgiValidationReport,
  ImportRuntimeRequest,
  IniUpdateResult,
  InstallComposerRequest,
  LogTailResult,
  OfficialVendorGuide,
  PhpCliSelection,
  PhpOverview,
  PortConflictReport,
  ProcessDiagnostics,
  ProcessSummary,
  RecoveryReport,
  RuntimeMetadata,
  ValidationReport,
} from "../types/ipc";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function hasTauriBridge(): boolean {
  return isTauriRuntime();
}

export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("settings_get");
}

export async function updateSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>("settings_update", { settings });
}

export async function getDoctorSnapshot(): Promise<DoctorSnapshot> {
  return invoke<DoctorSnapshot>("system_get_doctor");
}

export async function getPortConflicts(): Promise<PortConflictReport[]> {
  return invoke<PortConflictReport[]>("system_get_port_conflicts");
}

export async function readAppLogTail(maxLines = 200): Promise<LogTailResult> {
  return invoke<LogTailResult>("logs_read_app_tail", { maxLines });
}

export async function openApprovedExternalUrl(url: string): Promise<void> {
  return invoke<void>("system_open_official_url", { url });
}

export async function listProcesses(): Promise<ProcessSummary[]> {
  return invoke<ProcessSummary[]>("process_list");
}

export async function getProcessDiagnostics(
  processId: string,
): Promise<ProcessDiagnostics> {
  return invoke<ProcessDiagnostics>("process_get_diagnostics", { processId });
}

export async function startProcess(processId: string): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("process_start", { processId });
}

export async function stopProcess(processId: string): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("process_stop", { processId });
}

export async function restartProcess(processId: string): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("process_restart", { processId });
}

export async function clearProcessOutput(processId: string): Promise<void> {
  return invoke<void>("process_clear_output", { processId });
}

export async function getVendorGuides(): Promise<OfficialVendorGuide[]> {
  return invoke<OfficialVendorGuide[]>("runtime_get_vendor_guides");
}

export async function listRuntimes(): Promise<RuntimeMetadata[]> {
  return invoke<RuntimeMetadata[]>("runtime_list");
}

export async function detectDownloads(): Promise<DetectedArchive[]> {
  return invoke<DetectedArchive[]>("runtime_detect_downloads");
}

export async function importRuntimeArchive(
  request: ImportRuntimeRequest,
): Promise<RuntimeMetadata> {
  return invoke<RuntimeMetadata>("runtime_import_archive", { request });
}

export async function validateRuntime(runtimeId: string): Promise<ValidationReport> {
  return invoke<ValidationReport>("runtime_validate", { runtimeId });
}

export async function removeRuntime(runtimeId: string): Promise<void> {
  return invoke<void>("runtime_remove", { runtimeId });
}

export async function recoverInterruptedImports(): Promise<RecoveryReport> {
  return invoke<RecoveryReport>("runtime_recover_interrupted");
}

export async function discoverRuntimesFromDisk(): Promise<RuntimeMetadata[]> {
  return invoke<RuntimeMetadata[]>("runtime_discover_from_disk");
}

export async function listPhpInstallations(): Promise<PhpOverview> {
  return invoke<PhpOverview>("php_list_installations");
}

export async function setDefaultCliPhp(
  runtimeId: string | null,
): Promise<PhpCliSelection | null> {
  return invoke<PhpCliSelection | null>("php_set_default_cli", { runtimeId });
}

export async function readManagedPhpIni(
  runtimeId: string,
): Promise<Record<string, string>> {
  return invoke<Record<string, string>>("php_read_managed_ini", { runtimeId });
}

export async function updateManagedPhpIni(
  runtimeId: string,
  directives: Record<string, string>,
  extToggles: ExtensionToggle[],
): Promise<IniUpdateResult> {
  return invoke<IniUpdateResult>("php_update_managed_ini", {
    runtimeId,
    directives,
    extToggles,
  });
}

export async function listComposerInstallations(): Promise<ComposerOverview> {
  return invoke<ComposerOverview>("composer_list_installations");
}

export async function installComposerPhar(
  request: InstallComposerRequest,
): Promise<ComposerInstallation> {
  return invoke<ComposerInstallation>("composer_install_phar", { request });
}

export async function setDefaultComposer(
  composerId: string | null,
): Promise<string | null> {
  return invoke<string | null>("composer_set_default", { composerId });
}

export async function readComposerConfig(): Promise<ComposerConfigSettings> {
  return invoke<ComposerConfigSettings>("composer_read_config");
}

export async function updateComposerConfig(
  config: ComposerConfigSettings,
): Promise<ComposerConfigUpdateResult> {
  return invoke<ComposerConfigUpdateResult>("composer_update_config", { config });
}

export async function runComposerAction(
  action: ComposerAction,
  workingDir: string | null = null,
  explicitComposerId: string | null = null,
  explicitPhpRuntimeId: string | null = null,
): Promise<ComposerExecutionResult> {
  return invoke<ComposerExecutionResult>("composer_run_action", {
    action,
    workingDir,
    explicitComposerId,
    explicitPhpRuntimeId,
  });
}

export async function listApacheInstallations(): Promise<ApacheOverview> {
  return invoke<ApacheOverview>("apache_list_installations");
}

export async function getApacheDiagnostics(): Promise<ApacheDiagnostics> {
  return invoke<ApacheDiagnostics>("apache_get_diagnostics");
}

export async function setActiveApacheVersion(
  runtimeId: string | null,
): Promise<string | null> {
  return invoke<string | null>("apache_set_active_version", { runtimeId });
}

export async function validateApacheConfig(): Promise<ApacheConfigUpdateResult> {
  return invoke<ApacheConfigUpdateResult>("apache_validate_config");
}

export async function updateApacheConfig(
  config: ApacheConfigSettings,
): Promise<ApacheConfigUpdateResult> {
  return invoke<ApacheConfigUpdateResult>("apache_update_config", { config });
}

export async function validateApacheFastCgi(
  phpRuntimeId: string,
  fcgidModulePath: string | null = null,
): Promise<FastCgiValidationReport> {
  return invoke<FastCgiValidationReport>("apache_validate_fastcgi", {
    phpRuntimeId,
    fcgidModulePath,
  });
}

export async function startApache(): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("apache_start");
}

export async function stopApache(): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("apache_stop");
}

export async function restartApache(): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("apache_restart");
}

export async function reloadApache(): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("apache_reload");
}

export async function getApacheLogs(
  logKind: "error" | "access",
  maxLines = 200,
): Promise<ApacheLogResult> {
  return invoke<ApacheLogResult>("apache_get_logs", { logKind, maxLines });
}
