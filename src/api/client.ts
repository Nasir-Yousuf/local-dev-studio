import { invoke } from "@tauri-apps/api/core";
import type {
  ApacheConfigSettings,
  ApacheConfigUpdateResult,
  ApacheDiagnostics,
  ApacheLogResult,
  ApacheOverview,
  ApiError,
  AppSettings,
  AvailableRuntimeOffer,
  BackupRecord,
  CaBundleImportResult,
  CaBundleInfo,
  ComposerAction,
  ComposerConfigSettings,
  ComposerConfigUpdateResult,
  ComposerExecutionResult,
  ComposerInstallation,
  ComposerOverview,
  CoreBundleInstallResult,
  DatabaseInfo,
  DataRootInspection,
  DetectedArchive,
  DoctorSnapshot,
  DomainCheckResult,
  DomainStatusView,
  ExtensionToggle,
  FastCgiValidationReport,
  HostsApplyResult,
  HostsBackupRow,
  HostsDiffPreview,
  HostsEntry,
  ImportRuntimeRequest,
  IniUpdateResult,
  InstallComposerRequest,
  LogTailResult,
  MysqlConfigSettings,
  MysqlIdentityProbe,
  MysqlInstanceSummary,
  MysqlLogResult,
  MysqlOverview,
  MysqlUserInfo,
  NginxInstallation,
  NginxLogResult,
  NginxValidationReport,
  OfficialVendorGuide,
  OnboardingCompleteResult,
  OnboardingStatus,
  PhpCliSelection,
  PhpMyAdminStatus,
  PhpOverview,
  PortConflictReport,
  ProcessDiagnostics,
  ProcessSummary,
  QuickInstallResult,
  RecoveryOutcome,
  RecoveryReport,
  RuntimeMetadata,
  StackOperationReport,
  StackStatus,
  ValidationReport,
  VirtualHostApplyResult,
  VirtualHostDbRow,
  VirtualHostSpec,
} from "../types/ipc";

type TauriWindow = Window & {
  __TAURI_INTERNALS__?: {
    invoke?: unknown;
  };
};

function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof (window as TauriWindow).__TAURI_INTERNALS__?.invoke === "function"
  );
}

export function hasTauriBridge(): boolean {
  return isTauriRuntime();
}

export function createBridgeUnavailableError(): ApiError {
  return {
    code: "PREREQUISITE_MISSING",
    message: "Tauri native bridge is unavailable in browser preview mode.",
    remediation:
      "Launch LocalDev Studio via the desktop app (`npm run tauri dev` or the installed executable) to run this action.",
    retryable: false,
  };
}

export async function tauriInvoke<T>(
  cmd: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (!hasTauriBridge()) {
    throw createBridgeUnavailableError();
  }
  return invoke<T>(cmd, args);
}

export async function openDataRootFolder(): Promise<void> {
  return tauriInvoke<void>("system_open_data_root");
}

export async function openProjectsRootFolder(projectId: string | null = null): Promise<void> {
  return tauriInvoke<void>("system_open_projects_root", { projectId });
}

export async function openSystemTerminal(projectId: string | null = null): Promise<void> {
  return tauriInvoke<void>("system_open_terminal", { projectId });
}

export async function getSettings(): Promise<AppSettings> {
  return tauriInvoke<AppSettings>("settings_get");
}

export async function updateSettings(settings: AppSettings): Promise<AppSettings> {
  return tauriInvoke<AppSettings>("settings_update", { settings });
}

export async function getOnboardingStatus(): Promise<OnboardingStatus> {
  return tauriInvoke<OnboardingStatus>("onboarding_get_status");
}

export async function inspectDataRoot(path: string): Promise<DataRootInspection> {
  return tauriInvoke<DataRootInspection>("onboarding_inspect_data_root", { path });
}

export async function completeOnboarding(
  dataRoot: string,
  useExisting: boolean,
): Promise<OnboardingCompleteResult> {
  return tauriInvoke<OnboardingCompleteResult>("onboarding_complete", {
    dataRoot,
    useExisting,
  });
}

export async function getDoctorSnapshot(): Promise<DoctorSnapshot> {
  return tauriInvoke<DoctorSnapshot>("system_get_doctor");
}

export async function getPortConflicts(): Promise<PortConflictReport[]> {
  return tauriInvoke<PortConflictReport[]>("system_get_port_conflicts");
}

export async function readAppLogTail(maxLines = 200): Promise<LogTailResult> {
  return tauriInvoke<LogTailResult>("logs_read_app_tail", { maxLines });
}

export async function openApprovedExternalUrl(url: string): Promise<void> {
  return tauriInvoke<void>("system_open_official_url", { url });
}

export async function listProcesses(): Promise<ProcessSummary[]> {
  return tauriInvoke<ProcessSummary[]>("process_list");
}

export async function getProcessDiagnostics(
  processId: string,
): Promise<ProcessDiagnostics> {
  return tauriInvoke<ProcessDiagnostics>("process_get_diagnostics", { processId });
}

export async function startProcess(processId: string): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("process_start", { processId });
}

export async function stopProcess(processId: string): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("process_stop", { processId });
}

export async function restartProcess(processId: string): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("process_restart", { processId });
}

export async function clearProcessOutput(processId: string): Promise<void> {
  return tauriInvoke<void>("process_clear_output", { processId });
}

export async function getVendorGuides(): Promise<OfficialVendorGuide[]> {
  return tauriInvoke<OfficialVendorGuide[]>("runtime_get_vendor_guides");
}

export async function listRuntimes(): Promise<RuntimeMetadata[]> {
  return tauriInvoke<RuntimeMetadata[]>("runtime_list");
}

export async function detectDownloads(): Promise<DetectedArchive[]> {
  return tauriInvoke<DetectedArchive[]>("runtime_detect_downloads");
}

export async function fetchOfficialOffers(): Promise<AvailableRuntimeOffer[]> {
  return tauriInvoke<AvailableRuntimeOffer[]>("runtime_fetch_official_offers");
}

export async function downloadAndInstallRuntime(
  offer: AvailableRuntimeOffer,
  confirmed: boolean,
): Promise<QuickInstallResult> {
  return tauriInvoke<QuickInstallResult>("runtime_download_and_install", {
    offer,
    confirmed,
  });
}

export async function installCoreBundle(
  confirmed: boolean,
): Promise<CoreBundleInstallResult> {
  return tauriInvoke<CoreBundleInstallResult>("runtime_install_core_bundle", {
    confirmed,
  });
}

export async function quickSetupMysql(
  runtimeId: string,
  port: number | null = null,
): Promise<MysqlInstanceSummary> {
  return tauriInvoke<MysqlInstanceSummary>("mysql_quick_setup", {
    runtimeId,
    port,
  });
}

export async function importDetectedArchive(
  archivePath: string,
  allowUnverified: boolean,
): Promise<QuickInstallResult> {
  return tauriInvoke<QuickInstallResult>("runtime_import_detected_archive", {
    archivePath,
    allowUnverified,
  });
}

export async function importRuntimeArchive(
  request: ImportRuntimeRequest,
): Promise<RuntimeMetadata> {
  return tauriInvoke<RuntimeMetadata>("runtime_import_archive", { request });
}

export async function validateRuntime(runtimeId: string): Promise<ValidationReport> {
  return tauriInvoke<ValidationReport>("runtime_validate", { runtimeId });
}

export async function removeRuntime(runtimeId: string): Promise<void> {
  return tauriInvoke<void>("runtime_remove", { runtimeId });
}

export async function recoverInterruptedImports(): Promise<RecoveryReport> {
  return tauriInvoke<RecoveryReport>("runtime_recover_interrupted");
}

export async function discoverRuntimesFromDisk(): Promise<RuntimeMetadata[]> {
  return tauriInvoke<RuntimeMetadata[]>("runtime_discover_from_disk");
}

export async function listPhpInstallations(): Promise<PhpOverview> {
  return tauriInvoke<PhpOverview>("php_list_installations");
}

export async function setDefaultCliPhp(
  runtimeId: string | null,
): Promise<PhpCliSelection | null> {
  return tauriInvoke<PhpCliSelection | null>("php_set_default_cli", { runtimeId });
}

export async function readManagedPhpIni(
  runtimeId: string,
): Promise<Record<string, string>> {
  return tauriInvoke<Record<string, string>>("php_read_managed_ini", { runtimeId });
}

export async function updateManagedPhpIni(
  runtimeId: string,
  directives: Record<string, string>,
  extToggles: ExtensionToggle[],
): Promise<IniUpdateResult> {
  return tauriInvoke<IniUpdateResult>("php_update_managed_ini", {
    runtimeId,
    directives,
    extToggles,
  });
}

export async function listComposerInstallations(): Promise<ComposerOverview> {
  return tauriInvoke<ComposerOverview>("composer_list_installations");
}

export async function installComposerPhar(
  request: InstallComposerRequest,
): Promise<ComposerInstallation> {
  return tauriInvoke<ComposerInstallation>("composer_install_phar", { request });
}

export async function setDefaultComposer(
  composerId: string | null,
): Promise<string | null> {
  return tauriInvoke<string | null>("composer_set_default", { composerId });
}

export async function readComposerConfig(): Promise<ComposerConfigSettings> {
  return tauriInvoke<ComposerConfigSettings>("composer_read_config");
}

export async function updateComposerConfig(
  config: ComposerConfigSettings,
): Promise<ComposerConfigUpdateResult> {
  return tauriInvoke<ComposerConfigUpdateResult>("composer_update_config", { config });
}

export async function runComposerAction(
  action: ComposerAction,
  workingDir: string | null = null,
  explicitComposerId: string | null = null,
  explicitPhpRuntimeId: string | null = null,
  taskId: string | null = null,
): Promise<ComposerExecutionResult> {
  return tauriInvoke<ComposerExecutionResult>("composer_run_action", {
    action,
    workingDir,
    explicitComposerId,
    explicitPhpRuntimeId,
    taskId,
  });
}

export async function cancelComposerAction(taskId: string): Promise<boolean> {
  return tauriInvoke<boolean>("composer_cancel_action", { taskId });
}

export async function listTasks(
  limit: number | null = null,
): Promise<import("../types/ipc").TaskSnapshot[]> {
  return tauriInvoke<import("../types/ipc").TaskSnapshot[]>("task_list", { limit });
}

export async function cancelTask(taskId: string): Promise<boolean> {
  return tauriInvoke<boolean>("task_cancel", { taskId });
}

export async function listApacheInstallations(): Promise<ApacheOverview> {
  return tauriInvoke<ApacheOverview>("apache_list_installations");
}

export async function getApacheDiagnostics(): Promise<ApacheDiagnostics> {
  return tauriInvoke<ApacheDiagnostics>("apache_get_diagnostics");
}

export async function setActiveApacheVersion(
  runtimeId: string | null,
): Promise<string | null> {
  return tauriInvoke<string | null>("apache_set_active_version", { runtimeId });
}

export async function validateApacheConfig(): Promise<ApacheConfigUpdateResult> {
  return tauriInvoke<ApacheConfigUpdateResult>("apache_validate_config");
}

export async function updateApacheConfig(
  config: ApacheConfigSettings,
): Promise<ApacheConfigUpdateResult> {
  return tauriInvoke<ApacheConfigUpdateResult>("apache_update_config", { config });
}

export async function validateApacheFastCgi(
  phpRuntimeId: string,
  fcgidModulePath: string | null = null,
): Promise<FastCgiValidationReport> {
  return tauriInvoke<FastCgiValidationReport>("apache_validate_fastcgi", {
    phpRuntimeId,
    fcgidModulePath,
  });
}

export async function startApache(): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("apache_start");
}

export async function stopApache(): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("apache_stop");
}

export async function restartApache(): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("apache_restart");
}

export async function reloadApache(): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("apache_reload");
}

export async function getApacheLogs(
  logKind: "error" | "access",
  maxLines = 200,
): Promise<ApacheLogResult> {
  return tauriInvoke<ApacheLogResult>("apache_get_logs", { logKind, maxLines });
}

export async function listMysqlInstallations(): Promise<MysqlOverview> {
  return tauriInvoke<MysqlOverview>("mysql_list_installations");
}

export async function setActiveMysqlRuntime(
  runtimeId: string | null,
): Promise<string | null> {
  return tauriInvoke<string | null>("mysql_set_active_runtime", { runtimeId });
}

export async function createMysqlInstance(
  runtimeId: string,
  instanceId: string,
  bindAddress: string,
  port: number,
): Promise<MysqlInstanceSummary> {
  return tauriInvoke<MysqlInstanceSummary>("mysql_create_instance", {
    runtimeId,
    instanceId,
    bindAddress,
    port,
  });
}

export async function initializeMysqlInstance(
  instanceId: string,
): Promise<{ instance_id: string; data_dir: string; temp_password_captured: boolean }> {
  return tauriInvoke("mysql_initialize_instance", { instanceId });
}

export async function updateMysqlConfig(
  instanceId: string,
  config: MysqlConfigSettings,
): Promise<{ config_path: string; backup_path: string | null; validation_output: string }> {
  return tauriInvoke("mysql_update_config", { instanceId, config });
}

export async function startMysql(instanceId: string): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("mysql_start", { instanceId });
}

export async function getMysqlRootPassword(instanceId: string | null = null): Promise<string> {
  return tauriInvoke<string>("mysql_get_root_password", { instanceId });
}

export async function stopMysql(instanceId: string): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("mysql_stop", { instanceId });
}

export async function testMysqlConnection(
  instanceId: string,
): Promise<MysqlIdentityProbe> {
  return tauriInvoke<MysqlIdentityProbe>("mysql_test_connection", { instanceId });
}

export async function listMysqlDatabases(
  instanceId: string,
): Promise<DatabaseInfo[]> {
  return tauriInvoke<DatabaseInfo[]>("mysql_list_databases", { instanceId });
}

export async function createMysqlDatabase(
  instanceId: string,
  dbName: string,
): Promise<void> {
  return tauriInvoke<void>("mysql_create_database", { instanceId, dbName });
}

export async function dropMysqlDatabase(
  instanceId: string,
  dbName: string,
  confirmName: string,
): Promise<void> {
  return tauriInvoke<void>("mysql_drop_database", { instanceId, dbName, confirmName });
}

export async function listMysqlUsers(
  instanceId: string,
): Promise<MysqlUserInfo[]> {
  return tauriInvoke<MysqlUserInfo[]>("mysql_list_users", { instanceId });
}

export async function createMysqlUser(
  instanceId: string,
  username: string,
  host: string,
  password: string,
): Promise<void> {
  return tauriInvoke<void>("mysql_create_user", { instanceId, username, host, password });
}

export async function grantMysqlDatabase(
  instanceId: string,
  username: string,
  host: string,
  dbName: string,
): Promise<void> {
  return tauriInvoke<void>("mysql_grant_database", { instanceId, username, host, dbName });
}

export async function updateMysqlUserPassword(
  instanceId: string,
  username: string,
  host: string,
  newPassword: string,
): Promise<void> {
  return tauriInvoke<void>("mysql_update_user_password", { instanceId, username, host, newPassword });
}

export async function deleteMysqlUser(
  instanceId: string,
  username: string,
  host: string,
): Promise<void> {
  return tauriInvoke<void>("mysql_delete_user", { instanceId, username, host });
}

export async function listMysqlBackups(
  instanceId: string,
): Promise<BackupRecord[]> {
  return tauriInvoke<BackupRecord[]>("mysql_list_backups", { instanceId });
}

export async function createMysqlBackup(
  instanceId: string,
  databaseName: string | null,
  notes: string | null = null,
): Promise<BackupRecord> {
  return tauriInvoke<BackupRecord>("mysql_create_backup", { instanceId, databaseName, notes });
}

export async function restoreMysqlBackup(
  instanceId: string,
  backupId: string,
  preRestoreDatabase: string | null = null,
): Promise<BackupRecord | null> {
  return tauriInvoke<BackupRecord | null>("mysql_restore_backup", {
    instanceId,
    backupId,
    preRestoreDatabase,
  });
}

export async function getMysqlLogs(
  instanceId: string,
  maxLines = 200,
): Promise<MysqlLogResult> {
  return tauriInvoke<MysqlLogResult>("mysql_get_logs", { instanceId, maxLines });
}

export async function inspectCaBundle(): Promise<CaBundleInfo> {
  return tauriInvoke<CaBundleInfo>("php_inspect_ca_bundle");
}

export async function importCaBundle(
  sourcePath: string,
  expectedSha256: string | null = null,
): Promise<CaBundleImportResult> {
  return tauriInvoke<CaBundleImportResult>("php_import_ca_bundle", {
    sourcePath,
    expectedSha256,
  });
}

export async function wireCaBundle(runtimeId: string): Promise<IniUpdateResult> {
  return tauriInvoke<IniUpdateResult>("php_wire_ca_bundle", { runtimeId });
}

export async function listApacheVhosts(): Promise<VirtualHostDbRow[]> {
  return tauriInvoke<VirtualHostDbRow[]>("apache_list_vhosts");
}

export async function upsertApacheVhost(
  spec: VirtualHostSpec,
): Promise<VirtualHostApplyResult> {
  return tauriInvoke<VirtualHostApplyResult>("apache_upsert_vhost", { spec });
}

export async function setApacheVhostEnabled(
  id: string,
  enabled: boolean,
): Promise<VirtualHostApplyResult> {
  return tauriInvoke<VirtualHostApplyResult>("apache_set_vhost_enabled", { id, enabled });
}

export async function removeApacheVhost(id: string): Promise<string | null> {
  return tauriInvoke<string | null>("apache_remove_vhost", { id });
}

export async function getStackStatus(): Promise<StackStatus> {
  return tauriInvoke<StackStatus>("stack_get_status");
}

export async function recoverStackProcesses(): Promise<RecoveryOutcome[]> {
  return tauriInvoke<RecoveryOutcome[]>("stack_recover_processes");
}

export async function startStackAll(): Promise<StackOperationReport> {
  return tauriInvoke<StackOperationReport>("stack_start_all");
}

export async function stopStackAll(): Promise<StackOperationReport> {
  return tauriInvoke<StackOperationReport>("stack_stop_all");
}

export async function quitAppWithMode(
  mode: "stop_all" | "leave_running",
): Promise<StackOperationReport | null> {
  return tauriInvoke<StackOperationReport | null>("app_quit_with_mode", { mode });
}

export async function listDomains(): Promise<DomainStatusView[]> {
  return tauriInvoke<DomainStatusView[]>("domain_list");
}

export async function previewHostsDiff(
  desiredEntries: HostsEntry[] | null = null,
): Promise<HostsDiffPreview> {
  return tauriInvoke<HostsDiffPreview>("domain_preview_hosts_diff", { desiredEntries });
}

export async function previewHostsBackupRestore(backupId: string): Promise<HostsDiffPreview> {
  return tauriInvoke<HostsDiffPreview>("domain_preview_backup_restore", { backupId });
}

export async function applyHostsDiff(
  expectedHostsSha256: string,
  entries: HostsEntry[],
  confirmed: boolean,
): Promise<HostsApplyResult> {
  return tauriInvoke<HostsApplyResult>("domain_apply_hosts_diff", {
    request: {
      expected_hosts_sha256: expectedHostsSha256,
      entries,
      confirmed,
    },
  });
}

export async function removeManagedHosts(
  expectedHostsSha256: string,
  confirmed: boolean,
): Promise<HostsApplyResult> {
  return tauriInvoke<HostsApplyResult>("domain_remove_managed_hosts", {
    expectedHostsSha256,
    confirmed,
  });
}

export async function listHostsBackups(): Promise<HostsBackupRow[]> {
  return tauriInvoke<HostsBackupRow[]>("domain_list_hosts_backups");
}

export async function checkDomainResolution(id: string): Promise<DomainCheckResult> {
  return tauriInvoke<DomainCheckResult>("domain_check_resolution", { id });
}

export async function setDomainIpv6(
  id: string,
  includeIpv6: boolean,
): Promise<VirtualHostDbRow> {
  return tauriInvoke<VirtualHostDbRow>("domain_set_ipv6", { id, includeIpv6 });
}

export async function getPhpMyAdminStatus(): Promise<PhpMyAdminStatus> {
  return tauriInvoke<PhpMyAdminStatus>("phpmyadmin_get_status");
}

export async function installPhpMyAdmin(confirmed: boolean): Promise<PhpMyAdminStatus> {
  return tauriInvoke<PhpMyAdminStatus>("phpmyadmin_install", { confirmed });
}

export async function startPhpMyAdmin(): Promise<PhpMyAdminStatus> {
  return tauriInvoke<PhpMyAdminStatus>("phpmyadmin_start");
}

export async function stopPhpMyAdmin(): Promise<PhpMyAdminStatus> {
  return tauriInvoke<PhpMyAdminStatus>("phpmyadmin_stop");
}

export async function openPhpMyAdminInChrome(): Promise<PhpMyAdminStatus> {
  return tauriInvoke<PhpMyAdminStatus>("phpmyadmin_open_in_chrome");
}

export interface BundledErrorEvent {
  errors: string[];
  remediation: string;
}

export interface BundledProvisionReport {
  manifest_found: boolean;
  provisioned: string[];
  skipped: string[];
  errors: string[];
}

export async function retryBundledProvision(): Promise<BundledProvisionReport> {
  return tauriInvoke<BundledProvisionReport>("bundled_retry_provision");
}

export async function listNginxInstallations(): Promise<NginxInstallation[]> {
  return tauriInvoke<NginxInstallation[]>("nginx_list_installations");
}

export async function startNginx(): Promise<ProcessSummary> {
  return tauriInvoke<ProcessSummary>("nginx_start");
}

export async function stopNginx(): Promise<void> {
  return tauriInvoke<void>("nginx_stop");
}

export async function reloadNginx(): Promise<string> {
  return tauriInvoke<string>("nginx_reload");
}

export async function validateNginxConfig(): Promise<NginxValidationReport> {
  return tauriInvoke<NginxValidationReport>("nginx_validate_config");
}

export async function getNginxLogs(
  logKind: "error" | "access",
  maxLines = 200,
): Promise<NginxLogResult> {
  return tauriInvoke<NginxLogResult>("nginx_get_logs", { logKind, maxLines });
}
