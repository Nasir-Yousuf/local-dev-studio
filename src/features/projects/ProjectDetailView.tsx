import { useState } from "react";
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  CheckCircle2,
  Database,
  ExternalLink,
  FolderOpen,
  Globe,
  Play,
  RefreshCw,
  Square,
  Terminal,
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

  const tabs: { id: DetailTab; label: string }[] = [
    { id: "overview", label: "Overview" },
    { id: "runtime", label: "Runtime" },
    { id: "domain", label: "Domain & Apache" },
    { id: "database", label: "Database" },
    { id: "artisan", label: "Artisan" },
    { id: "env", label: ".env" },
    { id: "logs", label: "Logs" },
  ];

  return (
    <div className="space-y-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-200 bg-white px-3 py-2 dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onBack}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
          >
            <ArrowLeft className="h-3 w-3" /> Back
          </button>
          <span className="text-sm font-semibold">{summary.name}</span>
          {summary.laravel_version && (
            <code className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] dark:bg-slate-800">
              Laravel {summary.laravel_version}
            </code>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {serverStatus?.running ? (
            <>
              <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                Dev server · {serverStatus.url}
              </span>
              {serverStatus.url && onOpenInBrowser && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onOpenInBrowser(serverStatus.url!)}
                  className="inline-flex items-center gap-1 rounded bg-sky-600 px-2 py-0.5 text-[11px] font-medium text-white hover:bg-sky-700 disabled:opacity-50"
                >
                  <ExternalLink className="h-3 w-3" /> Open in Browser
                </button>
              )}
              {onRestartServer && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onRestartServer(summary.id)}
                  className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
                >
                  <RefreshCw className="h-3 w-3" /> Restart
                </button>
              )}
              {onStopServer && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onStopServer(summary.id)}
                  className="inline-flex items-center gap-1 rounded border border-red-300 px-2 py-0.5 text-[11px] text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
                >
                  <Square className="h-3 w-3" /> Stop
                </button>
              )}
            </>
          ) : (
            <>
              {onStartServer && (
                <button
                  type="button"
                  disabled={busy || !summary.php_runtime_id}
                  onClick={() => onStartServer(summary.id)}
                  className="inline-flex items-center gap-1 rounded bg-emerald-700 px-2 py-0.5 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
                >
                  <Play className="h-3 w-3" /> Start
                </button>
              )}
              {summary.effective_url && onOpenInBrowser && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onOpenInBrowser(summary.effective_url!)}
                  className="inline-flex items-center gap-1 rounded bg-sky-600 px-2 py-0.5 text-[11px] font-medium text-white hover:bg-sky-700 disabled:opacity-50"
                >
                  <ExternalLink className="h-3 w-3" /> Open in Browser
                </button>
              )}
            </>
          )}
          <button
            type="button"
            disabled={busy}
            onClick={() => onCheckHealth(summary.id)}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
          >
            <Activity className="h-3 w-3" /> Health Check
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => onOpenFolder(summary.id)}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
          >
            <FolderOpen className="h-3 w-3" /> Folder
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => onOpenTerminal(summary.id)}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
          >
            <Terminal className="h-3 w-3" /> Terminal
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => onRequestUnregister(summary.id, summary.name)}
            className="inline-flex items-center gap-1 rounded border border-red-300 px-2 py-0.5 text-[11px] text-red-700 dark:border-red-800 dark:text-red-300"
          >
            <Trash2 className="h-3 w-3" /> Unregister…
          </button>
        </div>
      </div>

      <div className="flex flex-wrap gap-1 border-b border-slate-200 dark:border-slate-800">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            onClick={() => {
              setTab(t.id);
              if (t.id === "env" && !envView) onLoadEnv(summary.id, []);
            }}
            className={`rounded-t px-3 py-1.5 text-[11px] font-medium ${
              tab === t.id
                ? "border border-b-0 border-slate-200 bg-white text-slate-900 dark:border-slate-800 dark:bg-slate-900 dark:text-white"
                : "text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
            }`}
          >
            {t.label}
          </button>
        ))}
      </div>

      <div className="rounded border border-slate-200 bg-white p-3 dark:border-slate-800 dark:bg-slate-900">
        {tab === "overview" && (
          <div className="space-y-3">
            <div className="font-mono text-[11px] text-slate-500">{summary.root_path}</div>
            <div className="space-y-1.5">
              <div className="font-semibold">Compatibility &amp; Health Diagnostics</div>
              {compatibility.checks.map((c) => (
                <div
                  key={c.id}
                  className="flex flex-wrap items-start gap-2 rounded border border-slate-200 px-2.5 py-1.5 text-[11px] dark:border-slate-800"
                >
                  {c.status === "compatible" ? (
                    <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-600" />
                  ) : c.status === "warning" ? (
                    <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" />
                  ) : (
                    <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-red-600" />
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
