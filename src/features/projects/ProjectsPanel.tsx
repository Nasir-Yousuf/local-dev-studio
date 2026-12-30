import { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FolderGit2,
  FolderOpen,
  Play,
  Plus,
  Search,
  SlidersHorizontal,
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
  autoOpenCreateKey?: number;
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
      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-400">
        <CheckCircle2 className="h-2.5 w-2.5" /> Healthy
      </span>
    );
  }
  if (status === "unknown" || status === "missing_app_key" || status === "missing_env") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:text-amber-400">
        <AlertTriangle className="h-2.5 w-2.5" /> {status.replace(/_/g, " ")}
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-rose-500/15 px-1.5 py-0.5 text-[10px] font-medium text-rose-700 dark:text-rose-400">
      <XCircle className="h-2.5 w-2.5" /> {status.replace(/_/g, " ")}
    </span>
  );
}

export function ProjectsPanel(props: ProjectsPanelProps) {
  const [query, setQuery] = useState("");
  const [healthFilter, setHealthFilter] = useState<"all" | "healthy" | "attention">("all");
  const [showFilters, setShowFilters] = useState(false);
  const [showCreate, setShowCreate] = useState(false);
  const [showImport, setShowImport] = useState(false);
  const [unregTarget, setUnregTarget] = useState<{ id: string; name: string } | null>(null);
  const [removeVhost, setRemoveVhost] = useState(true);
  const [removeCred, setRemoveCred] = useState(false);

  useEffect(() => {
    if (props.autoOpenCreateKey && props.autoOpenCreateKey > 0) {
      setShowCreate(true);
    }
  }, [props.autoOpenCreateKey]);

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

  const selectedId = props.selectedDetail?.summary.id ?? null;

  return (
    <div className="min-w-0 space-y-4">
      {/* 3-Pane Master-Detail Layout matching Image 2 */}
      <div className="ld-card grid min-h-[560px] grid-cols-1 overflow-hidden lg:grid-cols-[280px_minmax(0,1fr)]">
        {/* Middle Pane: Searchable Project List */}
        <div
          className={`flex flex-col border-b border-[var(--ld-border)] lg:border-b-0 lg:border-r ${
            props.selectedDetail ? "hidden lg:flex" : "flex"
          }`}
        >
          <div className="flex items-center justify-between gap-2 px-3.5 pb-2 pt-3.5">
            <div className="flex items-center gap-1.5">
              <h2 className="text-[14.5px] font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
                Laravel Projects
              </h2>
              <span className="text-[12px] text-slate-400 dark:text-zinc-500">
                ({props.projects.length})
              </span>
            </div>
            <div className="flex items-center gap-1">
              <button
                type="button"
                aria-label="New Laravel Project"
                disabled={props.busy}
                onClick={() => setShowCreate(true)}
                className="ld-btn h-7 w-7 p-0"
              >
                <Plus className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                aria-label="Toggle filters"
                onClick={() => setShowFilters((v) => !v)}
                className={`ld-btn h-7 w-7 p-0 ${showFilters ? "border-blue-500 text-blue-600" : ""}`}
              >
                <SlidersHorizontal className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div className="space-y-2 border-b border-[var(--ld-border)] px-3.5 pb-3">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
              <input
                aria-label="Search projects"
                type="text"
                placeholder="Search projects..."
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                className="w-full rounded-md border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] py-1.5 pl-8 pr-10 text-[12px]"
              />
              <span className="ld-kbd pointer-events-none absolute right-2 top-1/2 -translate-y-1/2">
                ⌘K
              </span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <select
                aria-label="Filter by health"
                value={healthFilter}
                onChange={(e) => setHealthFilter(e.target.value as "all" | "healthy" | "attention")}
                className="flex-1 rounded-md border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-2 py-1 text-[11px]"
              >
                <option value="all">All health states</option>
                <option value="healthy">Healthy only</option>
                <option value="attention">Needs attention</option>
              </select>
              <button
                type="button"
                disabled={props.busy}
                onClick={() => setShowImport(true)}
                className="ld-btn px-2 py-1 text-[11px]"
              >
                <Upload className="h-3 w-3" /> Import
              </button>
            </div>
          </div>

          <div className="flex-1 divide-y divide-[var(--ld-border)] overflow-y-auto">
            {filtered.length === 0 ? (
              <div className="px-4 py-10 text-center text-[12px] text-slate-500 dark:text-zinc-400">
                {props.projects.length === 0
                  ? "No projects yet. Click + to create or Import an existing folder."
                  : "No projects match your search or filter."}
              </div>
            ) : (
              filtered.map((p) => {
                const srv = props.servers?.[p.id];
                const running = Boolean(srv?.running || p.vhost_enabled);
                const isSelected = selectedId === p.id;
                const urlText = srv?.url ?? p.effective_url ?? (p.domain ? `http://${p.domain}` : p.root_path);
                const phpTag = p.php_runtime_id
                  ? p.php_runtime_id.replace(/^php-/, "PHP ").replace(/-nts$/i, "")
                  : "PHP";
                return (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => props.onSelectProject(p.id)}
                    className={`flex w-full items-start justify-between gap-2 px-3.5 py-2.5 text-left transition cursor-pointer ${
                      isSelected
                        ? "ld-project-row-active"
                        : "hover:bg-[var(--ld-bg-hover)]"
                    }`}
                  >
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="truncate text-[13px] font-semibold text-slate-900 dark:text-zinc-100">
                        {p.name}
                      </div>
                      <div className="truncate text-[11px] text-slate-500 dark:text-zinc-400">
                        {urlText}
                      </div>
                      <div className="pt-0.5">
                        <HealthBadge status={p.health_status} />
                      </div>
                    </div>
                    <div className="flex shrink-0 flex-col items-end gap-1 pt-0.5">
                      <span className="text-[11px] text-slate-500 dark:text-zinc-400">
                        {phpTag}
                      </span>
                      <span className="inline-flex items-center gap-1 text-[10.5px] font-medium">
                        <span
                          className={`h-1.5 w-1.5 rounded-full ${
                            running ? "bg-emerald-500" : "bg-slate-400 dark:bg-zinc-600"
                          }`}
                        />
                        <span className={running ? "text-emerald-600 dark:text-emerald-400" : "text-slate-400 dark:text-zinc-500"}>
                          {running ? "Running" : "Stopped"}
                        </span>
                      </span>
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </div>

        {/* Right Pane: Project Inspector (or helpful empty state) */}
        <div className="min-w-0 p-5">
          {props.selectedDetail ? (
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
          ) : (
            <div className="flex h-full min-h-[420px] flex-col items-center justify-center text-center">
              <FolderGit2 className="mb-3 h-9 w-9 text-slate-300 dark:text-zinc-600" />
              <div className="text-[14px] font-semibold text-slate-800 dark:text-zinc-200">
                {props.projects.length > 0 ? "Select a project to inspect" : "No Laravel projects yet"}
              </div>
              <p className="mt-1 max-w-sm text-[12px] text-slate-500 dark:text-zinc-400">
                {props.projects.length > 0
                  ? "View project details, switch PHP versions, edit .env safely, run Artisan commands, and use the embedded terminal."
                  : "Create a brand-new Laravel project or import an existing local folder (read-only scan)."}
              </p>
              <div className="mt-4 flex flex-wrap items-center justify-center gap-2">
                <button
                  type="button"
                  disabled={props.busy}
                  onClick={() => setShowCreate(true)}
                  className="ld-btn-primary"
                >
                  <Plus className="h-3.5 w-3.5" /> New Laravel Project
                </button>
                <button
                  type="button"
                  disabled={props.busy}
                  onClick={() => setShowImport(true)}
                  className="ld-btn"
                >
                  <Upload className="h-3.5 w-3.5" /> Import Existing
                </button>
              </div>
              {props.projects.length > 0 && (
                <div className="mt-6 flex flex-wrap justify-center gap-2">
                  {filtered.slice(0, 3).map((p) => (
                    <div
                      key={`quick-${p.id}`}
                      className="flex items-center gap-1.5 rounded-md border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-2.5 py-1.5 text-[11px]"
                    >
                      <button
                        type="button"
                        onClick={() => props.onSelectProject(p.id)}
                        className="font-medium hover:text-blue-600 cursor-pointer"
                      >
                        {p.name}
                      </button>
                      {props.servers?.[p.id]?.running ? (
                        <button
                          type="button"
                          aria-label={`Stop ${p.name}`}
                          onClick={() => props.onStopServer?.(p.id)}
                          className="text-rose-500 hover:text-rose-600 cursor-pointer"
                        >
                          <Square className="h-3 w-3" />
                        </button>
                      ) : (
                        <button
                          type="button"
                          aria-label={`Start ${p.name}`}
                          onClick={() => props.onStartServer?.(p.id)}
                          className="text-emerald-600 hover:text-emerald-700 cursor-pointer"
                        >
                          <Play className="h-3 w-3" />
                        </button>
                      )}
                      <button
                        type="button"
                        aria-label={`Open folder for ${p.name}`}
                        onClick={() => props.onOpenFolder(p.id)}
                        className="text-slate-400 hover:text-slate-700 cursor-pointer"
                      >
                        <FolderOpen className="h-3 w-3" />
                      </button>
                      <button
                        type="button"
                        aria-label={`Open terminal for ${p.name}`}
                        onClick={() => props.onOpenTerminal(p.id)}
                        className="text-slate-400 hover:text-slate-700 cursor-pointer"
                      >
                        <Terminal className="h-3 w-3" />
                      </button>
                      {p.effective_url && props.onOpenInBrowser && (
                        <button
                          type="button"
                          aria-label={`Open ${p.name} in browser`}
                          onClick={() => props.onOpenInBrowser!(p.effective_url!)}
                          className="text-slate-400 hover:text-blue-600 cursor-pointer"
                        >
                          <ExternalLink className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      </div>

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
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4 backdrop-blur-sm"
        >
          <div className="ld-card w-full max-w-md space-y-3 p-5 text-xs shadow-xl">
            <h2 className="text-sm font-semibold">
              Unregister &ldquo;{unregTarget.name}&rdquo; (Keep Files)?
            </h2>
            <p className="text-slate-600 dark:text-zinc-300">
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
            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setUnregTarget(null)}
                className="ld-btn"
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
                className="rounded-md bg-rose-600 px-3 py-1.5 text-[11px] font-medium text-white hover:bg-rose-700 cursor-pointer"
              >
                Unregister (Keep Files)
              </button>
            </div>
          </div>
        </div>
      )}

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
