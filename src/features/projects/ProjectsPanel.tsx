import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FolderGit2,
  FolderOpen,
  Play,
  Plus,
  Search,
  Square,
  Terminal,
  Upload,
  XCircle,
} from "lucide-react";
import type { TaskSnapshot } from "../../types/ipc";
import type {
  ArtisanAction,
  ArtisanExecutionResult,
  DbProvisionPreview,
  EnvApplyResult,
  EnvDiffPreview,
  EnvEdit,
  EnvView,
  LaravelLogTailResult,
  ProjectDetailView as ProjectDetailData,
  ProjectDiscoveryReport,
  ProjectHealthStatus,
  ProjectRegisterRequest,
  ProjectServerStatus,
  ProjectSummaryView,
} from "../../types/projects";
import { ProjectCreateWizard, type WizardSubmitPayload } from "./ProjectCreateWizard";
import { ProjectDetailView } from "./ProjectDetailView";
import { ProjectImportModal } from "./ProjectImportModal";
import { TaskDrawer } from "./TaskDrawer";

interface ProjectsPanelProps {
  projects: ProjectSummaryView[];
  tasks: TaskSnapshot[];
  dataRoot: string;
  apachePort: number;
  phpRuntimes: { id: string; version: string; isNts: boolean }[];
  composerRuntimeIds: string[];
  mysqlInstanceIds: string[];
  selectedDetail: ProjectDetailData | null;
  importDiscovery: ProjectDiscoveryReport | null;
  envView: EnvView | null;
  envPreview: EnvDiffPreview | null;
  envLastApply: EnvApplyResult | null;
  dbPreview: DbProvisionPreview | null;
  artisanResult: ArtisanExecutionResult | null;
  logTail: LaravelLogTailResult | null;
  servers?: Record<string, ProjectServerStatus>;
  busy: boolean;
  onSelectProject: (projectId: string) => void;
  onClearSelection: () => void;
  onPickFolder: () => Promise<string | null>;
  onInspectImport: (path: string) => void;
  onRegisterImport: (req: ProjectRegisterRequest) => void;
  onCreateWizardSubmit: (payload: WizardSubmitPayload) => void;
  onCheckHealth: (id: string) => void;
  onOpenFolder: (id: string) => void;
  onOpenTerminal: (id: string) => void;
  onOpenInBrowser?: (url: string) => void;
  onStartServer?: (id: string) => void;
  onStopServer?: (id: string) => void;
  onRestartServer?: (id: string) => void;
  onConfigureSqlite?: (id: string, runMigrations: boolean) => void;
  onUpdateRuntimes: (id: string, phpId: string | null, compId: string | null) => void;
  onSyncVhost: (id: string, domain: string, enabled: boolean) => void;
  onToggleEnabled: (id: string, enabled: boolean) => void;
  onPreviewDb: (id: string, instId: string, dbName: string, dbUser: string) => void;
  onApplyDb: (id: string, preview: DbProvisionPreview, updateEnv: boolean) => void;
  onRunArtisan: (id: string, action: ArtisanAction) => void;
  onGoToRuntimes?: () => void;
  onInstallCoreBundle?: () => Promise<void>;
  onPreviewKeyGenerate: (id: string) => void;
  onLoadEnv: (id: string, revealKeys: string[]) => void;
  onPreviewEnv: (id: string, edits: EnvEdit[]) => void;
  onApplyEnv: (id: string, expectedSha256: string, edits: EnvEdit[], confirmed: boolean) => void;
  onClearEnvPreview: () => void;
  onReadLog: (id: string, filename: string, offset: number) => void;
  onUnregister: (id: string, removeVhost: boolean, removeCred: boolean) => void;
  onRefreshTasks: () => void;
  onCancelTask: (taskId: string) => void;
}

function HealthBadge({ status }: { status: ProjectHealthStatus }) {
  if (status === "healthy") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-2.5 w-2.5" /> Healthy
      </span>
    );
  }
  if (status === "unknown" || status === "missing_app_key" || status === "missing_env") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-2.5 w-2.5" /> {status.replace(/_/g, " ")}
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded bg-red-50 px-1.5 py-0.5 text-[10px] font-medium text-red-700 dark:bg-red-950/60 dark:text-red-300">
      <XCircle className="h-2.5 w-2.5" /> {status.replace(/_/g, " ")}
    </span>
  );
}

export function ProjectsPanel(props: ProjectsPanelProps) {
  const [query, setQuery] = useState("");
  const [healthFilter, setHealthFilter] = useState<"all" | "healthy" | "attention">("all");
  const [showCreate, setShowCreate] = useState(false);
  const [showImport, setShowImport] = useState(false);
  const [unregTarget, setUnregTarget] = useState<{ id: string; name: string } | null>(null);
  const [removeVhost, setRemoveVhost] = useState(true);
  const [removeCred, setRemoveCred] = useState(false);

  const phpIds = props.phpRuntimes.map((r) => r.id);
  const filtered = props.projects.filter((p) => {
    const matchesQ =
      !query.trim() ||
      p.name.toLowerCase().includes(query.toLowerCase()) ||
      p.root_path.toLowerCase().includes(query.toLowerCase()) ||
      (p.domain ?? "").toLowerCase().includes(query.toLowerCase());
    const matchesHealth =
      healthFilter === "all" ||
      (healthFilter === "healthy" && p.health_status === "healthy") ||
      (healthFilter === "attention" && p.health_status !== "healthy");
    return matchesQ && matchesHealth;
  });

  if (props.selectedDetail) {
    return (
      <div className="space-y-4">
        <ProjectDetailView
          detail={props.selectedDetail}
          phpRuntimeIds={phpIds}
          composerRuntimeIds={props.composerRuntimeIds}
          mysqlInstanceIds={props.mysqlInstanceIds}
          envView={props.envView}
          envPreview={props.envPreview}
          envLastApply={props.envLastApply}
          dbPreview={props.dbPreview}
          artisanResult={props.artisanResult}
          logTail={props.logTail}
          serverStatus={props.servers?.[props.selectedDetail.summary.id] ?? null}
          busy={props.busy}
          onBack={props.onClearSelection}
          onCheckHealth={props.onCheckHealth}
          onOpenFolder={props.onOpenFolder}
          onOpenTerminal={props.onOpenTerminal}
          onOpenInBrowser={props.onOpenInBrowser}
          onStartServer={props.onStartServer}
          onStopServer={props.onStopServer}
          onRestartServer={props.onRestartServer}
          onConfigureSqlite={props.onConfigureSqlite}
          onUpdateRuntimes={props.onUpdateRuntimes}
          onSyncVhost={props.onSyncVhost}
          onToggleEnabled={props.onToggleEnabled}
          onPreviewDb={props.onPreviewDb}
          onApplyDb={props.onApplyDb}
          onRunArtisan={props.onRunArtisan}
          onPreviewKeyGenerate={props.onPreviewKeyGenerate}
          onLoadEnv={props.onLoadEnv}
          onPreviewEnv={props.onPreviewEnv}
          onApplyEnv={props.onApplyEnv}
          onClearEnvPreview={props.onClearEnvPreview}
          onReadLog={props.onReadLog}
          onRequestUnregister={(id, name) => setUnregTarget({ id, name })}
        />
        <TaskDrawer
          tasks={props.tasks}
          busy={props.busy}
          onRefresh={props.onRefreshTasks}
          onCancel={props.onCancelTask}
        />
        {unregTarget && (
          <div
            role="dialog"
            aria-modal="true"
            aria-label="Unregister Project"
            className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4"
          >
            <div className="w-full max-w-md space-y-3 rounded border border-slate-300 bg-white p-4 text-xs shadow-lg dark:border-slate-700 dark:bg-slate-900">
              <h2 className="text-sm font-semibold">
                Unregister &ldquo;{unregTarget.name}&rdquo; (Keep Files)?
              </h2>
              <p className="text-slate-600 dark:text-slate-300">
                Your project directory, source files, and MySQL database will{" "}
                <strong>NOT</strong> be deleted.
              </p>
              <label className="flex cursor-pointer items-center gap-1.5 text-[11px]">
                <input
                  type="checkbox"
                  checked={removeVhost}
                  onChange={(e) => setRemoveVhost(e.target.checked)}
                />
                Backup &amp; remove managed Apache VirtualHost config
              </label>
              <label className="flex cursor-pointer items-center gap-1.5 text-[11px]">
                <input
                  type="checkbox"
                  checked={removeCred}
                  onChange={(e) => setRemoveCred(e.target.checked)}
                />
                Remove saved DB credential from Windows Credential Manager
              </label>
              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setUnregTarget(null)}
                  className="rounded border border-slate-300 px-3 py-1 text-[11px] dark:border-slate-600"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  disabled={props.busy}
                  onClick={() => {
                    props.onUnregister(unregTarget.id, removeVhost, removeCred);
                    setUnregTarget(null);
                  }}
                  className="rounded bg-red-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-red-700"
                >
                  Unregister (Keep Files)
                </button>
              </div>
            </div>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="min-w-0 space-y-4">
      <section className="min-w-0 overflow-hidden rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
          <span className="inline-flex shrink-0 items-center gap-1.5 font-semibold">
            <FolderGit2 className="h-3.5 w-3.5" /> Laravel Projects ({props.projects.length})
          </span>
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              disabled={props.busy}
              onClick={() => setShowImport(true)}
              className="inline-flex shrink-0 items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800"
            >
              <Upload className="h-3 w-3" /> Import Existing
            </button>
            <button
              type="button"
              disabled={props.busy}
              onClick={() => setShowCreate(true)}
              className="inline-flex shrink-0 items-center gap-1 rounded bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600"
            >
              <Plus className="h-3 w-3" /> Create Project
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 border-b border-slate-200 bg-slate-50 px-3 py-2 dark:border-slate-800 dark:bg-slate-950">
          <div className="relative min-w-[140px] flex-1">
            <Search className="pointer-events-none absolute left-2 top-1.5 h-3.5 w-3.5 text-slate-400" />
            <input
              aria-label="Search projects"
              type="text"
              placeholder="Search name, path, or domain…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="w-full rounded border border-slate-300 bg-white py-1 pl-7 pr-2 text-[11px] dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          <select
            aria-label="Filter by health"
            value={healthFilter}
            onChange={(e) => setHealthFilter(e.target.value as "all" | "healthy" | "attention")}
            className="shrink-0 rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="all">All health states</option>
            <option value="healthy">Healthy only</option>
            <option value="attention">Needs attention</option>
          </select>
        </div>

        {filtered.length === 0 ? (
          <div className="px-3 py-6 text-center text-[11px] text-slate-500">
            {props.projects.length === 0
              ? "No Laravel projects registered yet. Import an existing project (read-only) or create a new project inside DataRoot\\projects."
              : "No projects match your current search or filter."}
          </div>
        ) : (
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {filtered.map((p) => (
              <div key={p.id} className="space-y-1 px-3 py-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => props.onSelectProject(p.id)}
                      className="font-semibold text-sky-700 hover:underline dark:text-sky-400"
                    >
                      {p.name}
                    </button>
                    <HealthBadge status={p.health_status} />
                    {p.laravel_version && (
                      <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
                        L{p.laravel_version}
                      </code>
                    )}
                    {p.php_runtime_id && (
                      <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
                        {p.php_runtime_id}
                      </code>
                    )}
                    {p.effective_url && (
                      <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
                        {p.effective_url}
                      </code>
                    )}
                    {p.vhost_id && (
                      <span className="text-[10px] text-slate-500">
                        Apache: {p.vhost_enabled ? "enabled" : "disabled"}
                      </span>
                    )}
                    {p.db_name && (
                      <span className="text-[10px] text-slate-500">DB: {p.db_name}</span>
                    )}
                    {props.servers?.[p.id]?.running && props.servers[p.id].url && (
                      <code className="rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                        {props.servers[p.id].url}
                      </code>
                    )}
                  </div>
                  <div className="flex flex-wrap items-center gap-1">
                    {props.servers?.[p.id]?.running ? (
                      <>
                        {props.servers[p.id].url && props.onOpenInBrowser && (
                          <button
                            type="button"
                            onClick={() => props.onOpenInBrowser!(props.servers![p.id].url!)}
                            aria-label={`Open ${p.name} in browser`}
                            className="inline-flex items-center gap-1 rounded bg-sky-600 px-2 py-0.5 text-[10px] font-medium text-white hover:bg-sky-700"
                          >
                            <ExternalLink className="h-2.5 w-2.5" /> Open
                          </button>
                        )}
                        {props.onStopServer && (
                          <button
                            type="button"
                            disabled={props.busy}
                            onClick={() => props.onStopServer!(p.id)}
                            aria-label={`Stop ${p.name}`}
                            className="inline-flex items-center gap-1 rounded border border-red-300 px-2 py-0.5 text-[10px] text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
                          >
                            <Square className="h-2.5 w-2.5" /> Stop
                          </button>
                        )}
                      </>
                    ) : (
                      <>
                        {props.onStartServer && (
                          <button
                            type="button"
                            disabled={props.busy || !p.php_runtime_id}
                            onClick={() => props.onStartServer!(p.id)}
                            aria-label={`Start ${p.name}`}
                            className="inline-flex items-center gap-1 rounded bg-emerald-700 px-2 py-0.5 text-[10px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
                          >
                            <Play className="h-2.5 w-2.5" /> Start
                          </button>
                        )}
                        {p.effective_url && props.onOpenInBrowser && (
                          <button
                            type="button"
                            onClick={() => props.onOpenInBrowser!(p.effective_url!)}
                            aria-label={`Open ${p.name} in browser`}
                            className="inline-flex items-center gap-1 rounded border border-sky-300 px-2 py-0.5 text-[10px] text-sky-700 hover:bg-sky-50 dark:border-sky-800 dark:text-sky-300"
                          >
                            <ExternalLink className="h-2.5 w-2.5" /> Open
                          </button>
                        )}
                      </>
                    )}
                    <button
                      type="button"
                      onClick={() => props.onOpenFolder(p.id)}
                      aria-label={`Open folder for ${p.name}`}
                      className="rounded border border-slate-300 p-1 hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
                    >
                      <FolderOpen className="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      onClick={() => props.onOpenTerminal(p.id)}
                      aria-label={`Open terminal for ${p.name}`}
                      className="rounded border border-slate-300 p-1 hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
                    >
                      <Terminal className="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      onClick={() => props.onSelectProject(p.id)}
                      className="rounded border border-slate-300 px-2 py-0.5 text-[10px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
                    >
                      Manage
                    </button>
                  </div>
                </div>
                <div className="font-mono text-[10px] text-slate-500">{p.root_path}</div>
              </div>
            ))}
          </div>
        )}
      </section>

      <TaskDrawer
        tasks={props.tasks}
        busy={props.busy}
        onRefresh={props.onRefreshTasks}
        onCancel={props.onCancelTask}
      />

      <ProjectCreateWizard
        open={showCreate}
        dataRoot={props.dataRoot}
        apachePort={props.apachePort}
        phpRuntimes={props.phpRuntimes}
        composerRuntimeIds={props.composerRuntimeIds}
        mysqlInstanceIds={props.mysqlInstanceIds}
        busy={props.busy}
        onGoToRuntimes={props.onGoToRuntimes}
        onInstallCoreBundle={props.onInstallCoreBundle}
        onSubmit={(payload) => {
          props.onCreateWizardSubmit(payload);
          setShowCreate(false);
        }}
        onClose={() => setShowCreate(false)}
      />

      <ProjectImportModal
        open={showImport}
        phpRuntimeIds={phpIds}
        composerRuntimeIds={props.composerRuntimeIds}
        discovery={props.importDiscovery}
        busy={props.busy}
        onPickFolder={props.onPickFolder}
        onInspect={props.onInspectImport}
        onRegister={(req) => {
          props.onRegisterImport(req);
          setShowImport(false);
        }}
        onClose={() => setShowImport(false)}
      />
    </div>
  );
}
