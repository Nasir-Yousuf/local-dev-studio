import { useState } from "react";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronUp,
  Database,
  ExternalLink,
  Folder,
  Globe,
  Mail,
  Play,
  Server,
  Square,
  Terminal,
} from "lucide-react";
import { MysqlDolphinIcon } from "../../components/BrandIcons";
import { EditorPickerButton } from "../../components/EditorPickerButton";
import type { MailCatcherStatus } from "../../api/tools";
import type {
  ApacheOverview,
  ComposerOverview,
  DoctorSnapshot,
  LogTailResult,
  MysqlOverview,
  NginxInstallation,
  OnboardingStatus,
  PhpOverview,
  PortConflictReport,
  StackStatus,
} from "../../types/ipc";
import type { ProjectServerStatus, ProjectSummaryView } from "../../types/projects";
import { stripVerbatimPath } from "../../utils/format";

export type RuntimeTabTarget = "quick" | "php" | "composer" | "nginx" | "apache" | "mysql" | "import";

interface HomeDashboardProps {
  bridgeAvailable: boolean;
  doctor: DoctorSnapshot | null;
  onboardingStatus: OnboardingStatus | null;
  phpOverview: PhpOverview | null;
  composerOverview: ComposerOverview | null;
  mysqlOverview: MysqlOverview | null;
  apacheOverview: ApacheOverview | null;
  nginxInstallations?: NginxInstallation[];
  stackStatus: StackStatus | null;
  mailCatcherStatus?: MailCatcherStatus | null;
  logs: LogTailResult | null;
  projects: ProjectSummaryView[];
  projectServers: Record<string, ProjectServerStatus>;
  selectedProjectId?: string | null;
  onSelectProject?: (projectId: string) => void;
  onViewAllProjects?: () => void;
  dataRoot?: string;
  showTechnicalDetails?: boolean;
  onToggleTechnicalDetails?: () => void;
  busy: boolean;
  bundledUnpacking?: boolean;
  bundledProgress?: { step: number; total: number; label: string; status: string; detail: string }[];
  onCreateProject: () => void;
  onOpenProjectDetail: (projectId: string) => void;
  onOpenProjectUrl: (url: string) => void;
  onOpenProjectTerminal: (projectId: string, projectName: string) => void;
  onStartProjectServer: (projectId: string) => void;
  onStopProjectServer?: (projectId: string) => void;
  onOpenRuntimesTab: (tab: RuntimeTabTarget) => void;
  onOpenDatabases: () => void;
  onOpenDoctor?: () => void;
  onOpenMailCatcher?: () => void;
  onStartAll?: () => void;
  onStopAll?: () => void;
  onOpenWeb?: () => void;
  onOpenPhpMyAdmin?: () => void;
  onOpenSystemTerminal?: () => void;
  onOpenDataRoot?: () => void;
  onRequestPortChange?: (conflict: PortConflictReport) => void;
  onToggleApache: (start: boolean) => void;
  onReloadApache?: () => void;
  onToggleNginx?: (start: boolean) => void;
  onReloadNginx?: () => void;
  onToggleMysql: (start: boolean) => void;
  onToggleMailCatcher?: (start: boolean) => void;
  onEditorError?: (msg: string) => void;
  onEditorOpened?: (editorName: string) => void;
}

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

function formatLogTimestamp(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parsedMs = Date.parse(trimmed);
  if (!Number.isNaN(parsedMs)) {
    const d = new Date(parsedMs);
    return `${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
  }
  const match = trimmed.match(/(\d{2}:\d{2}:\d{2})/);
  return match ? match[1] : null;
}

export function formatActivityLine(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) {
      const record = parsed as Record<string, unknown>;
      const fields =
        record.fields !== null && typeof record.fields === "object" && !Array.isArray(record.fields)
          ? (record.fields as Record<string, unknown>)
          : null;
      const rawMessage =
        typeof fields?.message === "string"
          ? fields.message
          : typeof record.message === "string"
            ? record.message
            : null;
      const message = rawMessage?.replace(/\s*\r?\n\s*/g, " ").trim() ?? "";
      const time = formatLogTimestamp(record.timestamp);
      const level =
        typeof record.level === "string" && record.level.trim()
          ? record.level.trim().toUpperCase()
          : "";
      if (message || level) {
        const prefix = `${time ? `[${time}] ` : ""}${level ? `${level}  ` : ""}`;
        return `${prefix}${message}`.trimEnd();
      }
    }
  } catch {
    // Plain-text log line — fall through to raw display.
  }
  return trimmed.replace(/\s*\r?\n\s*/g, " ");
}

function isRunningState(state: string | undefined): boolean {
  if (!state) return false;
  return state === "Running" || state === "Healthy" || state === "Starting" || state === "Degraded";
}

function ToggleSwitch({
  checked,
  disabled,
  label,
  onToggle,
}: {
  checked: boolean;
  disabled?: boolean;
  label: string;
  onToggle: (next: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={(e) => {
        e.stopPropagation();
        onToggle(!checked);
      }}
      className={`ld-switch ${checked ? "ld-switch-on" : "ld-switch-off"}`}
    >
      <span
        className={`ld-switch-thumb ${checked ? "translate-x-[16px]" : "translate-x-0"}`}
      />
    </button>
  );
}

export function HomeDashboard(props: HomeDashboardProps) {
  const [activityExpanded, setActivityExpanded] = useState(false);
  const [showAllProjects, setShowAllProjects] = useState(false);

  const phpManaged = props.phpOverview?.managed[0];
  const phpExternal = props.phpOverview?.external[0];
  const phpVersion = props.bridgeAvailable
    ? phpManaged?.info.version ?? phpExternal?.info.version ?? "Not installed"
    : "8.4.29";

  const compManaged = props.composerOverview?.managed[0];
  const compExternal = props.composerOverview?.external[0];
  const compVersion = props.bridgeAvailable
    ? compManaged?.version ?? compExternal?.version ?? "Not installed"
    : "2.11.4";

  const nginxActive =
    props.nginxInstallations?.find((n) => n.is_default) ?? props.nginxInstallations?.[0] ?? null;
  const nginxLabel = props.bridgeAvailable
    ? nginxActive
      ? `Nginx ${nginxActive.version}`
      : "Nginx"
    : "Nginx 1.30.9";
  const nginxPort = props.stackStatus?.nginx_port ?? 80;
  const nginxAutoFrom = props.stackStatus?.nginx_auto_port_from ?? null;
  const nginxRunning = props.bridgeAvailable
    ? isRunningState(props.stackStatus?.nginx_state)
    : false;
  const nginxReady = props.bridgeAvailable && Boolean(nginxActive);

  const apacheManaged = props.apacheOverview?.managed[0];
  const apacheExternal = props.apacheOverview?.external[0];
  const apacheLabel = props.bridgeAvailable
    ? apacheManaged
      ? `Apache ${apacheManaged.info.major}.${apacheManaged.info.minor}`
      : apacheExternal
        ? `Apache ${apacheExternal.info.major}.${apacheExternal.info.minor}`
        : "Apache"
    : "Apache 2.4";
  const apachePort =
    props.stackStatus?.apache_port ?? props.apacheOverview?.config_settings.port ?? 80;
  const apacheAutoFrom = props.stackStatus?.apache_auto_port_from ?? null;
  const apacheRunning = props.bridgeAvailable
    ? isRunningState(props.stackStatus?.apache_state)
    : false;
  const apacheReady = props.bridgeAvailable && Boolean(apacheManaged);

  const mysqlManaged = props.mysqlOverview?.managed[0];
  const mysqlExternal = props.mysqlOverview?.external[0];
  const mysqlInitialized = Boolean(props.mysqlOverview?.instances.some((i) => i.initialized));
  const mysqlLabel = props.bridgeAvailable
    ? mysqlManaged
      ? `MySQL ${mysqlManaged.info.version.series} LTS`
      : mysqlExternal
        ? `MySQL ${mysqlExternal.info.version.raw}`
        : "MySQL"
    : "MySQL 8.4 LTS";
  const mysqlPort =
    props.stackStatus?.mysql_port ??
    props.mysqlOverview?.instances.find((i) => i.initialized)?.port ??
    3306;
  const mysqlAutoFrom = props.stackStatus?.mysql_auto_port_from ?? null;
  const mysqlRunning = props.bridgeAvailable
    ? isRunningState(props.stackStatus?.mysql_state)
    : false;
  const mysqlReady = props.bridgeAvailable && mysqlInitialized;

  const mailPort = props.mailCatcherStatus?.port ?? 1025;
  const mailAutoFrom = props.mailCatcherStatus?.auto_shifted_from ?? null;
  const mailRunning = props.mailCatcherStatus?.running ?? false;
  const mailCount = props.mailCatcherStatus?.message_count ?? 0;

  const anyProjectServerRunning = props.bridgeAvailable
    ? Object.values(props.projectServers).some((s) => s.running)
    : false;
  const anyServiceRunning =
    nginxRunning || apacheRunning || mysqlRunning || mailRunning || anyProjectServerRunning;

  const dataRootLabel = stripVerbatimPath(
    props.dataRoot ?? props.doctor?.data_root ?? "C:\\LocalDev",
  );

  // Project rows (live Tauri data or clean preview rows when opened in browser)
  type RowStatus = "Running" | "Configured" | "Pending hosts" | "Stopped";
  const previewRows: {
    id: string;
    name: string;
    url: string;
    status: RowStatus;
    canOpen: boolean;
    serverRunning: boolean;
    isPreview: boolean;
  }[] = [
    {
      id: "preview-starter-blog",
      name: "starter-blog",
      url: "http://starter-blog.test",
      status: "Running",
      canOpen: true,
      serverRunning: true,
      isPreview: true,
    },
    {
      id: "preview-ecommerce",
      name: "ecommerce",
      url: "http://ecommerce.test",
      status: "Stopped",
      canOpen: false,
      serverRunning: false,
      isPreview: true,
    },
    {
      id: "preview-demo-shop",
      name: "demo-shop",
      url: "http://demo-shop.test",
      status: "Configured",
      canOpen: true,
      serverRunning: false,
      isPreview: true,
    },
  ];

  const projectRows = props.bridgeAvailable
    ? props.projects.map((p) => {
        const srv = props.projectServers[p.id];
        let status: RowStatus = "Stopped";
        if (srv?.running) {
          status = "Running";
        } else if (p.vhost_enabled && p.domain_state && p.domain_state !== "Active") {
          status = "Pending hosts";
        } else if (p.vhost_enabled) {
          status = "Configured";
        }
        const canOpen = Boolean(
          srv?.running ||
            (p.vhost_enabled && (nginxRunning || apacheRunning) && p.domain_state === "Active"),
        );
        return {
          id: p.id,
          name: p.name,
          url:
            srv?.running && srv.url
              ? srv.url
              : p.effective_url ?? (p.domain ? `http://${p.domain}` : "—"),
          status,
          canOpen,
          serverRunning: Boolean(srv?.running),
          isPreview: false,
        };
      })
    : previewRows;

  // Determine active project (defaults to first/most recent project) and keep it visible in top 3.
  const activeProjectId =
    props.selectedProjectId && projectRows.some((r) => r.id === props.selectedProjectId)
      ? props.selectedProjectId
      : projectRows[0]?.id ?? null;
  const activeProject = projectRows.find((r) => r.id === activeProjectId) ?? null;

  const COLLAPSED_PROJECT_LIMIT = 3;
  const orderedProjectRows =
    !showAllProjects && activeProjectId && projectRows.length > COLLAPSED_PROJECT_LIMIT
      ? (() => {
          const activeIdx = projectRows.findIndex((r) => r.id === activeProjectId);
          if (activeIdx >= COLLAPSED_PROJECT_LIMIT) {
            return [
              projectRows[activeIdx],
              ...projectRows.slice(0, activeIdx),
              ...projectRows.slice(activeIdx + 1),
            ];
          }
          return projectRows;
        })()
      : projectRows;
  const visibleProjectRows = showAllProjects
    ? orderedProjectRows
    : orderedProjectRows.slice(0, COLLAPSED_PROJECT_LIMIT);
  const hiddenProjectCount = Math.max(0, projectRows.length - COLLAPSED_PROJECT_LIMIT);

  // Port conflicts (ignore uninstalled web server / uninitialized MySQL; full list stays in Doctor)
  const hasWebServer = Boolean(
    props.nginxInstallations?.length || props.apacheOverview?.managed.length,
  );
  const portConflicts = (props.doctor?.port_conflicts ?? []).filter((c) => {
    if (!c.in_use) return false;
    if (c.service === "apache" && !props.apacheOverview?.managed.length) return false;
    if (c.service === "nginx" && !props.nginxInstallations?.length) return false;
    if (c.service === "web" && !hasWebServer) return false;
    if (c.service === "mysql" && !mysqlInitialized) return false;
    return true;
  });

  const unpackingActive = Boolean(
    props.bundledUnpacking ||
      (props.bundledProgress &&
        props.bundledProgress.some((p) => p.status === "running")),
  );
  const unpackingTotal = props.bundledProgress?.[0]?.total ?? 6;
  const unpackingDone = (props.bundledProgress ?? []).filter(
    (p) => p.status === "done" || p.status === "skipped",
  ).length;
  const unpackingPct = Math.max(
    12,
    Math.min(100, Math.round((unpackingDone / Math.max(1, unpackingTotal)) * 100)),
  );
  const unpackingLabel =
    props.bundledProgress?.find((p) => p.status === "running")?.label ??
    "Setting up bundled runtimes…";

  const activityLines = props.bridgeAvailable
    ? (props.logs?.lines ?? [])
        .filter((line) => line.trim().length > 0)
        .slice(-4)
        .reverse()
        .map(formatActivityLine)
    : [];

  return (
    <div className="mx-auto flex h-full w-full max-w-[920px] flex-col justify-between gap-6">
      {/* Main airy white workspace */}
      <div className="space-y-7 pt-1">
        {/* Slim bundled runtime unpacking bar (never shows scary Not Installed text while unpacking) */}
        {unpackingActive && (
          <div
            role="status"
            aria-live="polite"
            className="rounded-xl border border-blue-200/70 bg-blue-50/60 px-4 py-2.5 text-[12px] text-blue-900 dark:border-blue-500/25 dark:bg-blue-950/30 dark:text-blue-200"
          >
            <div className="flex items-center justify-between gap-2 pb-1.5">
              <span className="font-medium">Setting up {unpackingLabel}</span>
              <span className="font-mono text-[11px] tabular-nums opacity-80">
                {unpackingDone}/{unpackingTotal}
              </span>
            </div>
            <div className="h-1 w-full overflow-hidden rounded-full bg-blue-200/60 dark:bg-blue-900/60">
              <div
                className="h-full rounded-full bg-blue-600 transition-all duration-300"
                style={{ width: `${unpackingPct}%` }}
              />
            </div>
          </div>
        )}

        {/* A. Compact Environment Line */}
        <div className="flex flex-wrap items-center justify-between gap-2 pb-1 text-[12.5px] text-[var(--ld-text-secondary)]">
          <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1">
            <button
              type="button"
              onClick={() => props.onOpenRuntimesTab("php")}
              className="font-medium text-[var(--ld-text)] hover:text-[var(--ld-accent)] cursor-pointer"
            >
              PHP {phpVersion}
            </button>
            <span className="text-slate-300 dark:text-zinc-600" aria-hidden="true">
              •
            </span>
            <button
              type="button"
              onClick={() => props.onOpenRuntimesTab("composer")}
              className="font-medium text-[var(--ld-text)] hover:text-[var(--ld-accent)] cursor-pointer"
            >
              Composer {compVersion}
            </button>
            <span className="text-slate-300 dark:text-zinc-600" aria-hidden="true">
              •
            </span>
            <span className="font-mono text-[12px]" title={dataRootLabel}>
              {dataRootLabel}
            </span>
          </div>

          <div className="flex items-center gap-3">
            {props.onToggleTechnicalDetails && (
              <button
                type="button"
                onClick={props.onToggleTechnicalDetails}
                className="text-[12px] text-[var(--ld-text-secondary)] hover:text-[var(--ld-text)] cursor-pointer"
              >
                {props.showTechnicalDetails ? "Hide Details" : "Show Details"}
              </button>
            )}
          </div>
        </div>

        {/* Calm inline port conflict notice (shown only when a port is actually occupied) */}
        {portConflicts.map((conflict) => (
          <div
            key={conflict.service}
            role="alert"
            className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-amber-300/70 bg-amber-50/70 px-3.5 py-2 text-[12.5px] text-amber-900 dark:border-amber-500/30 dark:bg-amber-950/35 dark:text-amber-200"
          >
            <span className="inline-flex items-center gap-2">
              <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
              <span>
                <strong className="capitalize">{conflict.service}</strong> port{" "}
                <strong>:{conflict.configured_port}</strong> is in use by another app.
              </span>
            </span>
            {conflict.suggested_port && props.onRequestPortChange && (
              <button
                type="button"
                onClick={() => props.onRequestPortChange!(conflict)}
                className="ld-btn border-amber-400 bg-white px-2.5 py-1 text-[11.5px] font-medium text-amber-900 hover:bg-amber-100 dark:border-amber-500/40 dark:bg-amber-900/40 dark:text-amber-100"
              >
                Use {conflict.suggested_port}
              </button>
            )}
          </div>
        ))}

        {/* B. Clean 3-Column Service Rows (Laragon Clarity — Zero Heavy Boxes) */}
        <section aria-label="Services" className="divide-y divide-[var(--ld-border)] border-y border-[var(--ld-border)]">
          {/* Row 1: Nginx (bundled by default) */}
          <div className="grid grid-cols-[minmax(0,1.5fr)_minmax(72px,0.6fr)_minmax(110px,1fr)] items-center gap-4 py-3.5">
            <div className="flex min-w-0 items-center gap-3">
              {nginxReady && props.onToggleNginx ? (
                <ToggleSwitch
                  checked={nginxRunning}
                  disabled={props.busy}
                  label="Toggle Nginx Web Server"
                  onToggle={props.onToggleNginx}
                />
              ) : (
                <span
                  className="h-2.5 w-2.5 shrink-0 rounded-full bg-slate-300 dark:bg-zinc-600"
                  aria-hidden="true"
                />
              )}
              <Server className="h-4 w-4 shrink-0 text-emerald-600/80 dark:text-emerald-400/80" />
              <button
                type="button"
                onClick={() => props.onOpenRuntimesTab("nginx")}
                className="truncate text-[14px] font-medium text-[var(--ld-text)] hover:text-[var(--ld-accent)] cursor-pointer"
              >
                {nginxLabel}
              </button>
              {props.showTechnicalDetails && props.stackStatus?.nginx_pid && (
                <span className="font-mono text-[11px] text-[var(--ld-text-secondary)]">
                  PID {props.stackStatus.nginx_pid}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5 font-mono text-[13.5px] tabular-nums text-[var(--ld-text)]">
              <span>{nginxPort}</span>
              {nginxAutoFrom && nginxAutoFrom !== nginxPort && (
                <span
                  className="font-sans text-[11px] font-normal text-[var(--ld-text-secondary)]"
                  title={`Port ${nginxAutoFrom} is used by another app, so LocalDev Studio chose ${nginxPort} automatically.`}
                >
                  (auto)
                </span>
              )}
            </div>

            <div className="flex items-center justify-end gap-3 text-[12.5px]">
              {!nginxReady ? (
                <span className="text-[var(--ld-text-secondary)]">
                  {unpackingActive
                    ? "Setting up…"
                    : props.bridgeAvailable
                      ? "Ready soon"
                      : "Bundled"}
                </span>
              ) : nginxRunning && props.onReloadNginx ? (
                <button
                  type="button"
                  disabled={props.busy}
                  onClick={props.onReloadNginx}
                  className="font-medium text-[var(--ld-accent)] hover:underline disabled:opacity-50 cursor-pointer"
                >
                  Reload
                </button>
              ) : (
                <span
                  className={
                    nginxRunning
                      ? "font-medium text-emerald-600 dark:text-emerald-400"
                      : "text-[var(--ld-text-secondary)]"
                  }
                >
                  {nginxRunning ? "Running" : "Stopped"}
                </span>
              )}
            </div>
          </div>

          {/* Optional Row: Apache (only shown when user explicitly installed a managed Apache runtime) */}
          {apacheReady && (
          <div className="grid grid-cols-[minmax(0,1.5fr)_minmax(72px,0.6fr)_minmax(110px,1fr)] items-center gap-4 py-3.5">
            <div className="flex min-w-0 items-center gap-3">
              {apacheReady ? (
                <ToggleSwitch
                  checked={apacheRunning}
                  disabled={props.busy}
                  label="Toggle Apache HTTP Server"
                  onToggle={props.onToggleApache}
                />
              ) : (
                <span
                  className="h-2.5 w-2.5 shrink-0 rounded-full bg-slate-300 dark:bg-zinc-600"
                  aria-hidden="true"
                />
              )}
              <Server className="h-4 w-4 shrink-0 text-slate-400 dark:text-zinc-500" />
              <button
                type="button"
                onClick={() => props.onOpenRuntimesTab("apache")}
                className="truncate text-[14px] font-medium text-[var(--ld-text)] hover:text-[var(--ld-accent)] cursor-pointer"
              >
                {apacheLabel}
              </button>
              {props.showTechnicalDetails && props.stackStatus?.apache_pid && (
                <span className="font-mono text-[11px] text-[var(--ld-text-secondary)]">
                  PID {props.stackStatus.apache_pid}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5 font-mono text-[13.5px] tabular-nums text-[var(--ld-text)]">
              <span>{apachePort}</span>
              {apacheAutoFrom && apacheAutoFrom !== apachePort && (
                <span
                  className="font-sans text-[11px] font-normal text-[var(--ld-text-secondary)]"
                  title={`Port ${apacheAutoFrom} is used by another app, so LocalDev Studio chose ${apachePort} automatically.`}
                >
                  (auto)
                </span>
              )}
            </div>

            <div className="flex items-center justify-end gap-3 text-[12.5px]">
              {!apacheReady ? (
                <>
                  <span className="text-[var(--ld-text-secondary)]">
                    {apacheExternal ? "External detected" : "Not installed"}
                  </span>
                  <button
                    type="button"
                    onClick={() => props.onOpenRuntimesTab("apache")}
                    className="whitespace-nowrap font-medium text-[var(--ld-accent)] hover:underline cursor-pointer"
                  >
                    Install Apache →
                  </button>
                </>
              ) : apacheRunning && props.onReloadApache ? (
                <button
                  type="button"
                  disabled={props.busy}
                  onClick={props.onReloadApache}
                  className="font-medium text-[var(--ld-accent)] hover:underline disabled:opacity-50 cursor-pointer"
                >
                  Reload
                </button>
              ) : (
                <span
                  className={
                    apacheRunning
                      ? "font-medium text-emerald-600 dark:text-emerald-400"
                      : "text-[var(--ld-text-secondary)]"
                  }
                >
                  {apacheRunning ? "Running" : "Stopped"}
                </span>
              )}
            </div>
          </div>
          )}

          {/* Row 2: MySQL */}
          <div className="grid grid-cols-[minmax(0,1.5fr)_minmax(72px,0.6fr)_minmax(110px,1fr)] items-center gap-4 py-3.5">
            <div className="flex min-w-0 items-center gap-3">
              {mysqlReady ? (
                <ToggleSwitch
                  checked={mysqlRunning}
                  disabled={props.busy}
                  label="Toggle MySQL 8.4 LTS"
                  onToggle={props.onToggleMysql}
                />
              ) : (
                <span
                  className="h-2.5 w-2.5 shrink-0 rounded-full bg-slate-300 dark:bg-zinc-600"
                  aria-hidden="true"
                />
              )}
              <MysqlDolphinIcon className="h-4.5 w-4.5 shrink-0" />
              <button
                type="button"
                onClick={props.onOpenDatabases}
                className="truncate text-[14px] font-medium text-[var(--ld-text)] hover:text-[var(--ld-accent)] cursor-pointer"
              >
                {mysqlLabel}
              </button>
              {props.showTechnicalDetails && props.stackStatus?.mysql_pid && (
                <span className="font-mono text-[11px] text-[var(--ld-text-secondary)]">
                  PID {props.stackStatus.mysql_pid}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5 font-mono text-[13.5px] tabular-nums text-[var(--ld-text)]">
              <span>{mysqlPort}</span>
              {mysqlAutoFrom && mysqlAutoFrom !== mysqlPort && (
                <span
                  className="font-sans text-[11px] font-normal text-[var(--ld-text-secondary)]"
                  title={`Port ${mysqlAutoFrom} is used by another app, so LocalDev Studio chose ${mysqlPort} automatically.`}
                >
                  (auto)
                </span>
              )}
            </div>

            <div className="flex items-center justify-end gap-3 text-[12.5px]">
              {!mysqlReady ? (
                <>
                  <span className="text-[var(--ld-text-secondary)]">
                    {mysqlManaged
                      ? "Not initialized"
                      : mysqlExternal
                        ? "External detected"
                        : "Not installed"}
                  </span>
                  <button
                    type="button"
                    onClick={() => props.onOpenRuntimesTab("mysql")}
                    className="whitespace-nowrap font-medium text-[var(--ld-accent)] hover:underline cursor-pointer"
                  >
                    Setup →
                  </button>
                </>
              ) : mysqlRunning && props.onOpenPhpMyAdmin ? (
                <button
                  type="button"
                  disabled={props.busy}
                  onClick={props.onOpenPhpMyAdmin}
                  className="font-medium text-[var(--ld-accent)] hover:underline disabled:opacity-50 cursor-pointer"
                >
                  phpMyAdmin
                </button>
              ) : (
                <span
                  className={
                    mysqlRunning
                      ? "font-medium text-emerald-600 dark:text-emerald-400"
                      : "text-[var(--ld-text-secondary)]"
                  }
                >
                  {mysqlRunning ? "Running" : "Stopped"}
                </span>
              )}
            </div>
          </div>

          {/* Row 3: Mail Catcher */}
          {props.onToggleMailCatcher && (
            <div className="grid grid-cols-[minmax(0,1.5fr)_minmax(72px,0.6fr)_minmax(110px,1fr)] items-center gap-4 py-3.5">
              <div className="flex min-w-0 items-center gap-3">
                {props.bridgeAvailable ? (
                  <ToggleSwitch
                    checked={mailRunning}
                    disabled={props.busy}
                    label="Toggle Mail Catcher"
                    onToggle={props.onToggleMailCatcher}
                  />
                ) : (
                  <span
                    className="h-2.5 w-2.5 shrink-0 rounded-full bg-slate-300 dark:bg-zinc-600"
                    aria-hidden="true"
                  />
                )}
                <Mail className="h-4 w-4 shrink-0 text-slate-400 dark:text-zinc-500" />
                <button
                  type="button"
                  onClick={props.onOpenMailCatcher}
                  className="truncate text-[14px] font-medium text-[var(--ld-text)] hover:text-[var(--ld-accent)] cursor-pointer"
                >
                  Mail Catcher
                </button>
              </div>

              <div className="flex items-center gap-1.5 font-mono text-[13.5px] tabular-nums text-[var(--ld-text)]">
                <span>{mailPort}</span>
                {mailAutoFrom && mailAutoFrom !== mailPort && (
                  <span
                    className="font-sans text-[11px] font-normal text-[var(--ld-text-secondary)]"
                    title={`Port ${mailAutoFrom} is used by another app, so LocalDev Studio chose ${mailPort} automatically.`}
                  >
                    (auto)
                  </span>
                )}
              </div>

              <div className="flex items-center justify-end gap-3 text-[12.5px]">
                {mailRunning && props.onOpenMailCatcher ? (
                  <button
                    type="button"
                    onClick={props.onOpenMailCatcher}
                    className="font-medium text-[var(--ld-accent)] hover:underline cursor-pointer"
                  >
                    Inbox ({mailCount})
                  </button>
                ) : (
                  <span className="text-[var(--ld-text-secondary)]">
                    {props.bridgeAvailable ? "Stopped" : "Preview"}
                  </span>
                )}
              </div>
            </div>
          )}
        </section>

        {/* C. Minimal Projects List */}
        <section aria-label="Projects" className="space-y-1">
          <div className="flex items-center justify-between pb-1.5">
            <h2 className="text-[12px] font-semibold uppercase tracking-wider text-[var(--ld-text-secondary)]">
              Projects ({projectRows.length})
            </h2>
            {activeProject && (
              <span className="text-[11.5px] text-[var(--ld-text-secondary)]">
                Active: <strong className="font-medium text-[var(--ld-text)]">{activeProject.name}</strong>
              </span>
            )}
          </div>

          {projectRows.length === 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--ld-border)] py-5">
              <p className="text-[13px] text-[var(--ld-text-secondary)]">
                No Laravel projects yet — launch one in seconds with zero MySQL setup.
              </p>
              <button
                type="button"
                onClick={props.onCreateProject}
                className="ld-btn-primary"
              >
                + Create Your First Laravel Project (Instant SQLite)
              </button>
            </div>
          ) : (
            <>
              <div
                role="radiogroup"
                aria-label="Active project selector"
                className="divide-y divide-[var(--ld-border)] border-t border-[var(--ld-border)]"
              >
                {visibleProjectRows.map((row) => {
                  const isActive = row.id === activeProjectId;
                  return (
                    <div
                      key={row.id}
                      className={`flex flex-wrap items-center justify-between gap-3 py-3 transition-colors ${
                        isActive
                          ? "bg-[var(--ld-bg-selected-row)]/55"
                          : "hover:bg-[var(--ld-bg-hover)]/60"
                      }`}
                    >
                      <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2.5 pl-1.5">
                        <button
                          type="button"
                          role="radio"
                          aria-checked={isActive}
                          aria-label={`Select ${row.name} as active project`}
                          title={isActive ? `${row.name} is the active project for the bottom toolbar` : `Set ${row.name} as active project`}
                          onClick={() => props.onSelectProject?.(row.id)}
                          className={`inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full border transition cursor-pointer ${
                            isActive
                              ? "border-[var(--ld-accent)] bg-[var(--ld-accent)] text-white"
                              : "border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] text-transparent hover:border-[var(--ld-accent)]"
                          }`}
                        >
                          <Check className="h-3 w-3 stroke-[2.5]" />
                        </button>
                        <span
                          className={`h-2 w-2 shrink-0 rounded-full ${
                            row.status === "Running"
                              ? "bg-emerald-500"
                              : row.status === "Pending hosts"
                                ? "bg-amber-500"
                                : row.status === "Configured"
                                  ? "bg-blue-500"
                                  : "bg-slate-300 dark:bg-zinc-600"
                          }`}
                          aria-hidden="true"
                        />
                        <button
                          type="button"
                          onClick={() => props.onOpenProjectDetail(row.id)}
                          className="truncate text-[13.5px] font-medium text-[var(--ld-text)] hover:text-[var(--ld-accent)] cursor-pointer"
                        >
                          {row.name}
                        </button>
                        {row.url !== "—" && (
                          <button
                            type="button"
                            onClick={() =>
                              row.isPreview
                                ? props.onOpenProjectDetail(row.id)
                                : props.onOpenProjectUrl(row.url)
                            }
                            className="truncate font-mono text-[12px] text-[var(--ld-text-secondary)] hover:text-[var(--ld-accent)] hover:underline cursor-pointer"
                          >
                            {row.url}
                          </button>
                        )}
                        {row.status !== "Stopped" && (
                          <span className="text-[11px] text-[var(--ld-text-secondary)]">
                            {row.status}
                          </span>
                        )}
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5 pr-1">
                        {row.canOpen ? (
                          <>
                            <button
                              type="button"
                              onClick={() =>
                                row.isPreview
                                  ? props.onOpenProjectDetail(row.id)
                                  : props.onOpenProjectUrl(row.url)
                              }
                              className="ld-btn px-2.5 py-1 text-[12px]"
                            >
                              <ExternalLink className="h-3 w-3" />
                              Open
                            </button>
                            {row.serverRunning && props.onStopProjectServer && (
                              <button
                                type="button"
                                disabled={props.busy}
                                onClick={() => props.onStopProjectServer!(row.id)}
                                className="ld-btn px-2.5 py-1 text-[12px]"
                              >
                                <Square className="h-3 w-3" />
                                Stop
                              </button>
                            )}
                          </>
                        ) : (
                          <button
                            type="button"
                            disabled={props.busy}
                            onClick={() =>
                              row.isPreview
                                ? props.onOpenProjectDetail(row.id)
                                : props.onStartProjectServer(row.id)
                            }
                            className="ld-btn px-2.5 py-1 text-[12px]"
                          >
                            <Play className="h-3 w-3" />
                            Start
                          </button>
                        )}

                        {!row.isPreview && (
                          <EditorPickerButton
                            projectId={row.id}
                            compact
                            onError={props.onEditorError}
                            onOpened={props.onEditorOpened}
                          />
                        )}

                        <button
                          type="button"
                          onClick={() => props.onOpenProjectTerminal(row.id, row.name)}
                          className="ld-btn px-2.5 py-1 text-[12px]"
                        >
                          <Terminal className="h-3 w-3" />
                          Terminal
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>

              {(hiddenProjectCount > 0 || props.onViewAllProjects) && (
                <div className="flex flex-wrap items-center justify-between gap-2 pt-2.5">
                  {hiddenProjectCount > 0 ? (
                    <button
                      type="button"
                      onClick={() => setShowAllProjects((v) => !v)}
                      className="inline-flex items-center gap-1 rounded-full border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-3 py-1 text-[12px] font-medium text-[var(--ld-text)] transition hover:bg-[var(--ld-bg-hover)] cursor-pointer"
                    >
                      {showAllProjects ? (
                        <>
                          Show fewer <ChevronUp className="h-3.5 w-3.5 text-[var(--ld-text-secondary)]" />
                        </>
                      ) : (
                        <>
                          Show {hiddenProjectCount} more{" "}
                          {hiddenProjectCount === 1 ? "project" : "projects"}{" "}
                          <ChevronDown className="h-3.5 w-3.5 text-[var(--ld-text-secondary)]" />
                        </>
                      )}
                    </button>
                  ) : (
                    <span />
                  )}
                  {props.onViewAllProjects && (
                    <button
                      type="button"
                      onClick={props.onViewAllProjects}
                      className="text-[12px] font-medium text-[var(--ld-accent)] hover:underline cursor-pointer"
                    >
                      All Projects →
                    </button>
                  )}
                </div>
              )}
            </>
          )}
        </section>

        {/* Technical Details only: quiet collapsible activity tail */}
        {props.showTechnicalDetails && (
          <div className="border-t border-[var(--ld-border)] pt-2">
            <button
              type="button"
              onClick={() => setActivityExpanded((v) => !v)}
              className="flex w-full items-center justify-between py-1.5 text-left text-[12px] font-medium text-[var(--ld-text-secondary)] hover:text-[var(--ld-text)] cursor-pointer"
            >
              <span>Recent Activity</span>
              {activityExpanded ? (
                <ChevronUp className="h-3.5 w-3.5" />
              ) : (
                <ChevronDown className="h-3.5 w-3.5" />
              )}
            </button>
            {(activityExpanded || activityLines.length > 0) && (
              <div className="mt-1 space-y-1 text-[11.5px] text-[var(--ld-text-secondary)]">
                {activityLines.length === 0 ? (
                  <p>No recent activity recorded yet.</p>
                ) : (
                  activityLines.map((line, i) => (
                    <div
                      key={`${i}-${line.slice(0, 12)}`}
                      title={line}
                      className="overflow-hidden text-ellipsis whitespace-pre font-mono text-[11px]"
                    >
                      {line}
                    </div>
                  ))
                )}
              </div>
            )}
          </div>
        )}
      </div>

      {/* D. Classic Laragon 5-Button Action Bar (Pinned Cleanly at Bottom) */}
      <div
        className="shrink-0 grid grid-cols-5 gap-2.5 border-t border-[var(--ld-border)] pt-4 pb-1"
        role="toolbar"
        aria-label="Quick stack actions"
      >
        {anyServiceRunning && props.onStopAll ? (
          <button
            type="button"
            disabled={props.busy || !props.bridgeAvailable}
            onClick={props.onStopAll}
            className="ld-action-btn"
          >
            <Square className="h-4 w-4 text-rose-600 dark:text-rose-400" />
            <span>Stop All</span>
          </button>
        ) : (
          <button
            type="button"
            disabled={props.busy || !props.bridgeAvailable || !props.onStartAll}
            onClick={props.onStartAll}
            className="ld-action-btn"
          >
            <Play className="h-4 w-4 text-emerald-600 dark:text-emerald-400" />
            <span>Start All</span>
          </button>
        )}

        <button
          type="button"
          title={activeProject ? `Open ${activeProject.name} in browser` : "Open web app"}
          onClick={
            props.onOpenWeb ??
            (() => {
              if (activeProject && activeProject.canOpen && activeProject.url !== "—") {
                props.onOpenProjectUrl(activeProject.url);
              } else {
                const firstOpen = projectRows.find((r) => r.canOpen && r.url !== "—");
                if (firstOpen) props.onOpenProjectUrl(firstOpen.url);
                else props.onCreateProject();
              }
            })
          }
          className="ld-action-btn"
        >
          <Globe className="h-4 w-4 text-slate-600 dark:text-zinc-300" />
          <span>Web</span>
        </button>

        <button
          type="button"
          title="Auto-start MySQL & phpMyAdmin and open in browser"
          onClick={props.onOpenPhpMyAdmin ?? props.onOpenDatabases}
          className="ld-action-btn"
        >
          <Database className="h-4 w-4 text-slate-600 dark:text-zinc-300" />
          <span>Database</span>
        </button>

        <button
          type="button"
          title={
            activeProject
              ? `Open PowerShell in ${activeProject.name} with isolated PHP + Composer`
              : "Open PowerShell in projects root"
          }
          onClick={
            props.onOpenSystemTerminal ??
            (() => {
              const target = activeProject ?? projectRows[0];
              if (target) props.onOpenProjectTerminal(target.id, target.name);
              else props.onCreateProject();
            })
          }
          className="ld-action-btn"
        >
          <Terminal className="h-4 w-4 text-slate-600 dark:text-zinc-300" />
          <span>Terminal</span>
        </button>

        <button
          type="button"
          title={
            activeProject
              ? `Open ${activeProject.name} folder in File Explorer`
              : "Open projects root folder in File Explorer"
          }
          disabled={!props.bridgeAvailable || !props.onOpenDataRoot}
          onClick={props.onOpenDataRoot}
          className="ld-action-btn"
        >
          <Folder className="h-4 w-4 text-slate-600 dark:text-zinc-300" />
          <span>Root</span>
        </button>
      </div>
    </div>
  );
}
