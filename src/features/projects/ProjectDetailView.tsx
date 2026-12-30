import { useState } from "react";
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  Check,
  CheckCircle2,
  Copy,
  Database,
  ExternalLink,
  Folder,
  FolderOpen,
  Globe,
  Lock,
  Play,
  RefreshCw,
  RotateCw,
  Server,
  Square,
  Trash2,
  XCircle,
} from "lucide-react";
import type {
  ArtisanAction,
  ArtisanExecutionResult,
  DbProvisionPreview,
  EnvApplyResult,
  EnvDiffPreview,
  EnvEdit,
  EnvView,
  LaravelLogTailResult,
  ProjectDetailView,
  ProjectServerStatus,
} from "../../types/projects";
import { ProjectEnvEditor } from "./ProjectEnvEditor";
import { ProjectTerminalPanel } from "./ProjectTerminalPanel";

type DetailTab = "overview" | "runtime" | "domain" | "database" | "artisan" | "env" | "logs";

interface ProjectDetailViewProps {
  detail: ProjectDetailView;
  phpRuntimeIds: string[];
  composerRuntimeIds: string[];
  mysqlInstanceIds: string[];
  envView: EnvView | null;
  envPreview: EnvDiffPreview | null;
  envLastApply: EnvApplyResult | null;
  dbPreview: DbProvisionPreview | null;
  artisanResult: ArtisanExecutionResult | null;
  logTail: LaravelLogTailResult | null;
  serverStatus?: ProjectServerStatus | null;
  busy: boolean;
  onBack: () => void;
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
  onPreviewKeyGenerate: (id: string) => void;
  onLoadEnv: (id: string, revealKeys: string[]) => void;
  onPreviewEnv: (id: string, edits: EnvEdit[]) => void;
  onApplyEnv: (id: string, expectedSha256: string, edits: EnvEdit[], confirmed: boolean) => void;
  onClearEnvPreview: () => void;
  onReadLog: (id: string, filename: string, offset: number) => void;
  onRequestUnregister: (id: string, name: string) => void;
}

const SAFE_ARTISAN_BUTTONS: { label: string; action: ArtisanAction }[] = [
  { label: "about", action: { action: "about" } },
  { label: "route:list", action: { action: "route_list", json: false } },
  { label: "migrate:status", action: { action: "migrate_status" } },
  { label: "config:clear", action: { action: "config_clear" } },
  { label: "cache:clear", action: { action: "cache_clear" } },
  { label: "route:clear", action: { action: "route_clear" } },
  { label: "view:clear", action: { action: "view_clear" } },
  { label: "optimize:clear", action: { action: "optimize_clear" } },
];

export function ProjectDetailView({
  detail,
  phpRuntimeIds,
  composerRuntimeIds,
  mysqlInstanceIds,
  envView,
  envPreview,
  envLastApply,
  dbPreview,
  artisanResult,
  logTail,
  serverStatus,
  busy,
  onBack,
  onCheckHealth,
  onOpenFolder,
  onOpenTerminal,
  onOpenInBrowser,
  onStartServer,
  onStopServer,
  onRestartServer,
  onConfigureSqlite,
  onUpdateRuntimes,
  onSyncVhost,
  onToggleEnabled,
  onPreviewDb,
  onApplyDb,
  onRunArtisan,
  onPreviewKeyGenerate,
  onLoadEnv,
  onPreviewEnv,
  onApplyEnv,
  onClearEnvPreview,
  onReadLog,
  onRequestUnregister,
}: ProjectDetailViewProps) {
  const { summary, discovery, compatibility, log_files } = detail;
  const [tab, setTab] = useState<DetailTab>("overview");
  const [phpDraft, setPhpDraft] = useState(summary.php_runtime_id ?? "");
  const [compDraft, setCompDraft] = useState(summary.composer_runtime_id ?? "");
  const [domainDraft, setDomainDraft] = useState(summary.domain ?? "");
  const [dbInstDraft, setDbInstDraft] = useState(mysqlInstanceIds[0] ?? "");
  const [dbNameDraft, setDbNameDraft] = useState(summary.db_name ?? "");
  const [dbUserDraft, setDbUserDraft] = useState(summary.db_user ?? "");
  const [dbUpdateEnv, setDbUpdateEnv] = useState(true);
  const [confirmSeed, setConfirmSeed] = useState(false);
  const [confirmKeyGen, setConfirmKeyGen] = useState(false);
  const [selectedLog, setSelectedLog] = useState(log_files[0]?.name ?? "laravel.log");
  const [copiedField, setCopiedField] = useState<"url" | "path" | null>(null);

  const tabs: { id: DetailTab; label: string }[] = [
    { id: "overview", label: "Overview" },
    { id: "env", label: ".env" },
    { id: "artisan", label: "Artisan" },
    { id: "logs", label: "Logs" },
    { id: "domain", label: "Domain" },
    { id: "database", label: "Database" },
  ];

  const isRunning = Boolean(serverStatus?.running || summary.vhost_enabled);
  const displayUrl = serverStatus?.url ?? summary.effective_url ?? (summary.domain ? `http://${summary.domain}` : "—");
  const serverLabel = serverStatus?.running
    ? `Artisan (:${serverStatus.port ?? 8000})`
    : summary.vhost_id
      ? `Apache${summary.vhost_enabled ? " (enabled)" : " (disabled)"}`
      : "Stopped";

  function copyText(field: "url" | "path", value: string) {
    void navigator.clipboard?.writeText(value);
    setCopiedField(field);
    window.setTimeout(() => setCopiedField(null), 1500);
  }

  return (
    <div className="space-y-4 text-xs">
      {/* Top Inspector Header (Image 2 style) */}
      <div className="space-y-3 border-b border-[var(--ld-border)] pb-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2.5">
            <button
              type="button"
              onClick={onBack}
              className="ld-btn px-2 py-1 text-[11px] xl:hidden"
              aria-label="Back to projects list"
            >
              <ArrowLeft className="h-3 w-3" /> Back
            </button>
            <Folder className="h-5 w-5 text-slate-500 dark:text-zinc-300" />
            <h2 className="text-[19px] font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
              {summary.name}
            </h2>
            <span
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
                isRunning
                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-400"
                  : "bg-slate-200/70 text-slate-600 dark:bg-zinc-700/50 dark:text-zinc-300"
              }`}
            >
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  isRunning ? "bg-emerald-500" : "bg-slate-400 dark:bg-zinc-500"
                }`}
              />
              {isRunning ? "Running" : "Stopped"}
            </span>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() => onRequestUnregister(summary.id, summary.name)}
            className="inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] text-rose-600 hover:bg-rose-500/10 dark:text-rose-400 cursor-pointer"
          >
            <Trash2 className="h-3 w-3" /> Remove
          </button>
        </div>

        {/* Action Toolbar */}
        <div className="flex flex-wrap items-center gap-2">
          {displayUrl !== "—" && onOpenInBrowser && (
            <button
              type="button"
              disabled={busy}
              onClick={() => onOpenInBrowser(displayUrl)}
              className="ld-btn"
            >
              <ExternalLink className="h-3.5 w-3.5" /> Open in Browser
            </button>
          )}
          <button
            type="button"
            disabled={busy}
            onClick={() => onOpenFolder(summary.id)}
            className="ld-btn"
          >
            <FolderOpen className="h-3.5 w-3.5" /> Open Folder
          </button>
          {serverStatus?.running ? (
            <>
              {onRestartServer && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onRestartServer(summary.id)}
                  className="ld-btn"
                >
                  <RotateCw className="h-3.5 w-3.5" /> Restart
                </button>
              )}
              {onStopServer && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onStopServer(summary.id)}
                  className="ld-btn"
                >
                  <Square className="h-3.5 w-3.5" /> Stop
                </button>
              )}
            </>
          ) : (
            onStartServer && (
              <button
                type="button"
                disabled={busy || !summary.php_runtime_id}
                onClick={() => onStartServer(summary.id)}
                className="ld-btn-primary py-1.5"
              >
                <Play className="h-3.5 w-3.5" /> Start
              </button>
            )
          )}
          <button
            type="button"
            disabled={busy}
            onClick={() => onCheckHealth(summary.id)}
            className="ld-btn"
          >
            <Activity className="h-3.5 w-3.5" /> Health Check
          </button>
        </div>
      </div>

      {/* Project Details Key-Value Hairline Table (Image 2 style) */}
      <div className="space-y-1">
        <div className="mb-1.5 text-[12px] font-semibold text-slate-900 dark:text-zinc-200">
          Project Details
        </div>
        <div className="divide-y divide-[var(--ld-border)] border-t border-b border-[var(--ld-border)] text-[12px]">
          <div className="grid grid-cols-[120px_1fr] items-center gap-3 py-2">
            <span className="text-slate-500 dark:text-zinc-400">URL</span>
            <div className="flex min-w-0 items-center gap-2">
              <span className="truncate font-mono text-slate-900 dark:text-zinc-100">
                {displayUrl}
              </span>
              {displayUrl !== "—" && (
                <>
                  <button
                    type="button"
                    aria-label="Copy URL"
                    onClick={() => copyText("url", displayUrl)}
                    className="text-slate-400 hover:text-slate-700 dark:hover:text-zinc-100 cursor-pointer"
                  >
                    {copiedField === "url" ? (
                      <Check className="h-3.5 w-3.5 text-emerald-500" />
                    ) : (
                      <Copy className="h-3.5 w-3.5" />
                    )}
                  </button>
                  {onOpenInBrowser && (
                    <button
                      type="button"
                      aria-label="Open URL"
                      onClick={() => onOpenInBrowser(displayUrl)}
                      className="text-slate-400 hover:text-blue-500 cursor-pointer"
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                    </button>
                  )}
                </>
              )}
            </div>
          </div>

          <div className="grid grid-cols-[120px_1fr] items-center gap-3 py-2">
            <span className="text-slate-500 dark:text-zinc-400">Path</span>
            <div className="flex min-w-0 items-center gap-2">
              <span className="truncate font-mono text-slate-800 dark:text-zinc-200">
                {summary.root_path}
              </span>
              <button
                type="button"
                aria-label="Copy Path"
                onClick={() => copyText("path", summary.root_path)}
                className="text-slate-400 hover:text-slate-700 dark:hover:text-zinc-100 cursor-pointer"
              >
                {copiedField === "path" ? (
                  <Check className="h-3.5 w-3.5 text-emerald-500" />
                ) : (
                  <Copy className="h-3.5 w-3.5" />
                )}
              </button>
            </div>
          </div>

          <div className="grid grid-cols-[120px_1fr] items-center gap-3 py-2">
            <span className="text-slate-500 dark:text-zinc-400">PHP Version</span>
            <div className="flex items-center gap-2">
              <select
                aria-label="PHP Version"
                value={phpDraft}
                disabled={busy}
                onChange={(e) => {
                  const next = e.target.value;
                  setPhpDraft(next);
                  onUpdateRuntimes(summary.id, next || null, compDraft || null);
                }}
                className="rounded border border-[var(--ld-border-strong)] bg-[var(--ld-bg-subtle)] px-2.5 py-1 text-[11.5px] font-medium text-slate-900 dark:text-zinc-100"
              >
                <option value="">(Unassigned)</option>
                {phpRuntimeIds.map((id) => (
                  <option key={id} value={id}>
                    {id}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="grid grid-cols-[120px_1fr] items-center gap-3 py-2">
            <span className="text-slate-500 dark:text-zinc-400">Database</span>
            <span className="inline-flex items-center gap-1.5 text-slate-800 dark:text-zinc-200">
              <Database className="h-3.5 w-3.5 text-slate-400" />
              {discovery.database.connection
                ? `${discovery.database.connection.toUpperCase()}${discovery.database.database ? ` · ${discovery.database.database}` : ""}`
                : summary.db_name
                  ? `MySQL · ${summary.db_name}`
                  : "Not configured"}
            </span>
          </div>

          <div className="grid grid-cols-[120px_1fr] items-center gap-3 py-2">
            <span className="text-slate-500 dark:text-zinc-400">Server</span>
            <span className="inline-flex items-center gap-1.5 text-slate-800 dark:text-zinc-200">
              <Server className="h-3.5 w-3.5 text-slate-400" />
              {serverLabel}
            </span>
          </div>

          <div className="grid grid-cols-[120px_1fr] items-center gap-3 py-2">
            <span className="text-slate-500 dark:text-zinc-400">SSL</span>
            <span className="inline-flex items-center gap-1.5 text-slate-600 dark:text-zinc-300">
              <Lock className="h-3.5 w-3.5 text-slate-400" />
              HTTP (Loopback Only)
            </span>
          </div>
        </div>
      </div>

      {/* Segmented Pill Tabs (Image 2 style) */}
      <div className="grid grid-cols-3 gap-1 rounded-lg border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] p-1 sm:grid-cols-6">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            onClick={() => {
              setTab(t.id);
              if (t.id === "env" && !envView) onLoadEnv(summary.id, []);
            }}
            className={`rounded-md px-2.5 py-1.5 text-[11.5px] font-medium transition cursor-pointer ${
              tab === t.id
                ? "bg-[var(--ld-bg-card)] text-slate-900 shadow-sm dark:bg-zinc-600/80 dark:text-white"
                : "text-slate-500 hover:text-slate-800 dark:text-zinc-400 dark:hover:text-zinc-200"
            }`}
          >
            {t.label}
          </button>
        ))}
      </div>

      {/* Active Tab Content */}
      <div className="space-y-3">
        {tab === "overview" && (
          <div className="space-y-3">
            <ProjectTerminalPanel
              projectId={summary.id}
              projectName={summary.name}
              serverRunning={Boolean(serverStatus?.running)}
              onRunArtisan={onRunArtisan}
              onOpenExternalPowerShell={onOpenTerminal}
            />
            {compatibility.checks.length > 0 && (
              <div className="space-y-1.5 pt-1">
                <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-zinc-400">
                  Compatibility &amp; Health
                </div>
                {compatibility.checks.map((c) => (
                  <div
                    key={c.id}
                    className="flex flex-wrap items-start gap-2 rounded-md border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-2.5 py-1.5 text-[11px]"
                  >
                    {c.status === "compatible" ? (
                      <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-500" />
                    ) : c.status === "warning" ? (
                      <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-500" />
                    ) : (
                      <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-500" />
                    )}
                    <div className="min-w-0 flex-1">
                      <strong>{c.label}:</strong> {c.message}
                      {c.remediation && (
                        <div className="text-[10px] text-slate-500">{c.remediation}</div>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            )}
            {discovery.warnings.length > 0 && (
              <div className="space-y-1 text-[11px] text-amber-700 dark:text-amber-300">
                {discovery.warnings.map((w) => (
                  <div key={w}>• {w}</div>
                ))}
              </div>
            )}
          </div>
        )}

        {tab === "runtime" && (
          <div className="space-y-3">
            <p className="text-[11px] text-slate-500">
              Per-project runtime assignment never changes your global default PHP selection.
            </p>
            <div className="flex flex-wrap items-end gap-2">
              <label className="space-y-1">
                <span className="block text-[10px] font-medium">PHP Runtime</span>
                <select
                  value={phpDraft}
                  onChange={(e) => setPhpDraft(e.target.value)}
                  className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                >
                  <option value="">(Unassigned)</option>
                  {phpRuntimeIds.map((id) => (
                    <option key={id} value={id}>
                      {id}
                    </option>
                  ))}
                </select>
              </label>
              <label className="space-y-1">
                <span className="block text-[10px] font-medium">Composer Runtime</span>
                <select
                  value={compDraft}
                  onChange={(e) => setCompDraft(e.target.value)}
                  className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                >
                  <option value="">(Default)</option>
                  {composerRuntimeIds.map((id) => (
                    <option key={id} value={id}>
                      {id}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                disabled={busy}
                onClick={() => onUpdateRuntimes(summary.id, phpDraft || null, compDraft || null)}
                className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white disabled:opacity-50 dark:bg-sky-600"
              >
                Save Runtime Selection
              </button>
            </div>
          </div>
        )}

        {tab === "domain" && (
          <div className="space-y-3">
            <div className="flex items-center gap-1.5 text-[11px] text-slate-600 dark:text-slate-400">
              <Globe className="h-3.5 w-3.5" /> One primary <code>*.test</code> domain per project
              (Apache VirtualHost only; sync Windows <code>hosts</code> under Local Domains).
            </div>
            <div className="flex flex-wrap items-end gap-2">
              <label className="space-y-1">
                <span className="block text-[10px] font-medium">Primary .test Domain</span>
                <input
                  type="text"
                  placeholder="my-app.test"
                  value={domainDraft}
                  onChange={(e) => setDomainDraft(e.target.value)}
                  className="w-60 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
                />
              </label>
              <button
                type="button"
                disabled={busy || !domainDraft.trim()}
                onClick={() => onSyncVhost(summary.id, domainDraft.trim(), true)}
                className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white disabled:opacity-50 dark:bg-sky-600"
              >
                Save Apache VirtualHost
              </button>
              {summary.vhost_id && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onToggleEnabled(summary.id, !summary.vhost_enabled)}
                  className="rounded border border-slate-300 px-2.5 py-1 text-[11px] dark:border-slate-700"
                >
                  {summary.vhost_enabled ? "Disable VHost" : "Enable VHost"}
                </button>
              )}
            </div>
            {summary.effective_url && (
              <div className="text-[11px]">
                Effective URL: <code>{summary.effective_url}</code>{" "}
                {summary.domain_state && <span>({summary.domain_state})</span>}
              </div>
            )}
          </div>
        )}

        {tab === "database" && (
          <div className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-200 bg-slate-50 px-3 py-2 text-[11px] dark:border-slate-800 dark:bg-slate-950">
              <div>
                <div className="flex items-center gap-1.5 font-semibold">
                  <Database className="h-3.5 w-3.5" />
                  Current Database:{" "}
                  <span className="uppercase">
                    {discovery.database.connection ?? "Not configured"}
                  </span>
                </div>
                <div className="mt-0.5 font-mono text-[10px] text-slate-500">
                  {discovery.database.database ?? "No database configured in .env yet"}
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                {onConfigureSqlite && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => onConfigureSqlite(summary.id, true)}
                    className="rounded bg-emerald-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
                  >
                    {discovery.database.connection === "sqlite"
                      ? "Verify SQLite & Migrate"
                      : "Switch to SQLite & Migrate"}
                  </button>
                )}
                <button
                  type="button"
                  disabled={busy || !summary.php_runtime_id}
                  onClick={() => onRunArtisan(summary.id, { action: "migrate", confirmed: true })}
                  className="rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700"
                >
                  Run Migrations
                </button>
              </div>
            </div>

            <div className="text-[11px] text-slate-600 dark:text-slate-400">
              Or switch to a scoped <strong>MySQL 8.4</strong> database &amp; loopback user (backs
              up <code>.env</code>; never deletes any existing SQLite or MySQL database).
            </div>
            <div className="flex flex-wrap items-end gap-2">
              <label className="space-y-1">
                <span className="block text-[10px]">Instance</span>
                <select
                  value={dbInstDraft}
                  onChange={(e) => setDbInstDraft(e.target.value)}
                  className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                >
                  <option value="">Select instance…</option>
                  {mysqlInstanceIds.map((id) => (
                    <option key={id} value={id}>
                      {id}
                    </option>
                  ))}
                </select>
              </label>
              <label className="space-y-1">
                <span className="block text-[10px]">Database (max 64)</span>
                <input
                  type="text"
                  maxLength={64}
                  value={dbNameDraft}
                  onChange={(e) => setDbNameDraft(e.target.value)}
                  className="w-40 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
                />
              </label>
              <label className="space-y-1">
                <span className="block text-[10px]">User (max 32)</span>
                <input
                  type="text"
                  maxLength={32}
                  value={dbUserDraft}
                  onChange={(e) => setDbUserDraft(e.target.value)}
                  className="w-36 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
                />
              </label>
              <button
                type="button"
                disabled={busy || !dbInstDraft || !dbNameDraft.trim() || !dbUserDraft.trim()}
                onClick={() =>
                  onPreviewDb(summary.id, dbInstDraft, dbNameDraft.trim(), dbUserDraft.trim())
                }
                className="rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700"
              >
                Preview Provision…
              </button>
            </div>
            {dbPreview && (
              <div className="space-y-2 rounded border border-amber-300 bg-amber-50 p-3 dark:border-amber-800 dark:bg-amber-950/40">
                <div className="font-mono text-[10px]">{dbPreview.privileges}</div>
                <label className="flex cursor-pointer items-center gap-1.5 text-[11px]">
                  <input
                    type="checkbox"
                    checked={dbUpdateEnv}
                    onChange={(e) => setDbUpdateEnv(e.target.checked)}
                  />
                  Update <code>.env</code> with backup &amp; atomic write
                </label>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onApplyDb(summary.id, dbPreview, dbUpdateEnv)}
                  className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white disabled:opacity-50 dark:bg-sky-600"
                >
                  Confirm &amp; Provision Database
                </button>
              </div>
            )}
          </div>
        )}

        {tab === "artisan" && (
          <div className="space-y-3">
            <div className="flex flex-wrap gap-1.5">
              {SAFE_ARTISAN_BUTTONS.map((btn) => (
                <button
                  key={btn.label}
                  type="button"
                  disabled={busy}
                  onClick={() => onRunArtisan(summary.id, btn.action)}
                  className="rounded border border-slate-300 px-2.5 py-1 font-mono text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800"
                >
                  {btn.label}
                </button>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-3 border-t border-slate-200 pt-2 dark:border-slate-800">
              <label className="inline-flex cursor-pointer items-center gap-1 text-[11px]">
                <input
                  type="checkbox"
                  checked={confirmKeyGen}
                  onChange={(e) => setConfirmKeyGen(e.target.checked)}
                />
                Confirm <code>key:generate</code>
              </label>
              <button
                type="button"
                disabled={busy}
                onClick={() => onPreviewKeyGenerate(summary.id)}
                className="rounded border border-slate-300 px-2 py-0.5 text-[11px] dark:border-slate-700"
              >
                Preview APP_KEY
              </button>
              <button
                type="button"
                disabled={busy || !confirmKeyGen}
                onClick={() => {
                  onRunArtisan(summary.id, { action: "key_generate", confirmed: true });
                  setConfirmKeyGen(false);
                }}
                className="rounded border border-amber-300 bg-amber-50 px-2.5 py-0.5 text-[11px] text-amber-800 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
              >
                key:generate
              </button>
              <label className="inline-flex cursor-pointer items-center gap-1 text-[11px]">
                <input
                  type="checkbox"
                  checked={confirmSeed}
                  onChange={(e) => setConfirmSeed(e.target.checked)}
                />
                Confirm <code>db:seed</code> (mutates DB)
              </label>
              <button
                type="button"
                disabled={busy || !confirmSeed}
                onClick={() => {
                  onRunArtisan(summary.id, { action: "db_seed", confirmed: true });
                  setConfirmSeed(false);
                }}
                className="rounded border border-red-300 bg-red-50 px-2.5 py-0.5 text-[11px] text-red-700 disabled:opacity-50 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300"
              >
                db:seed
              </button>
            </div>
            {artisanResult && (
              <pre className="max-h-56 overflow-auto rounded bg-slate-950 p-2 font-mono text-[10px] text-slate-100">
                {`$ php artisan ${artisanResult.action} (exit ${artisanResult.exit_code ?? "?"}, ${artisanResult.duration_ms}ms)\n`}
                {artisanResult.stdout_lines.join("\n")}
                {artisanResult.stderr_lines.length > 0
                  ? `\n${artisanResult.stderr_lines.join("\n")}`
                  : ""}
              </pre>
            )}
          </div>
        )}

        {tab === "env" && (
          <div className="space-y-2">
            <button
              type="button"
              disabled={busy}
              onClick={() => onLoadEnv(summary.id, [])}
              className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] dark:border-slate-700"
            >
              <RefreshCw className="h-3 w-3" /> Load .env
            </button>
            <ProjectEnvEditor
              envView={envView}
              preview={envPreview}
              lastApply={envLastApply}
              busy={busy}
              onReload={(reveal) => onLoadEnv(summary.id, reveal)}
              onPreview={(edits) => onPreviewEnv(summary.id, edits)}
              onApply={(sha, edits, confirmed) => onApplyEnv(summary.id, sha, edits, confirmed)}
              onClearPreview={onClearEnvPreview}
            />
          </div>
        )}

        {tab === "logs" && (
          <div className="space-y-2">
            <div className="flex flex-wrap items-center gap-2">
              <select
                value={selectedLog}
                onChange={(e) => setSelectedLog(e.target.value)}
                className="rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
              >
                {log_files.length === 0 ? (
                  <option value="laravel.log">laravel.log</option>
                ) : (
                  log_files.map((f) => (
                    <option key={f.name} value={f.name}>
                      {f.name} ({Math.round(f.size_bytes / 1024)} KB)
                    </option>
                  ))
                )}
              </select>
              <button
                type="button"
                disabled={busy}
                onClick={() => onReadLog(summary.id, selectedLog, 0)}
                className="rounded border border-slate-300 px-2.5 py-1 text-[11px] dark:border-slate-700"
              >
                Load Tail
              </button>
              {logTail?.has_more && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() =>
                    onReadLog(summary.id, selectedLog, logTail.offset_from_end + 200)
                  }
                  className="rounded border border-slate-300 px-2.5 py-1 text-[11px] dark:border-slate-700"
                >
                  Older Lines
                </button>
              )}
            </div>
            <pre className="max-h-64 overflow-auto rounded bg-slate-950 p-2 font-mono text-[10px] text-slate-100">
              {logTail
                ? logTail.lines.join("\n") || "(empty log file)"
                : "Select a log file and click Load Tail (secrets are automatically redacted)."}
            </pre>
          </div>
        )}
      </div>
    </div>
  );
}
