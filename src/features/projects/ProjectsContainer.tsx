import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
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
  openProjectInEditor,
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
  ProjectCreateProgressEvent,
  ProjectDetailView,
  ProjectDiscoveryReport,
  ProjectServerStatus,
  ProjectSummaryView,
} from "../../types/projects";
import {
  defaultCreationSteps,
  type CreatedProjectSummary,
  type CreationPhase,
  type CreationStepItem,
  type WizardSubmitPayload,
} from "./ProjectCreateWizard";
import { ProjectsPanel } from "./ProjectsPanel";

interface ProjectsContainerProps {
  bridgeAvailable: boolean;
  dataRoot: string;
  apachePort: number;
  phpOverview: PhpOverview | null;
  composerOverview: ComposerOverview | null;
  mysqlOverview: MysqlOverview | null;
  apacheInstalled?: boolean;
  nginxInstalled?: boolean;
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
  nginxInstalled = false,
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
  const [createPhase, setCreatePhase] = useState<CreationPhase>("form");
  const [creatingName, setCreatingName] = useState("");
  const [createProgressSteps, setCreateProgressSteps] = useState<CreationStepItem[]>([]);
  const [createError, setCreateError] = useState<string | null>(null);
  const [createdProject, setCreatedProject] = useState<CreatedProjectSummary | null>(null);

  useEffect(() => {
    if (!bridgeAvailable) return;
    let unlisten: (() => void) | undefined;
    void listen<ProjectCreateProgressEvent>(
      "localdev://project-create-progress",
      (event) => {
        const ev = event.payload;
        if (!ev || typeof ev.step !== "number") return;
        setCreateProgressSteps((prev) => {
          const base = prev.length > 0 ? prev : defaultCreationSteps("8.4", false);
          return base.map((item) => {
            if (ev.stage === "failed") {
              if (item.step === ev.step) {
                return { ...item, status: "failed", detail: ev.message };
              }
              return item;
            }
            if (item.step < ev.step) {
              return { ...item, status: "done" };
            }
            if (item.step === ev.step) {
              return {
                ...item,
                status: ev.stage === "done" ? "done" : "running",
                detail: ev.detail ?? item.detail,
              };
            }
            return item;
          });
        });
      },
    ).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [bridgeAvailable]);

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
    const phpMatch = phpRuntimes.find((r) => r.id === payload.request.php_runtime_id);
    setCreatingName(payload.request.name);
    setCreateError(null);
    setCreatedProject(null);
    setCreateProgressSteps(defaultCreationSteps(phpMatch?.version ?? "8.4", payload.provisionDb));
    setCreatePhase("creating");
    setBusy(true);

    try {
      const created = await createLaravelProject(payload.request);

      setCreateProgressSteps((prev) =>
        prev.map((s) =>
          s.step <= 2
            ? { ...s, status: "done" }
            : s.step === 3
              ? { ...s, status: "running" }
              : s,
        ),
      );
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
        // Default SQLite: create database.sqlite, configure .env, and run initial migrations.
        await configureProjectSqlite(created.project.id, true);
      }

      setCreateProgressSteps((prev) =>
        prev.map((s) =>
          s.step <= 3
            ? { ...s, status: "done" }
            : s.step === 4
              ? { ...s, status: "running" }
              : s,
        ),
      );

      let hostsEntryActive = false;
      if (apacheInstalled && payload.configureVhost && payload.domain) {
        try {
          await syncProjectVhost({
            project_id: created.project.id,
            domain: payload.domain,
            enabled: true,
          });
          const detail = await getProjectDetail(created.project.id);
          hostsEntryActive = detail.summary.domain_state === "Active";
        } catch {
          hostsEntryActive = false;
        }
      }

      let liveUrl: string | null = null;
      if (!hostsEntryActive) {
        // Always start the loopback project server if the .test hosts entry isn't active yet
        // so clicking Open works immediately with zero UAC friction.
        try {
          const srv = await startProjectServer(created.project.id);
          liveUrl = srv.url ?? null;
        } catch {
          liveUrl = null;
        }
      } else if (payload.domain) {
        liveUrl =
          apachePort === 80
            ? `http://${payload.domain}/`
            : `http://${payload.domain}:${apachePort}/`;
      }

      const siteNote =
        nginxInstalled || apacheInstalled
          ? hostsEntryActive && payload.domain
            ? `Ready at ${payload.domain}`
            : liveUrl
              ? `Running locally at ${liveUrl}`
              : "Project files ready"
          : liveUrl
            ? `Running locally at ${liveUrl}`
            : "Project files ready";

      setCreateProgressSteps((prev) =>
        prev.map((s) => (s.step === 4 ? { ...s, status: "done", detail: siteNote } : s)),
      );
      setCreatedProject({
        id: created.project.id,
        name: created.project.name,
        domain: payload.domain,
        url: liveUrl,
      });
      setCreatePhase("ready");
      onNotify(`Created "${created.project.name}" — ${siteNote}.`);
      await refresh();
    } catch (e) {
      const msg = fmtErr(e);
      setCreateError(msg);
      setCreateProgressSteps((prev) => {
        const hasFailed = prev.some((s) => s.status === "failed");
        if (hasFailed) return prev;
        return prev.map((s) => (s.status === "running" ? { ...s, status: "failed", detail: msg } : s));
      });
      setCreatePhase("error");
    } finally {
      setBusy(false);
    }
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
      createPhase={createPhase}
      creatingName={creatingName}
      createProgressSteps={createProgressSteps}
      createError={createError}
      createdProject={createdProject}
      onResetCreate={() => {
        setCreatePhase("form");
        setCreateError(null);
        setCreatedProject(null);
        setCreateProgressSteps([]);
      }}
      onOpenCreatedEditor={(projectId) => {
        void runBusy(async () => {
          await openProjectInEditor(projectId, "vscode");
        });
      }}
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
