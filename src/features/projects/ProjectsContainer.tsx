import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { cancelTask, createBridgeUnavailableError, listTasks } from "../../api/client";
import {
  applyProjectDbProvision,
  applyProjectEnvUpdate,
  checkProjectHealth,
  configureProjectSqlite,
  createLaravelProject,
  discoverProject,
  getProjectDetail,
  listProjectServers,
  listProjects,
  openProjectFolder,
  openProjectInBrowser,
  openProjectTerminal,
  previewKeyGenerate,
  previewProjectDbProvision,
  previewProjectEnvUpdate,
  readProjectEnv,
  readProjectLogTail,
  registerProject,
  restartProjectServer,
  runProjectArtisan,
  setProjectEnabled,
  startProjectServer,
  stopProjectServer,
  syncProjectVhost,
  unregisterProject,
  updateProjectRuntimes,
} from "../../api/projects";
import type { ApiError, ComposerOverview, MysqlOverview, PhpOverview, TaskSnapshot } from "../../types/ipc";
import type {
  ArtisanExecutionResult,
  DbProvisionPreview,
  EnvApplyResult,
  EnvDiffPreview,
  EnvView,
  LaravelLogTailResult,
  ProjectDetailView,
  ProjectDiscoveryReport,
  ProjectServerStatus,
  ProjectSummaryView,
} from "../../types/projects";
import type { WizardSubmitPayload } from "./ProjectCreateWizard";
import { ProjectsPanel } from "./ProjectsPanel";

interface ProjectsContainerProps {
  bridgeAvailable: boolean;
  dataRoot: string;
  apachePort: number;
  phpOverview: PhpOverview | null;
  composerOverview: ComposerOverview | null;
  mysqlOverview: MysqlOverview | null;
  apacheInstalled?: boolean;
  autoOpenCreateKey?: number;
  onAutoOpenHandled?: () => void;
  onProjectsChanged?: (
    projects: ProjectSummaryView[],
    servers: Record<string, ProjectServerStatus>,
  ) => void;
  initialProjectId?: string | null;
  onInitialProjectHandled?: () => void;
  onNotify: (msg: string) => void;
  onError: (msg: string) => void;
  onGoToRuntimes?: () => void;
  onInstallCoreBundle?: () => Promise<void>;
}

function fmtErr(err: unknown): string {
  if (typeof err === "object" && err !== null && "message" in err) {
    const e = err as ApiError;
    return e.remediation ? `${e.message} ${e.remediation}` : e.message;
  }
  return String(err);
}

export function ProjectsContainer({
  bridgeAvailable,
  dataRoot,
  apachePort,
  phpOverview,
  composerOverview,
  mysqlOverview,
  apacheInstalled = false,
  autoOpenCreateKey = 0,
  onAutoOpenHandled,
  onProjectsChanged,
  initialProjectId = null,
  onInitialProjectHandled,
  onNotify,
  onError,
  onGoToRuntimes,
  onInstallCoreBundle,
}: ProjectsContainerProps) {
  const [projects, setProjects] = useState<ProjectSummaryView[]>([]);
  const [servers, setServers] = useState<Record<string, ProjectServerStatus>>({});
  const [tasks, setTasks] = useState<TaskSnapshot[]>([]);
  const [selectedDetail, setSelectedDetail] = useState<ProjectDetailView | null>(null);
  const [importDiscovery, setImportDiscovery] = useState<ProjectDiscoveryReport | null>(null);
  const [envView, setEnvView] = useState<EnvView | null>(null);
  const [envPreview, setEnvPreview] = useState<EnvDiffPreview | null>(null);
  const [envLastApply, setEnvLastApply] = useState<EnvApplyResult | null>(null);
  const [dbPreview, setDbPreview] = useState<DbProvisionPreview | null>(null);
  const [artisanResult, setArtisanResult] = useState<ArtisanExecutionResult | null>(null);
  const [logTail, setLogTail] = useState<LaravelLogTailResult | null>(null);
  const [busy, setBusy] = useState(false);

  async function refresh() {
    if (!bridgeAvailable) return;
    try {
      const [list, taskList, srvList] = await Promise.all([
        listProjects(),
        listTasks(50),
        listProjectServers(),
      ]);
      setProjects(list);
      setTasks(taskList);
      const map: Record<string, ProjectServerStatus> = {};
      for (const s of srvList) map[s.project_id] = s;
      setServers(map);
      onProjectsChanged?.(list, map);
    } catch (e) {
      onError(fmtErr(e));
    }
  }

  useEffect(() => {
    void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bridgeAvailable]);

  useEffect(() => {
    if (!initialProjectId || !bridgeAvailable) return;
    void runBusy(async () => {
      await reloadDetail(initialProjectId);
      onInitialProjectHandled?.();
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialProjectId, bridgeAvailable]);

  async function runBusy(fn: () => Promise<void>) {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      onError(fmtErr(e));
    } finally {
      setBusy(false);
    }
  }

  async function reloadDetail(projectId: string) {
    const det = await getProjectDetail(projectId);
    setSelectedDetail(det);
  }

  const phpRuntimes = (phpOverview?.managed ?? []).map((m) => ({
    id: m.info.runtime_id ?? m.info.version,
    version: m.info.version,
    isNts: m.info.is_nts,
  }));
  const composerIds = (composerOverview?.managed ?? []).map((c) => c.id);
  const mysqlInstIds = (mysqlOverview?.instances ?? []).map((i) => i.id);

  async function handleCreateWizard(payload: WizardSubmitPayload) {
    await runBusy(async () => {
      const created = await createLaravelProject(payload.request);
      if (payload.provisionDb && payload.mysqlInstanceId) {
        const prev = await previewProjectDbProvision(
          created.project.id,
          payload.mysqlInstanceId,
          payload.dbName,
          payload.dbUser,
        );
        await applyProjectDbProvision(
          created.project.id,
          payload.mysqlInstanceId,
          payload.dbName,
          payload.dbUser,
          "127.0.0.1",
          Boolean(prev.env_preview),
          prev.env_preview?.current_sha256 ?? null,
          true,
        );
      } else {
        // Default SQLite: create database.sqlite, configure .env, and run initial migrations!
        await configureProjectSqlite(created.project.id, true);
      }

      if (apacheInstalled && payload.configureVhost && payload.domain) {
        await syncProjectVhost({
          project_id: created.project.id,
          domain: payload.domain,
          enabled: true,
        });
        onNotify(`Created Laravel project "${created.project.name}" with ${payload.domain}.`);
      } else {
        // No Apache installed yet: automatically start loopback dev server so it works immediately!
        try {
          const srv = await startProjectServer(created.project.id);
          onNotify(
            `Created "${created.project.name}"${srv.url ? ` — running at ${srv.url}` : ""}.`,
          );
        } catch {
          onNotify(
            `Created Laravel project "${created.project.name}". Click Start to run locally.`,
          );
        }
      }
      await refresh();
    });
  }

  return (
    <ProjectsPanel
      projects={projects}
      tasks={tasks}
      dataRoot={dataRoot}
      apachePort={apachePort}
      phpRuntimes={phpRuntimes}
      composerRuntimeIds={composerIds}
      mysqlInstanceIds={mysqlInstIds}
      selectedDetail={selectedDetail}
      importDiscovery={importDiscovery}
      envView={envView}
      envPreview={envPreview}
      envLastApply={envLastApply}
      dbPreview={dbPreview}
      artisanResult={artisanResult}
      logTail={logTail}
      servers={servers}
      autoOpenCreateKey={autoOpenCreateKey}
      onAutoOpenHandled={onAutoOpenHandled}
      busy={busy}
      onSelectProject={(id) =>
        void runBusy(async () => {
          setEnvView(null);
          setEnvPreview(null);
          setEnvLastApply(null);
          setDbPreview(null);
          setArtisanResult(null);
          setLogTail(null);
          await reloadDetail(id);
        })
      }
      onClearSelection={() => setSelectedDetail(null)}
      onPickFolder={async () => {
        if (!bridgeAvailable) {
          onError(fmtErr(createBridgeUnavailableError()));
          return null;
        }
        const picked = await openDialog({ directory: true, multiple: false });
        return typeof picked === "string" ? picked : null;
      }}
      onInspectImport={(path) =>
        void runBusy(async () => {
          setImportDiscovery(await discoverProject(path));
        })
      }
      onRegisterImport={(req) =>
        void runBusy(async () => {
          const row = await registerProject(req);
          setImportDiscovery(null);
          onNotify(`Registered "${row.name}" (read-only import).`);
          await refresh();
        })
      }
      onCreateWizardSubmit={(payload) => void handleCreateWizard(payload)}
      onCheckHealth={(id) =>
        void runBusy(async () => {
          const hc = await checkProjectHealth(id);
          onNotify(hc.detail);
          await refresh();
          await reloadDetail(id);
        })
      }
      onOpenFolder={(id) => void runBusy(() => openProjectFolder(id))}
      onOpenTerminal={(id) => void runBusy(() => openProjectTerminal(id))}
      onOpenInBrowser={(url) => void runBusy(() => openProjectInBrowser(url))}
      onStartServer={(id) =>
        void runBusy(async () => {
          const srv = await startProjectServer(id);
          onNotify(
            srv.url ? `Dev server running at ${srv.url} (loopback only).` : "Dev server started.",
          );
          await refresh();
        })
      }
      onStopServer={(id) =>
        void runBusy(async () => {
          await stopProjectServer(id);
          onNotify("Stopped Laravel dev server.");
          await refresh();
        })
      }
      onRestartServer={(id) =>
        void runBusy(async () => {
          const srv = await restartProjectServer(id);
          onNotify(srv.url ? `Dev server restarted at ${srv.url}.` : "Dev server restarted.");
          await refresh();
        })
      }
      onConfigureSqlite={(id, runMigrations) =>
        void runBusy(async () => {
          const res = await configureProjectSqlite(id, runMigrations);
          onNotify(
            `Configured SQLite (${res.created_file ? "created database.sqlite" : "kept existing DB"}${runMigrations ? ", ran migrations" : ""}).`,
          );
          await refresh();
          await reloadDetail(id);
        })
      }
      onUpdateRuntimes={(id, phpId, compId) =>
        void runBusy(async () => {
          await updateProjectRuntimes(id, phpId, compId);
          onNotify("Updated project runtime selection (global defaults unchanged).");
          await refresh();
          await reloadDetail(id);
        })
      }
      onSyncVhost={(id, domain, enabled) =>
        void runBusy(async () => {
          await syncProjectVhost({ project_id: id, domain, enabled });
          onNotify(`Apache VirtualHost saved for ${domain}. Sync hosts under Local Domains.`);
          await refresh();
          await reloadDetail(id);
        })
      }
      onToggleEnabled={(id, enabled) =>
        void runBusy(async () => {
          await setProjectEnabled(id, enabled);
          onNotify(enabled ? "Project VirtualHost enabled." : "Project VirtualHost disabled.");
          await refresh();
          await reloadDetail(id);
        })
      }
      onPreviewDb={(id, instId, dbName, dbUser) =>
        void runBusy(async () => {
          setDbPreview(await previewProjectDbProvision(id, instId, dbName, dbUser));
        })
      }
      onApplyDb={(id, preview, updateEnv) =>
        void runBusy(async () => {
          const res = await applyProjectDbProvision(
            id,
            preview.mysql_instance_id,
            preview.db_name,
            preview.db_user,
            preview.db_host,
            updateEnv && Boolean(preview.env_preview),
            preview.env_preview?.current_sha256 ?? null,
            true,
          );
          setDbPreview(null);
          onNotify(`Provisioned DB "${res.db_name}" and scoped user "${res.db_user}".`);
          await refresh();
          await reloadDetail(id);
        })
      }
      onRunArtisan={(id, action, snapshotBeforeRun) =>
        void runBusy(async () => {
          const res = await runProjectArtisan(id, action, null, snapshotBeforeRun);
          setArtisanResult(res);
          onNotify(`artisan ${res.action} exited with code ${res.exit_code ?? "?"}.`);
          setTasks(await listTasks(50));
        })
      }
      onPreviewKeyGenerate={(id) =>
        void runBusy(async () => {
          setEnvPreview(await previewKeyGenerate(id));
          if (!envView) setEnvView(await readProjectEnv(id));
        })
      }
      onLoadEnv={(id, reveal) =>
        void runBusy(async () => {
          setEnvView(await readProjectEnv(id, reveal));
        })
      }
      onPreviewEnv={(id, edits) =>
        void runBusy(async () => {
          setEnvPreview(await previewProjectEnvUpdate(id, edits));
        })
      }
      onApplyEnv={(id, sha, edits, confirmed) =>
        void runBusy(async () => {
          const res = await applyProjectEnvUpdate(id, sha, edits, confirmed);
          setEnvLastApply(res);
          setEnvPreview(null);
          setEnvView(await readProjectEnv(id, []));
          onNotify(`Updated .env (${res.applied_changes} change(s), backup saved).`);
        })
      }
      onClearEnvPreview={() => setEnvPreview(null)}
      onReadLog={(id, filename, offset) =>
        void runBusy(async () => {
          setLogTail(await readProjectLogTail(id, filename, 200, offset));
        })
      }
      onUnregister={(id, removeVhost, removeCred) =>
        void runBusy(async () => {
          const res = await unregisterProject({
            project_id: id,
            remove_vhost: removeVhost,
            remove_credential: removeCred,
          });
          setSelectedDetail(null);
          onNotify(res.note);
          await refresh();
        })
      }
      onRefreshTasks={() => void refresh()}
      onCancelTask={(taskId) =>
        void runBusy(async () => {
          await cancelTask(taskId);
          setTasks(await listTasks(50));
        })
      }
      onGoToRuntimes={onGoToRuntimes}
      onInstallCoreBundle={onInstallCoreBundle}
      onNotify={onNotify}
      onError={onError}
    />
  );
}
