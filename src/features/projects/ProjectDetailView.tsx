import { useEffect, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  Check,
  CheckCircle2,
  Copy,
  Database,
  ExternalLink,
  FileCode2,
  Folder,
  FolderOpen,
  Globe,
  MoreHorizontal,
  Play,
  RefreshCw,
  RotateCw,
  Square,
  Trash2,
  Wrench,
  XCircle,
} from "lucide-react";
import { EditorPickerButton } from "../../components/EditorPickerButton";
import { hasTauriBridge, tauriInvoke } from "../../api/client";
import {
  applyProjectEnvSync,
  fixPhpLaravelExtensions,
  getProjectEnvDbSyncStatus,
  previewProjectEnvSync,
} from "../../api/projects";
import {
  applyProjectManifest,
  detectProjectManifest,
  generateProjectShellScript,
  importProjectManifestFile,
  parseProjectManifestText,
  type ManifestApplyReport,
  type ShellIntegrationResult,
  type TeamEnvManifest,
} from "../../api/tools";
import type {
  ArtisanAction,
  ArtisanExecutionResult,
  DbProvisionPreview,
  EnvApplyResult,
  EnvDbSyncStatus,
  EnvDiffPreview,
  EnvEdit,
  EnvView,
  LaravelLogTailResult,
  ProjectDetailView,
  ProjectServerStatus,
} from "../../types/projects";
import { ProjectEnvEditor } from "./ProjectEnvEditor";
import { ProjectHealthStrip } from "./ProjectHealthStrip";
import { ProjectTerminalPanel } from "./ProjectTerminalPanel";
import { formatError, stripVerbatimPath } from "../../utils/format";

type DetailTab = "overview" | "env" | "database" | "domain" | "logs_runtime";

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
  onRunArtisan: (id: string, action: ArtisanAction, snapshotBeforeRun?: boolean) => void;
  onPreviewKeyGenerate: (id: string) => void;
  onLoadEnv: (id: string, revealKeys: string[]) => void;
  onPreviewEnv: (id: string, edits: EnvEdit[]) => void;
  onApplyEnv: (id: string, expectedSha256: string, edits: EnvEdit[], confirmed: boolean) => void;
  onClearEnvPreview: () => void;
  onReadLog: (id: string, filename: string, offset: number) => void;
  onRequestUnregister: (id: string, name: string) => void;
  onNotify?: (msg: string) => void;
  onError?: (msg: string) => void;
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
  onNotify,
  onError,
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
  const [confirmDestructive, setConfirmDestructive] = useState(false);
  const [autoSnapshot, setAutoSnapshot] = useState(true);
  const [syncStatus, setSyncStatus] = useState<EnvDbSyncStatus | null>(null);
  const [syncPreview, setSyncPreview] = useState<EnvDiffPreview | null>(null);
  const [syncMessage, setSyncMessage] = useState<string | null>(null);
  const [shellResult, setShellResult] = useState<ShellIntegrationResult | null>(null);
  const [manifestModalOpen, setManifestModalOpen] = useState(false);
  const [manifestBusy, setManifestBusy] = useState(false);
  const [manifestPath, setManifestPath] = useState<string | null>(null);
  const [manifestCandidate, setManifestCandidate] = useState<TeamEnvManifest | null>(null);
  const [manifestError, setManifestError] = useState<string | null>(null);
  const [manifestPaste, setManifestPaste] = useState("");
  const [manifestReport, setManifestReport] = useState<ManifestApplyReport | null>(null);

  function extractErrMessage(err: unknown): string {
    return formatError(err);
  }

  function openManifestModal() {
    setManifestModalOpen(true);
    setManifestError(null);
    setManifestReport(null);
    setManifestCandidate(null);
    setManifestPath(null);
    if (!hasTauriBridge()) return;
    setManifestBusy(true);
    void detectProjectManifest(summary.id)
      .then((detected) => {
        if (!detected) return;
        setManifestPath(detected.path);
        if (detected.manifest) setManifestCandidate(detected.manifest);
        if (detected.error) setManifestError(detected.error);
      })
      .catch((e) => setManifestError(extractErrMessage(e)))
      .finally(() => setManifestBusy(false));
  }

  function handlePickManifestFile() {
    setManifestError(null);
    setManifestReport(null);
    void openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: "Team Manifest", extensions: ["yml", "yaml", "json"] }],
    })
      .then((selected) => {
        if (typeof selected !== "string" || !selected) return;
        setManifestBusy(true);
        setManifestPath(selected);
        return importProjectManifestFile(selected)
          .then((parsed) => {
            setManifestCandidate(parsed);
            setManifestError(null);
          })
          .catch((e) => {
            setManifestCandidate(null);
            setManifestError(extractErrMessage(e));
          })
          .finally(() => setManifestBusy(false));
      })
      .catch((e) => setManifestError(extractErrMessage(e)));
  }

  function handleValidateManifestText() {
    setManifestBusy(true);
    setManifestError(null);
    setManifestReport(null);
    void parseProjectManifestText(manifestPaste)
      .then((parsed) => {
        setManifestPath("(pasted content)");
        setManifestCandidate(parsed);
      })
      .catch((e) => {
        setManifestCandidate(null);
        setManifestError(extractErrMessage(e));
      })
      .finally(() => setManifestBusy(false));
  }

  function handleApplyManifest() {
    if (!manifestCandidate) return;
    setManifestBusy(true);
    setManifestError(null);
    void applyProjectManifest(summary.id, manifestCandidate, true)
      .then((rep) => {
        setManifestReport(rep);
        if (rep.assigned_php_runtime_id) {
          setPhpDraft(rep.assigned_php_runtime_id);
        }
        setSyncMessage(
          `Applied localdev.yml (${rep.applied_items.length} applied, ${rep.warnings.length} warning(s)).`,
        );
      })
      .catch((e) => setManifestError(extractErrMessage(e)))
      .finally(() => setManifestBusy(false));
  }

  useEffect(() => {
    setPhpDraft(summary.php_runtime_id ?? "");
    setCompDraft(summary.composer_runtime_id ?? "");
    setDomainDraft(summary.domain ?? "");
    setDbNameDraft(summary.db_name ?? "");
    setDbUserDraft(summary.db_user ?? "");
  }, [
    summary.id,
    summary.php_runtime_id,
    summary.composer_runtime_id,
    summary.domain,
    summary.db_name,
    summary.db_user,
  ]);

  useEffect(() => {
    if (!hasTauriBridge()) return;
    let active = true;
    void getProjectEnvDbSyncStatus(detail.summary.id)
      .then((s) => {
        if (active) setSyncStatus(s);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [detail.summary.id, detail.summary.db_name, detail.summary.mysql_instance_id]);
  const [confirmKeyGen, setConfirmKeyGen] = useState(false);
  const [selectedLog, setSelectedLog] = useState(log_files[0]?.name ?? "laravel.log");
  const [copiedField, setCopiedField] = useState<"url" | "path" | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [fixingExts, setFixingExts] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [menuOpen]);

  const tabs: { id: DetailTab; label: string }[] = [
    { id: "overview", label: "Overview" },
    { id: "env", label: ".env" },
    { id: "database", label: "Database" },
    { id: "domain", label: "Domain & HTTPS" },
    { id: "logs_runtime", label: "Logs & Runtime" },
  ];

  const isRunning = Boolean(
    serverStatus?.running || (summary.vhost_enabled && summary.domain_state === "Active"),
  );
  const displayUrl =
    serverStatus?.running && serverStatus.url
      ? serverStatus.url
      : summary.effective_url ?? (summary.domain ? `http://${summary.domain}` : "—");
  const dbSummary = discovery.database.connection
    ? `${discovery.database.connection.toUpperCase()}${discovery.database.database ? ` · ${discovery.database.database}` : ""}`
    : summary.db_name
      ? `MySQL · ${summary.db_name}`
      : "Not configured";

  function handleFixExtensions() {
    if (!summary.php_runtime_id) return;
    setFixingExts(true);
    const extras = discovery.required_extensions ?? [];
    void fixPhpLaravelExtensions(summary.php_runtime_id, extras)
      .then(() => {
        onNotify?.(
          `Enabled required Laravel PHP extensions and CA bundle on ${summary.php_runtime_id}.`,
        );
        onCheckHealth(summary.id);
      })
      .catch((e) => onError?.(extractErrMessage(e)))
      .finally(() => setFixingExts(false));
  }

  function copyText(field: "url" | "path", value: string) {
    void navigator.clipboard?.writeText(value);
    setCopiedField(field);
    window.setTimeout(() => setCopiedField(null), 1500);
  }

  return (
    <div className="space-y-3 text-xs">
      {/* Single Clean Action Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-[var(--ld-border)] pb-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onBack}
            className="ld-btn px-2 py-1 text-[11px] lg:hidden"
            aria-label="Back to projects list"
          >
            <ArrowLeft className="h-3 w-3" /> Back
          </button>
          <Folder className="h-4.5 w-4.5 shrink-0 text-slate-500 dark:text-zinc-300" />
          <h2 className="truncate text-[18px] font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
            {summary.name}
          </h2>
          <span
            className={`inline-flex shrink-0 items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-medium ${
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

        <div className="flex shrink-0 flex-wrap items-center gap-1.5">
          {isRunning && displayUrl !== "—" && onOpenInBrowser ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => onOpenInBrowser(displayUrl)}
              className="ld-btn-primary h-8 px-3 py-1"
            >
              <ExternalLink className="h-3.5 w-3.5" /> Open in Browser
            </button>
          ) : onStartServer ? (
            <button
              type="button"
              disabled={busy || !summary.php_runtime_id}
              onClick={() => onStartServer(summary.id)}
              className="ld-btn-primary h-8 px-3 py-1"
            >
              <Play className="h-3.5 w-3.5" /> Start
            </button>
          ) : null}

          <EditorPickerButton
            projectId={summary.id}
            onError={onError}
            onOpened={(editorName) => onNotify?.(`Opened project in ${editorName}.`)}
          />

          <button
            type="button"
            disabled={busy}
            onClick={() => onOpenFolder(summary.id)}
            className="ld-btn h-8 px-2.5 py-1"
          >
            <FolderOpen className="h-3.5 w-3.5" /> Folder
          </button>

          <div ref={menuRef} className="relative">
            <button
              type="button"
              aria-label="More project actions"
              aria-haspopup="menu"
              aria-expanded={menuOpen}
              onClick={() => setMenuOpen((v) => !v)}
              className="ld-btn h-8 w-8 p-0"
            >
              <MoreHorizontal className="h-4 w-4" />
            </button>
            {menuOpen && (
              <div
                role="menu"
                className="ld-card absolute right-0 top-[calc(100%+4px)] z-30 min-w-[168px] py-1 shadow-lg"
              >
                {serverStatus?.running && onRestartServer && (
                  <button
                    type="button"
                    role="menuitem"
                    disabled={busy}
                    onClick={() => {
                      setMenuOpen(false);
                      onRestartServer(summary.id);
                    }}
                    className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[11.5px] hover:bg-[var(--ld-bg-hover)] cursor-pointer"
                  >
                    <RotateCw className="h-3.5 w-3.5 text-slate-400" /> Restart
                  </button>
                )}
                {serverStatus?.running && onStopServer && (
                  <button
                    type="button"
                    role="menuitem"
                    disabled={busy}
                    onClick={() => {
                      setMenuOpen(false);
                      onStopServer(summary.id);
                    }}
                    className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[11.5px] hover:bg-[var(--ld-bg-hover)] cursor-pointer"
                  >
                    <Square className="h-3.5 w-3.5 text-slate-400" /> Stop
                  </button>
                )}
                {!isRunning && displayUrl !== "—" && onOpenInBrowser && (
                  <button
                    type="button"
                    role="menuitem"
                    disabled={busy}
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenInBrowser(displayUrl);
                    }}
                    className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[11.5px] hover:bg-[var(--ld-bg-hover)] cursor-pointer"
                  >
                    <ExternalLink className="h-3.5 w-3.5 text-slate-400" /> Open in Browser
                  </button>
                )}
                <button
                  type="button"
                  role="menuitem"
                  disabled={busy}
                  onClick={() => {
                    setMenuOpen(false);
                    onCheckHealth(summary.id);
                  }}
                  className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[11.5px] hover:bg-[var(--ld-bg-hover)] cursor-pointer"
                >
                  <Activity className="h-3.5 w-3.5 text-slate-400" /> Health Check
                </button>
                <div className="my-1 border-t border-[var(--ld-border)]" />
                <button
                  type="button"
                  role="menuitem"
                  disabled={busy}
                  onClick={() => {
                    setMenuOpen(false);
                    onRequestUnregister(summary.id, summary.name);
                  }}
                  className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[11.5px] text-rose-600 hover:bg-rose-500/10 dark:text-rose-400 cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" /> Remove
                </button>
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Compact 2-Row Horizontal Metadata Strip */}
      <div className="grid grid-cols-1 gap-2.5 rounded-lg border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-3.5 py-2.5 sm:grid-cols-2">
        <div className="flex min-w-0 items-center gap-2">
          <span className="w-16 shrink-0 text-[11px] font-medium text-slate-500 dark:text-zinc-400">
            URL
          </span>
          <span className="truncate font-mono text-[11.5px] text-slate-900 dark:text-zinc-100">
            {displayUrl}
          </span>
          {displayUrl !== "—" && (
            <div className="ml-auto flex shrink-0 items-center gap-1.5">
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
            </div>
          )}
        </div>

        <div className="flex min-w-0 items-center gap-2">
          <span className="w-16 shrink-0 text-[11px] font-medium text-slate-500 dark:text-zinc-400">
            PHP
          </span>
          <select
            aria-label="PHP Version"
            value={phpDraft}
            disabled={busy}
            onChange={(e) => {
              const next = e.target.value;
              setPhpDraft(next);
              onUpdateRuntimes(summary.id, next || null, compDraft || null);
            }}
            className="min-w-0 flex-1 rounded border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-2 py-0.5 text-[11.5px] font-medium text-slate-900 dark:text-zinc-100"
          >
            <option value="">(Unassigned)</option>
            {phpRuntimeIds.map((id) => (
              <option key={id} value={id}>
                {id}
              </option>
            ))}
          </select>
        </div>

        <div className="flex min-w-0 items-center gap-2">
          <span className="w-16 shrink-0 text-[11px] font-medium text-slate-500 dark:text-zinc-400">
            Database
          </span>
          <span className="inline-flex min-w-0 items-center gap-1.5 rounded-full border border-[var(--ld-border)] bg-[var(--ld-bg-card)] px-2 py-0.5 text-[11px] font-medium text-slate-800 dark:text-zinc-200">
            <Database className="h-3 w-3 shrink-0 text-slate-400" />
            <span className="truncate">{dbSummary}</span>
          </span>
        </div>

        <div className="flex min-w-0 items-center gap-2">
          <span className="w-16 shrink-0 text-[11px] font-medium text-slate-500 dark:text-zinc-400">
            Path
          </span>
          <span
            title={stripVerbatimPath(summary.root_path)}
            className="truncate font-mono text-[11px] text-slate-700 dark:text-zinc-300"
          >
            {stripVerbatimPath(summary.root_path)}
          </span>
          <button
            type="button"
            aria-label="Copy Path"
            onClick={() => copyText("path", stripVerbatimPath(summary.root_path))}
            className="ml-auto shrink-0 text-slate-400 hover:text-slate-700 dark:hover:text-zinc-100 cursor-pointer"
          >
            {copiedField === "path" ? (
              <Check className="h-3.5 w-3.5 text-emerald-500" />
            ) : (
              <Copy className="h-3.5 w-3.5" />
            )}
          </button>
        </div>
      </div>

      {/* Health chain indicator (kept strictly in Detail view) */}
      <ProjectHealthStrip project={summary} />

      {/* 5 Clean Consolidated Tabs */}
      <div className="grid grid-cols-2 gap-1 rounded-lg border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] p-1 sm:grid-cols-5">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            onClick={() => {
              setTab(t.id);
              if (t.id === "env" && !envView) onLoadEnv(summary.id, []);
            }}
            className={`truncate rounded-md px-2.5 py-1.5 text-[11.5px] font-medium transition cursor-pointer ${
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
                    {c.id === "php_extensions" &&
                      c.status !== "compatible" &&
                      summary.php_runtime_id && (
                        <button
                          type="button"
                          disabled={busy || fixingExts}
                          onClick={handleFixExtensions}
                          className="ld-btn-primary shrink-0 px-2.5 py-1 text-[11px]"
                        >
                          <Wrench className="h-3 w-3" />
                          {fixingExts ? "Fixing…" : "Fix Extensions Now"}
                        </button>
                      )}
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

        {tab === "logs_runtime" && (
          <div className="space-y-4">
            {/* Runtime & Team Manifest */}
            <div className="space-y-2.5">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-zinc-400">
                Runtime &amp; Manifest
              </div>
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
              <button
                type="button"
                disabled={busy || !summary.php_runtime_id}
                onClick={() => {
                  void generateProjectShellScript(summary.id)
                    .then(setShellResult)
                    .catch(() => {});
                }}
                className="ld-btn px-2.5 py-1 text-[11px]"
              >
                Generate PHP Shell Script
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => {
                  const phpVer =
                    summary.php_runtime_id?.replace(/^php-/, "").replace(/-nts$/i, "") || "8.4";
                  void tauriInvoke<string>("project_export_manifest", {
                    projectId: summary.id,
                    phpVersion: phpVer,
                    requiredExtensions: discovery.required_extensions ?? [],
                    database: discovery.database.connection === "mysql" ? "mysql" : "sqlite",
                  })
                    .then((path) => setSyncMessage(`Exported team manifest: ${path}`))
                    .catch(() => {});
                }}
                className="ld-btn px-2.5 py-1 text-[11px]"
              >
                Export localdev.yml
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={openManifestModal}
                className="ld-btn inline-flex items-center gap-1 px-2.5 py-1 text-[11px]"
              >
                <FileCode2 className="h-3 w-3" /> Import / Apply localdev.yml
              </button>
            </div>
            {syncMessage && (
              <div className="rounded border border-emerald-400/30 bg-emerald-500/10 px-2.5 py-1.5 text-[11px] text-emerald-800 dark:text-emerald-200">
                {syncMessage}
              </div>
            )}
            {shellResult && (
              <div className="space-y-1.5 rounded border border-emerald-400/30 bg-emerald-500/10 p-2.5 text-[11px]">
                <div className="font-semibold text-emerald-800 dark:text-emerald-200">
                  Generated <code className="font-mono">{stripVerbatimPath(shellResult.script_path)}</code> (global PATH untouched)
                </div>
                <pre className="overflow-x-auto rounded bg-slate-950 p-2 font-mono text-[10px] text-slate-200">
                  {shellResult.vscode_profile_snippet}
                </pre>
              </div>
            )}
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
                <div className="flex flex-wrap items-center gap-1.5 font-semibold">
                  <Database className="h-3.5 w-3.5" />
                  Current Database:{" "}
                  <span className="uppercase">
                    {discovery.database.connection ?? "Not configured"}
                  </span>
                  {syncStatus?.state === "matches" && (
                    <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-300">
                      Matches .env
                    </span>
                  )}
                  {syncStatus?.state === "out_of_sync" && (
                    <span className="rounded-full bg-amber-500/15 px-2 py-0.5 text-[10px] font-medium text-amber-700 dark:text-amber-300">
                      Out of sync ({syncStatus.mismatches.join(", ")})
                    </span>
                  )}
                </div>
                <div className="mt-0.5 font-mono text-[10px] text-slate-500">
                  {discovery.database.database ?? "No database configured in .env yet"}
                </div>
                {syncMessage && (
                  <div className="mt-1 text-[10.5px] text-emerald-700 dark:text-emerald-300">
                    {syncMessage}
                  </div>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                {syncStatus && syncStatus.state !== "unlinked" && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      setSyncMessage(null);
                      void previewProjectEnvSync(summary.id)
                        .then(setSyncPreview)
                        .catch((e) => setSyncMessage(formatError(e)));
                    }}
                    className="rounded border border-sky-300 bg-sky-50 px-2.5 py-1 text-[11px] font-medium text-sky-800 hover:bg-sky-100 disabled:opacity-50 dark:border-sky-800 dark:bg-sky-950/60 dark:text-sky-300 cursor-pointer"
                  >
                    Sync DB → .env
                  </button>
                )}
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

            {syncPreview && (
              <div className="space-y-2 rounded border border-sky-300 bg-sky-50 p-3 text-[11px] dark:border-sky-800 dark:bg-sky-950/40">
                <div className="font-semibold">
                  Review .env Database Sync ({syncPreview.changes.length} change(s))
                </div>
                <ul className="space-y-0.5 font-mono text-[10.5px]">
                  {syncPreview.changes.map((c) => (
                    <li key={c.key}>
                      {c.kind}: <strong>{c.key}</strong> → {c.is_secret ? "[SECRET FROM CREDENTIAL MANAGER]" : c.after}
                    </li>
                  ))}
                </ul>
                <div className="flex gap-2">
                  <button
                    type="button"
                    disabled={busy || !syncPreview.has_changes}
                    onClick={() => {
                      void applyProjectEnvSync(summary.id, syncPreview.current_sha256, true)
                        .then((res) => {
                          setSyncPreview(null);
                          setSyncMessage(`Synced ${res.applied_changes} .env key(s) with backup.`);
                          return getProjectEnvDbSyncStatus(summary.id).then(setSyncStatus);
                        })
                        .catch((e) => setSyncMessage(formatError(e)));
                    }}
                    className="rounded bg-sky-700 px-3 py-1 text-[11px] font-medium text-white disabled:opacity-50 cursor-pointer"
                  >
                    Confirm &amp; Sync .env
                  </button>
                  <button
                    type="button"
                    onClick={() => setSyncPreview(null)}
                    className="rounded border border-slate-300 px-2.5 py-1 text-[11px] dark:border-slate-700 cursor-pointer"
                  >
                    Cancel
                  </button>
                </div>
              </div>
            )}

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

        {tab === "logs_runtime" && (
          <div className="space-y-4 border-t border-[var(--ld-border)] pt-3">
            {/* Artisan Quick Actions */}
            <div className="space-y-3">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-zinc-400">
                Artisan Commands
              </div>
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
            <div className="flex flex-wrap items-center gap-2 border-t border-slate-200 pt-2 dark:border-slate-800">
              <label className="inline-flex cursor-pointer items-center gap-1 text-[11px]">
                <input
                  type="checkbox"
                  checked={autoSnapshot}
                  onChange={(e) => setAutoSnapshot(e.target.checked)}
                />
                Auto-snapshot DB first (recommended)
              </label>
              <label className="inline-flex cursor-pointer items-center gap-1 text-[11px] text-rose-700 dark:text-rose-300">
                <input
                  type="checkbox"
                  checked={confirmDestructive}
                  onChange={(e) => setConfirmDestructive(e.target.checked)}
                />
                Unlock destructive actions
              </label>
              {(
                [
                  { label: "migrate:fresh", action: { action: "migrate_fresh", confirmed: true } as ArtisanAction },
                  { label: "db:wipe", action: { action: "db_wipe", confirmed: true } as ArtisanAction },
                  { label: "migrate:refresh", action: { action: "migrate_refresh", confirmed: true } as ArtisanAction },
                  { label: "migrate:reset", action: { action: "migrate_reset", confirmed: true } as ArtisanAction },
                ] as const
              ).map((d) => (
                <button
                  key={d.label}
                  type="button"
                  disabled={busy || !confirmDestructive}
                  onClick={() => {
                    onRunArtisan(summary.id, d.action, autoSnapshot);
                    setConfirmDestructive(false);
                  }}
                  className="rounded border border-rose-300 bg-rose-50 px-2 py-0.5 font-mono text-[10.5px] text-rose-800 disabled:opacity-40 dark:border-rose-800 dark:bg-rose-950/50 dark:text-rose-300 cursor-pointer"
                  title={autoSnapshot ? "Saves a local snapshot before running" : "Snapshot disabled"}
                >
                  {d.label}
                </button>
              ))}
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

        {tab === "logs_runtime" && (
          <div className="space-y-2 border-t border-[var(--ld-border)] pt-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-zinc-400">
              Application Logs
            </div>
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

      {/* Team Environment Manifest Import / Apply Modal (F-18) */}
      {manifestModalOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/70 p-4 backdrop-blur-sm"
          role="dialog"
          aria-modal="true"
          aria-labelledby="manifest-import-title"
        >
          <div className="glass-card w-full max-w-2xl space-y-3 rounded-2xl border border-white/15 p-5 shadow-2xl">
            <div className="flex items-start justify-between gap-2">
              <h2 id="manifest-import-title" className="inline-flex items-center gap-1.5 text-sm font-semibold">
                <FileCode2 className="h-4 w-4 text-sky-500" /> Import / Apply <code>localdev.yml</code>
              </h2>
              <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-300">
                Strictly Declarative (No Scripts)
              </span>
            </div>

            <p className="text-[11px] text-slate-600 dark:text-slate-300">
              Validates team manifest files using the strict declarative Rust validator. Arbitrary
              scripts, shell commands, YAML anchors/aliases, and non-<code>.test</code> domains are
              always rejected.
            </p>

            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                disabled={manifestBusy || !hasTauriBridge()}
                onClick={() => openManifestModal()}
                className="ld-btn px-2.5 py-1 text-[11px]"
              >
                Detect in Project Root
              </button>
              <button
                type="button"
                disabled={manifestBusy || !hasTauriBridge()}
                onClick={handlePickManifestFile}
                className="ld-btn px-2.5 py-1 text-[11px]"
              >
                Choose File…
              </button>
              {manifestPath && (
                <code className="truncate font-mono text-[10px] text-slate-500">
                  Source: {stripVerbatimPath(manifestPath)}
                </code>
              )}
            </div>

            <div className="space-y-1">
              <label htmlFor="manifest-paste-input" className="block text-[10.5px] font-medium text-slate-600 dark:text-slate-300">
                Or paste YAML/JSON manifest content to validate
              </label>
              <textarea
                id="manifest-paste-input"
                rows={4}
                value={manifestPaste}
                onChange={(e) => setManifestPaste(e.target.value)}
                placeholder={'schema: 1\nphp_version: "8.4"\ndatabase: sqlite\ndomain_suffix: ".test"\nrequired_extensions:\n  - mbstring'}
                className="w-full rounded border border-slate-300 bg-white p-2 font-mono text-[10.5px] dark:border-slate-700 dark:bg-slate-950"
              />
              <button
                type="button"
                disabled={manifestBusy || !manifestPaste.trim() || !hasTauriBridge()}
                onClick={handleValidateManifestText}
                className="ld-btn px-2.5 py-1 text-[11px]"
              >
                Validate Pasted Manifest
              </button>
            </div>

            {manifestError && (
              <div
                role="alert"
                className="rounded border border-red-300 bg-red-50 p-2.5 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200"
              >
                <strong>Validation failed:</strong> {manifestError}
              </div>
            )}

            {manifestCandidate && (
              <div className="space-y-2 rounded border border-sky-300 bg-sky-50/70 p-3 text-[11px] dark:border-sky-800 dark:bg-sky-950/30">
                <div className="font-semibold">Preview Changes Checklist</div>
                <div className="divide-y divide-sky-200/70 dark:divide-sky-900">
                  <div className="grid grid-cols-[150px_1fr] gap-2 py-1">
                    <span className="text-slate-500">php_version</span>
                    <span>
                      <code>{summary.php_runtime_id ?? "(unassigned)"}</code> →{" "}
                      <strong>{manifestCandidate.php_version}</strong>
                    </span>
                  </div>
                  <div className="grid grid-cols-[150px_1fr] gap-2 py-1">
                    <span className="text-slate-500">required_extensions</span>
                    <span>
                      {manifestCandidate.required_extensions.length > 0
                        ? manifestCandidate.required_extensions.join(", ")
                        : "(none)"}
                    </span>
                  </div>
                  <div className="grid grid-cols-[150px_1fr] gap-2 py-1">
                    <span className="text-slate-500">database</span>
                    <span>
                      <code>{discovery.database.connection ?? "(not set)"}</code> →{" "}
                      <strong>{manifestCandidate.database}</strong>
                    </span>
                  </div>
                  <div className="grid grid-cols-[150px_1fr] gap-2 py-1">
                    <span className="text-slate-500">domain_suffix</span>
                    <code className="font-semibold">{manifestCandidate.domain_suffix}</code>
                  </div>
                </div>
              </div>
            )}

            {manifestReport && (
              <div className="space-y-1 rounded border border-emerald-300 bg-emerald-50 p-2.5 text-[11px] text-emerald-900 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200">
                <div className="font-semibold">Apply Summary</div>
                {manifestReport.applied_items.map((item) => (
                  <div key={item}>✓ {item}</div>
                ))}
                {manifestReport.warnings.map((w) => (
                  <div key={w} className="text-amber-800 dark:text-amber-300">
                    ⚠ {w}
                  </div>
                ))}
              </div>
            )}

            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setManifestModalOpen(false)}
                className="rounded border border-slate-300 px-3 py-1 text-xs hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={manifestBusy || !manifestCandidate || !hasTauriBridge()}
                onClick={handleApplyManifest}
                className="rounded bg-sky-700 px-3 py-1 text-xs font-medium text-white hover:bg-sky-800 disabled:opacity-50"
              >
                Confirm &amp; Apply
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
