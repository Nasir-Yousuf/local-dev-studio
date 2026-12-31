import { tauriInvoke } from "./client";
import type { VirtualHostApplyResult } from "../types/ipc";
import type {
  ArtisanAction,
  ArtisanExecutionResult,
  CreateLaravelProjectRequest,
  CreateLaravelProjectResult,
  DatabaseSnapshotResult,
  DbProvisionPreview,
  DbProvisionResult,
  DetectedEditor,
  EnvApplyResult,
  EnvDbSyncStatus,
  EnvDiffPreview,
  EnvEdit,
  EnvView,
  ErrorExplanation,
  LaravelLogFile,
  LaravelLogTailResult,
  ProjectDbRow,
  ProjectDetailView,
  ProjectDiscoveryReport,
  ProjectHealthCheckResult,
  ProjectRegisterRequest,
  ProjectServerLogsResult,
  ProjectServerStatus,
  ProjectSummaryView,
  ProjectSyncVhostRequest,
  ProjectUnregisterRequest,
  ProjectUnregisterResult,
  SqliteConfigureResult,
} from "../types/projects";

export async function listProjects(): Promise<ProjectSummaryView[]> {
  return tauriInvoke<ProjectSummaryView[]>("project_list");
}

export async function discoverProject(path: string): Promise<ProjectDiscoveryReport> {
  return tauriInvoke<ProjectDiscoveryReport>("project_discover", { path });
}

export async function registerProject(request: ProjectRegisterRequest): Promise<ProjectDbRow> {
  return tauriInvoke<ProjectDbRow>("project_register", { request });
}

export async function getProjectDetail(projectId: string): Promise<ProjectDetailView> {
  return tauriInvoke<ProjectDetailView>("project_get_detail", { projectId });
}

export async function createLaravelProject(
  request: CreateLaravelProjectRequest,
  taskId: string | null = null,
): Promise<CreateLaravelProjectResult> {
  return tauriInvoke<CreateLaravelProjectResult>("project_create", { request, taskId });
}

export async function renameProject(projectId: string, name: string): Promise<ProjectDbRow> {
  return tauriInvoke<ProjectDbRow>("project_rename", { projectId, name });
}

export async function updateProjectRuntimes(
  projectId: string,
  phpRuntimeId: string | null,
  composerRuntimeId: string | null,
): Promise<ProjectDbRow> {
  return tauriInvoke<ProjectDbRow>("project_update_runtimes", {
    projectId,
    phpRuntimeId,
    composerRuntimeId,
  });
}

export async function syncProjectVhost(
  request: ProjectSyncVhostRequest,
): Promise<VirtualHostApplyResult> {
  return tauriInvoke<VirtualHostApplyResult>("project_sync_vhost", { request });
}

export async function setProjectEnabled(
  projectId: string,
  enabled: boolean,
): Promise<VirtualHostApplyResult> {
  return tauriInvoke<VirtualHostApplyResult>("project_set_enabled", { projectId, enabled });
}

export async function checkProjectHealth(projectId: string): Promise<ProjectHealthCheckResult> {
  return tauriInvoke<ProjectHealthCheckResult>("project_check_health", { projectId });
}

export async function unregisterProject(
  request: ProjectUnregisterRequest,
): Promise<ProjectUnregisterResult> {
  return tauriInvoke<ProjectUnregisterResult>("project_unregister", { request });
}

export async function previewKeyGenerate(projectId: string): Promise<EnvDiffPreview> {
  return tauriInvoke<EnvDiffPreview>("project_artisan_preview_key_generate", { projectId });
}

export async function runProjectArtisan(
  projectId: string,
  action: ArtisanAction,
  taskId: string | null = null,
  snapshotBeforeRun?: boolean,
): Promise<ArtisanExecutionResult> {
  return tauriInvoke<ArtisanExecutionResult>("project_artisan_run", {
    projectId,
    action,
    taskId,
    snapshotBeforeRun: snapshotBeforeRun ?? null,
  });
}

export async function listProjectLogs(projectId: string): Promise<LaravelLogFile[]> {
  return tauriInvoke<LaravelLogFile[]>("project_list_logs", { projectId });
}

export async function readProjectLogTail(
  projectId: string,
  filename: string,
  maxLines = 200,
  offsetFromEnd = 0,
): Promise<LaravelLogTailResult> {
  return tauriInvoke<LaravelLogTailResult>("project_read_logs", {
    projectId,
    filename,
    maxLines,
    offsetFromEnd,
  });
}

export async function readProjectEnv(
  projectId: string,
  revealKeys: string[] = [],
): Promise<EnvView> {
  return tauriInvoke<EnvView>("project_env_read", { projectId, revealKeys });
}

export async function previewProjectEnvUpdate(
  projectId: string,
  edits: EnvEdit[],
): Promise<EnvDiffPreview> {
  return tauriInvoke<EnvDiffPreview>("project_env_preview_update", { projectId, edits });
}

export async function applyProjectEnvUpdate(
  projectId: string,
  expectedSha256: string,
  edits: EnvEdit[],
  confirmed: boolean,
): Promise<EnvApplyResult> {
  return tauriInvoke<EnvApplyResult>("project_env_apply_update", {
    request: {
      project_id: projectId,
      expected_sha256: expectedSha256,
      edits,
      confirmed,
    },
  });
}

export async function previewProjectDbProvision(
  projectId: string,
  mysqlInstanceId: string,
  dbName: string,
  dbUser: string,
  dbHost = "127.0.0.1",
): Promise<DbProvisionPreview> {
  return tauriInvoke<DbProvisionPreview>("project_provision_db_preview", {
    projectId,
    mysqlInstanceId,
    dbName,
    dbUser,
    dbHost,
  });
}

export async function applyProjectDbProvision(
  projectId: string,
  mysqlInstanceId: string,
  dbName: string,
  dbUser: string,
  dbHost: string,
  updateEnv: boolean,
  expectedEnvSha256: string | null,
  confirmed: boolean,
): Promise<DbProvisionResult> {
  return tauriInvoke<DbProvisionResult>("project_provision_db_apply", {
    request: {
      project_id: projectId,
      mysql_instance_id: mysqlInstanceId,
      db_name: dbName,
      db_user: dbUser,
      db_host: dbHost,
      update_env: updateEnv,
      expected_env_sha256: expectedEnvSha256,
      confirmed,
    },
  });
}

export async function openProjectFolder(projectId: string): Promise<void> {
  return tauriInvoke<void>("project_open_folder", { projectId });
}

export async function openProjectTerminal(projectId: string): Promise<void> {
  return tauriInvoke<void>("project_open_terminal", { projectId });
}

export async function openProjectInBrowser(url: string): Promise<void> {
  return tauriInvoke<void>("project_open_in_browser", { url });
}

export async function configureProjectSqlite(
  projectId: string,
  runMigrations = true,
): Promise<SqliteConfigureResult> {
  return tauriInvoke<SqliteConfigureResult>("project_configure_sqlite", {
    projectId,
    runMigrations,
  });
}

export async function startProjectServer(projectId: string): Promise<ProjectServerStatus> {
  return tauriInvoke<ProjectServerStatus>("project_server_start", { projectId });
}

export async function stopProjectServer(projectId: string): Promise<ProjectServerStatus> {
  return tauriInvoke<ProjectServerStatus>("project_server_stop", { projectId });
}

export async function restartProjectServer(projectId: string): Promise<ProjectServerStatus> {
  return tauriInvoke<ProjectServerStatus>("project_server_restart", { projectId });
}

export async function getProjectServerStatus(projectId: string): Promise<ProjectServerStatus> {
  return tauriInvoke<ProjectServerStatus>("project_server_status", { projectId });
}

export async function listProjectServers(): Promise<ProjectServerStatus[]> {
  return tauriInvoke<ProjectServerStatus[]>("project_list_servers");
}

export async function runProjectPhpInfo(
  projectId: string,
  flag: "version" | "modules",
): Promise<ArtisanExecutionResult> {
  return tauriInvoke<ArtisanExecutionResult>("project_run_php_info", { projectId, flag });
}

export async function runProjectTerminalArtisan(
  projectId: string,
  args: string[],
): Promise<ArtisanExecutionResult> {
  return tauriInvoke<ArtisanExecutionResult>("project_terminal_artisan", { projectId, args });
}

export async function runProjectTerminalComposer(
  projectId: string,
  args: string[],
): Promise<ArtisanExecutionResult> {
  return tauriInvoke<ArtisanExecutionResult>("project_terminal_composer", { projectId, args });
}

export async function fixPhpLaravelExtensions(
  runtimeId: string,
  extraExtensions: string[] = [],
): Promise<void> {
  await tauriInvoke<unknown>("php_fix_laravel_extensions", {
    runtimeId,
    extraExtensions: extraExtensions.length > 0 ? extraExtensions : null,
  });
}

export async function getProjectServerLogs(
  projectId: string,
): Promise<ProjectServerLogsResult> {
  return tauriInvoke<ProjectServerLogsResult>("project_get_server_logs", { projectId });
}

export async function listInstalledEditors(): Promise<DetectedEditor[]> {
  return tauriInvoke<DetectedEditor[]>("editor_list_installed");
}

export async function openProjectInEditor(projectId: string, editorId: string): Promise<void> {
  return tauriInvoke<void>("project_open_in_editor", { projectId, editorId });
}

export async function explainErrorText(text: string): Promise<ErrorExplanation> {
  return tauriInvoke<ErrorExplanation>("diagnostics_explain_error", { text });
}

export async function snapshotProjectDatabase(
  projectId: string,
): Promise<DatabaseSnapshotResult> {
  return tauriInvoke<DatabaseSnapshotResult>("project_snapshot_database", { projectId });
}

export async function getProjectEnvDbSyncStatus(
  projectId: string,
): Promise<EnvDbSyncStatus> {
  return tauriInvoke<EnvDbSyncStatus>("project_env_db_sync_status", { projectId });
}

export async function previewProjectEnvSync(projectId: string): Promise<EnvDiffPreview> {
  return tauriInvoke<EnvDiffPreview>("project_env_sync_preview", { projectId });
}

export async function applyProjectEnvSync(
  projectId: string,
  expectedSha256: string,
  confirmed: boolean,
): Promise<EnvApplyResult> {
  return tauriInvoke<EnvApplyResult>("project_env_sync_apply", {
    projectId,
    expectedSha256,
    confirmed,
  });
}
