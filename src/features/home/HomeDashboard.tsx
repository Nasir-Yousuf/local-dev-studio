import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Clock,
  Database,
  ExternalLink,
  Folder,
  FolderOpen,
  Mail,
  Play,
  Plus,
  Server,
  Square,
  Stethoscope,
  Terminal,
} from "lucide-react";
import {
  ComposerBoxIcon,
  MysqlDolphinIcon,
  PhpBadgeIcon,
} from "../../components/BrandIcons";
import { EditorPickerButton } from "../../components/EditorPickerButton";
import type { MailCatcherStatus } from "../../api/tools";
import type {
  ApacheOverview,
  ComposerOverview,
  DoctorSnapshot,
  LogTailResult,
  MysqlOverview,
  OnboardingStatus,
  PhpOverview,
  PortConflictReport,
  StackStatus,
} from "../../types/ipc";
import type { ProjectServerStatus, ProjectSummaryView } from "../../types/projects";
import { stripVerbatimPath } from "../../utils/format";

export type RuntimeTabTarget = "quick" | "php" | "composer" | "apache" | "mysql" | "import";

interface HomeDashboardProps {
  bridgeAvailable: boolean;
  doctor: DoctorSnapshot | null;
  onboardingStatus: OnboardingStatus | null;
  phpOverview: PhpOverview | null;
  composerOverview: ComposerOverview | null;
  mysqlOverview: MysqlOverview | null;
  apacheOverview: ApacheOverview | null;
  stackStatus: StackStatus | null;
  mailCatcherStatus?: MailCatcherStatus | null;
  logs: LogTailResult | null;
  projects: ProjectSummaryView[];
  projectServers: Record<string, ProjectServerStatus>;
  dataRoot?: string;
  showTechnicalDetails?: boolean;
  busy: boolean;
  onCreateProject: () => void;
  onOpenProjectDetail: (projectId: string) => void;
  onOpenProjectUrl: (url: string) => void;
  onOpenProjectTerminal: (projectId: string, projectName: string) => void;
  onStartProjectServer: (projectId: string) => void;
  onOpenRuntimesTab: (tab: RuntimeTabTarget) => void;
  onOpenDatabases: () => void;
  onOpenDoctor?: () => void;
  onOpenMailCatcher?: () => void;
  onStartAll?: () => void;
  onStopAll?: () => void;
  onOpenPhpMyAdmin?: () => void;
  onOpenDataRoot?: () => void;
  onRequestPortChange?: (conflict: PortConflictReport) => void;
  onToggleApache: (start: boolean) => void;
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
        className={`ld-switch-thumb ${checked ? "translate-x-[18px]" : "translate-x-0"}`}
      />
    </button>
  );
}

export function HomeDashboard(props: HomeDashboardProps) {
  const [activityExpanded, setActivityExpanded] = useState(false);

  const phpManaged = props.phpOverview?.managed[0];
  const phpExternal = props.phpOverview?.external[0];
  const phpVersion = props.bridgeAvailable
    ? phpManaged?.info.version ?? phpExternal?.info.version ?? "Not installed"
    : "8.4.29";
  const phpReady = props.bridgeAvailable ? Boolean(phpManaged) : true;

  const compManaged = props.composerOverview?.managed[0];
  const compExternal = props.composerOverview?.external[0];
  const compVersion = props.bridgeAvailable
    ? compManaged?.version ?? compExternal?.version ?? "Not installed"
    : "2.11.4";
  const compReady = props.bridgeAvailable ? Boolean(compManaged) : true;

  const apacheManaged = props.apacheOverview?.managed[0];
  const apacheExternal = props.apacheOverview?.external[0];
  const apacheVersion = props.bridgeAvailable
    ? apacheManaged
      ? `${apacheManaged.info.major}.${apacheManaged.info.minor}`
      : apacheExternal
        ? `${apacheExternal.info.major}.${apacheExternal.info.minor}`
        : "Not installed"
    : "2.4";
  const apachePort = props.stackStatus?.apache_port ?? props.apacheOverview?.config_settings.port ?? 80;
  const apacheRunning = props.bridgeAvailable
    ? isRunningState(props.stackStatus?.apache_state)
    : true;
  const canToggleApache = props.bridgeAvailable ? Boolean(apacheManaged) : false;

  const mysqlManaged = props.mysqlOverview?.managed[0];
  const mysqlExternal = props.mysqlOverview?.external[0];
  const mysqlVersion = props.bridgeAvailable
    ? mysqlManaged
      ? `${mysqlManaged.info.version.series} LTS`
      : mysqlExternal
        ? mysqlExternal.info.version.raw
        : "Not installed"
    : "8.4 LTS";
  const mysqlPort =
    props.stackStatus?.mysql_port ??
    props.mysqlOverview?.instances.find((i) => i.initialized)?.port ??
    3306;
  const mysqlRunning = props.bridgeAvailable
    ? isRunningState(props.stackStatus?.mysql_state)
    : false;
  const canToggleMysql = props.bridgeAvailable
    ? Boolean(props.mysqlOverview?.instances.some((i) => i.initialized))
    : false;

  const mailPort = props.mailCatcherStatus?.port ?? 1025;
  const mailRunning = props.mailCatcherStatus?.running ?? false;
  const anyServiceRunning = apacheRunning || mysqlRunning || mailRunning;

  const dataRootLabel = stripVerbatimPath(
    props.dataRoot ?? props.doctor?.data_root ?? "C:\\LocalDev",
  );

  // Build project rows (live Tauri data or browser preview sample rows)
  type RowStatus = "Running" | "Configured" | "Pending hosts" | "Stopped";
  const previewRows: {
    id: string;
    name: string;
    url: string;
    status: RowStatus;
    canOpen: boolean;
    isPreview: boolean;
  }[] = [
    {
      id: "preview-starter-blog",
      name: "starter-blog",
      url: "http://starter-blog.test",
      status: "Running",
      canOpen: true,
      isPreview: true,
    },
    {
      id: "preview-ecommerce",
      name: "ecommerce",
      url: "http://ecommerce.test",
      status: "Stopped",
      canOpen: false,
      isPreview: true,
    },
    {
      id: "preview-demo-shop",
      name: "demo-shop",
      url: "http://demo-shop.test",
      status: "Configured",
      canOpen: true,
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
          srv?.running || (p.vhost_enabled && apacheRunning && p.domain_state === "Active"),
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
          isPreview: false,
        };
      })
    : previewRows;

  // Recent Activity lines (parsed cleanly from JSONL)
  const activityLines = props.bridgeAvailable
    ? (props.logs?.lines ?? [])
        .filter((line) => line.trim().length > 0)
        .slice(-4)
        .reverse()
        .map(formatActivityLine)
    : [
        "Apache 2.4 started on port 80",
        "PHP 8.4 initialized successfully",
        "MySQL 8.4 listening on port 3306",
      ];

  // Compact System Doctor health check (ignoring developer-only msvc_build_tools)
  const portConflicts = (props.doctor?.port_conflicts ?? []).filter((c) => c.in_use);
  const missingUserPrereqs = (props.doctor?.prerequisites ?? []).filter(
    (p) => p.id !== "msvc_build_tools" && p.state === "missing",
  );
  const dataRootMissing = props.onboardingStatus?.data_root_missing ?? false;
  const doctorHealthy =
    !dataRootMissing && portConflicts.length === 0 && missingUserPrereqs.length === 0;

  const showActivity = Boolean(props.showTechnicalDetails || activityExpanded);

  return (
    <div className="space-y-3.5 pb-2">
      {/* 1. Laragon-style Top Quick Action Strip */}
      <div className="ld-card flex flex-wrap items-center gap-2 px-3.5 py-2.5">
        {anyServiceRunning && props.onStopAll ? (
          <button
            type="button"
            disabled={props.busy || !props.bridgeAvailable}
            onClick={props.onStopAll}
            className="ld-btn h-8 border-rose-300 text-rose-700 hover:bg-rose-50 dark:border-rose-500/35 dark:text-rose-300 dark:hover:bg-rose-500/10"
          >
            <Square className="h-3.5 w-3.5" />
            Stop All
          </button>
        ) : (
          <button
            type="button"
            disabled={props.busy || !props.bridgeAvailable || !props.onStartAll}
            onClick={props.onStartAll}
            className="ld-btn h-8 border-emerald-300 text-emerald-700 hover:bg-emerald-50 dark:border-emerald-500/35 dark:text-emerald-300 dark:hover:bg-emerald-500/10"
          >
            <Play className="h-3.5 w-3.5" />
            Start All
          </button>
        )}

        <button
          type="button"
          onClick={props.onCreateProject}
          className="ld-btn-primary h-8"
        >
          <Plus className="h-3.5 w-3.5" />
          New Laravel Project
        </button>

        <button
          type="button"
          onClick={props.onOpenPhpMyAdmin ?? props.onOpenDatabases}
          className="ld-btn h-8"
        >
          <Database className="h-3.5 w-3.5" />
          Database (phpMyAdmin)
        </button>

        <button
          type="button"
          onClick={() => {
            const first = projectRows[0];
            if (first) props.onOpenProjectTerminal(first.id, first.name);
            else props.onCreateProject();
          }}
          className="ld-btn h-8"
        >
          <Terminal className="h-3.5 w-3.5" />
          Terminal
        </button>

        {props.onOpenDataRoot && (
          <button
            type="button"
            disabled={!props.bridgeAvailable}
            onClick={props.onOpenDataRoot}
            title={`Open ${dataRootLabel}`}
            className="ld-btn ml-auto h-8 max-w-[260px]"
          >
            <FolderOpen className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate font-mono text-[11.5px]">{dataRootLabel}</span>
          </button>
        )}
      </div>

      {/* Actionable Port Conflict Banner (shown only when a conflict exists) */}
      {portConflicts.map((conflict) => (
        <div
          key={conflict.service}
          role="alert"
          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-400/40 bg-amber-50 px-3.5 py-2 text-[12px] text-amber-900 dark:border-amber-500/35 dark:bg-amber-950/40 dark:text-amber-200"
        >
          <span className="inline-flex items-center gap-2">
            <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
            <span>
              <strong className="capitalize">{conflict.service}</strong> port{" "}
              <strong>:{conflict.configured_port}</strong> is already in use by another app.
            </span>
          </span>
          {conflict.suggested_port && props.onRequestPortChange && (
            <button
              type="button"
              onClick={() => props.onRequestPortChange!(conflict)}
              className="ld-btn border-amber-400 bg-white px-2.5 py-1 text-[11.5px] font-medium text-amber-900 hover:bg-amber-100 dark:border-amber-500/40 dark:bg-amber-900/40 dark:text-amber-100"
            >
              Switch to {conflict.suggested_port}
            </button>
          )}
        </div>
      ))}

      {/* 2. Clean Service List + 1-line PHP/Composer Status Bar */}
      <div className="ld-card overflow-hidden">
        {/* Compact 1-line PHP & Composer bar */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-4 py-2 text-[12px]">
          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              onClick={() => props.onOpenRuntimesTab("php")}
              className="inline-flex items-center gap-1.5 font-medium text-slate-800 hover:text-blue-600 dark:text-zinc-200 dark:hover:text-blue-400 cursor-pointer"
            >
              <PhpBadgeIcon className="h-4 w-6 shrink-0" />
              <span>PHP {phpVersion}</span>
              <span className={phpReady ? "ld-pill-ready" : "ld-pill-muted"}>
                {phpReady ? "Ready" : "Not Installed"}
              </span>
            </button>
            <span className="text-slate-300 dark:text-zinc-600">•</span>
            <button
              type="button"
              onClick={() => props.onOpenRuntimesTab("composer")}
              className="inline-flex items-center gap-1.5 font-medium text-slate-800 hover:text-blue-600 dark:text-zinc-200 dark:hover:text-blue-400 cursor-pointer"
            >
              <ComposerBoxIcon className="h-3.5 w-3.5 shrink-0" />
              <span>Composer {compVersion}</span>
              <span className={compReady ? "ld-pill-ready" : "ld-pill-muted"}>
                {compReady ? "Ready" : "Not Installed"}
              </span>
            </button>
          </div>

          <button
            type="button"
            onClick={props.onOpenDoctor}
            className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition cursor-pointer ${
              doctorHealthy
                ? "bg-emerald-500/12 text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300"
                : "bg-amber-500/15 text-amber-800 hover:bg-amber-500/25 dark:text-amber-300"
            }`}
          >
            {doctorHealthy ? (
              <CheckCircle2 className="h-3 w-3" />
            ) : (
              <Stethoscope className="h-3 w-3" />
            )}
            {doctorHealthy ? "System Doctor · Healthy" : "System Doctor · Attention"}
          </button>
        </div>

        {/* Compact Service Rows: Apache, MySQL, Mail Catcher */}
        <div className="divide-y divide-[var(--ld-border)]">
          {/* Apache row */}
          <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5">
            <button
              type="button"
              onClick={() => props.onOpenRuntimesTab("apache")}
              className="flex min-w-0 items-center gap-2.5 text-left hover:text-blue-600 dark:hover:text-blue-400 cursor-pointer"
            >
              <Server className="h-4 w-4 shrink-0 text-slate-500 dark:text-zinc-400" />
              <span className="font-semibold text-[13px] text-slate-900 dark:text-zinc-100">
                Apache {apacheVersion}
              </span>
              <span className="rounded bg-[var(--ld-bg-subtle)] px-1.5 py-0.5 font-mono text-[10.5px] text-slate-500 dark:text-zinc-400">
                :{apachePort}
              </span>
            </button>
            <div className="flex items-center gap-3">
              {props.bridgeAvailable && !apacheManaged ? (
                <>
                  <span className={apacheExternal ? "ld-pill-core" : "ld-pill-muted"}>
                    {apacheExternal ? "External (Read-only)" : "Not Installed"}
                  </span>
                  <button
                    type="button"
                    onClick={() => props.onOpenRuntimesTab("apache")}
                    className="whitespace-nowrap text-[11.5px] font-medium text-blue-600 hover:text-blue-700 hover:underline dark:text-blue-400 dark:hover:text-blue-300 cursor-pointer"
                  >
                    Setup Managed →
                  </button>
                </>
              ) : (
                <>
                  <span
                    className={`text-[12px] font-medium ${
                      apacheRunning
                        ? "text-emerald-700 dark:text-emerald-400"
                        : "text-slate-500 dark:text-zinc-400"
                    }`}
                  >
                    {apacheRunning ? "Running" : "Stopped"}
                  </span>
                  <ToggleSwitch
                    checked={apacheRunning}
                    disabled={props.busy || !canToggleApache}
                    label="Toggle Apache HTTP Server"
                    onToggle={props.onToggleApache}
                  />
                </>
              )}
            </div>
          </div>

          {/* MySQL row */}
          <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5">
            <button
              type="button"
              onClick={props.onOpenDatabases}
              className="flex min-w-0 items-center gap-2.5 text-left hover:text-blue-600 dark:hover:text-blue-400 cursor-pointer"
            >
              <MysqlDolphinIcon className="h-4.5 w-4.5 shrink-0" />
              <span className="font-semibold text-[13px] text-slate-900 dark:text-zinc-100">
                MySQL {mysqlVersion}
              </span>
              <span className="rounded bg-[var(--ld-bg-subtle)] px-1.5 py-0.5 font-mono text-[10.5px] text-slate-500 dark:text-zinc-400">
                :{mysqlPort}
              </span>
            </button>
            <div className="flex items-center gap-3">
              {props.bridgeAvailable && !canToggleMysql ? (
                <>
                  <span
                    className={!mysqlManaged && mysqlExternal ? "ld-pill-core" : "ld-pill-muted"}
                  >
                    {mysqlManaged
                      ? "Not Initialized"
                      : mysqlExternal
                        ? "External (Read-only)"
                        : "Not Installed"}
                  </span>
                  <button
                    type="button"
                    onClick={() => props.onOpenRuntimesTab("mysql")}
                    className="whitespace-nowrap text-[11.5px] font-medium text-blue-600 hover:text-blue-700 hover:underline dark:text-blue-400 dark:hover:text-blue-300 cursor-pointer"
                  >
                    Setup Managed →
                  </button>
                </>
              ) : (
                <>
                  <span
                    className={`text-[12px] font-medium ${
                      mysqlRunning
                        ? "text-emerald-700 dark:text-emerald-400"
                        : "text-slate-500 dark:text-zinc-400"
                    }`}
                  >
                    {mysqlRunning ? "Running" : "Stopped"}
                  </span>
                  <ToggleSwitch
                    checked={mysqlRunning}
                    disabled={props.busy || !canToggleMysql}
                    label="Toggle MySQL 8.4 LTS"
                    onToggle={props.onToggleMysql}
                  />
                </>
              )}
            </div>
          </div>

          {/* Mail Catcher row */}
          {props.onToggleMailCatcher && (
            <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5">
              <button
                type="button"
                onClick={props.onOpenMailCatcher}
                className="flex min-w-0 items-center gap-2.5 text-left hover:text-blue-600 dark:hover:text-blue-400 cursor-pointer"
              >
                <Mail className="h-4 w-4 shrink-0 text-slate-500 dark:text-zinc-400" />
                <span className="font-semibold text-[13px] text-slate-900 dark:text-zinc-100">
                  Mail Catcher
                </span>
                <span className="rounded bg-[var(--ld-bg-subtle)] px-1.5 py-0.5 font-mono text-[10.5px] text-slate-500 dark:text-zinc-400">
                  :{mailPort}
                </span>
              </button>
              <div className="flex items-center gap-3">
                <span
                  className={`text-[12px] font-medium ${
                    mailRunning
                      ? "text-emerald-700 dark:text-emerald-400"
                      : "text-slate-500 dark:text-zinc-400"
                  }`}
                >
                  {mailRunning ? "Running" : "Stopped"}
                </span>
                <ToggleSwitch
                  checked={mailRunning}
                  disabled={props.busy || !props.bridgeAvailable}
                  label="Toggle Mail Catcher"
                  onToggle={props.onToggleMailCatcher}
                />
              </div>
            </div>
          )}
        </div>
      </div>

      {/* 3. Clean Projects List */}
      <div className="ld-card overflow-hidden">
        <div className="flex items-center justify-between border-b border-[var(--ld-border)] px-4 py-2.5">
          <div className="flex items-center gap-2">
            <Folder className="h-4 w-4 text-slate-500 dark:text-zinc-400" />
            <h2 className="text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
              Projects{" "}
              <span className="font-normal text-slate-400 dark:text-zinc-500">
                ({projectRows.length})
              </span>
            </h2>
            {!props.bridgeAvailable && (
              <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 dark:bg-amber-500/15 dark:text-amber-300">
                Preview
              </span>
            )}
          </div>
        </div>

        {projectRows.length === 0 ? (
          <div className="px-6 py-8 text-center">
            <p className="text-[13px] font-medium text-slate-700 dark:text-zinc-200">
              No Laravel projects yet
            </p>
            <p className="mt-1 text-[12px] text-slate-500 dark:text-zinc-400">
              Create your first Laravel project to get started in seconds.
            </p>
            <button
              type="button"
              onClick={props.onCreateProject}
              className="ld-btn-primary mt-3"
            >
              + New Laravel Project
            </button>
          </div>
        ) : (
          <div className="divide-y divide-[var(--ld-border)]">
            {projectRows.map((row) => (
              <div
                key={row.id}
                className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5 transition-colors hover:bg-[var(--ld-bg-hover)]"
              >
                <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2.5">
                  <span
                    className={`h-2 w-2 shrink-0 rounded-full ${
                      row.status === "Running"
                        ? "bg-emerald-500"
                        : row.status === "Pending hosts"
                          ? "bg-amber-500"
                          : row.status === "Configured"
                            ? "bg-sky-500"
                            : "bg-slate-300 dark:bg-zinc-600"
                    }`}
                  />
                  <button
                    type="button"
                    onClick={() => props.onOpenProjectDetail(row.id)}
                    className="truncate text-[13px] font-semibold text-slate-900 hover:text-blue-600 dark:text-zinc-100 dark:hover:text-blue-400 cursor-pointer"
                  >
                    {row.name}
                  </button>
                  <span className="text-[11px] font-medium text-slate-500 dark:text-zinc-400">
                    {row.status}
                  </span>
                  {row.url !== "—" && (
                    <button
                      type="button"
                      onClick={() =>
                        row.isPreview
                          ? props.onOpenProjectDetail(row.id)
                          : props.onOpenProjectUrl(row.url)
                      }
                      className="truncate font-mono text-[11.5px] text-slate-500 hover:text-blue-600 hover:underline dark:text-zinc-400 dark:hover:text-blue-400 cursor-pointer"
                    >
                      {row.url}
                    </button>
                  )}
                </div>

                <div className="flex shrink-0 items-center gap-1.5">
                  {row.canOpen ? (
                    <button
                      type="button"
                      onClick={() =>
                        row.isPreview
                          ? props.onOpenProjectDetail(row.id)
                          : props.onOpenProjectUrl(row.url)
                      }
                      className="ld-btn px-2.5 py-1 text-[11.5px]"
                    >
                      <ExternalLink className="h-3 w-3" />
                      Open
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={props.busy}
                      onClick={() =>
                        row.isPreview
                          ? props.onOpenProjectDetail(row.id)
                          : props.onStartProjectServer(row.id)
                      }
                      className="ld-btn px-2.5 py-1 text-[11.5px]"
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
                    className="ld-btn px-2.5 py-1 text-[11.5px]"
                  >
                    <Terminal className="h-3 w-3" />
                    Terminal
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* 4. Collapsible Recent Activity (tucked out of main flow in Simple Mode) */}
      <div className="ld-card overflow-hidden">
        <button
          type="button"
          onClick={() => setActivityExpanded((v) => !v)}
          className="flex w-full items-center justify-between px-4 py-2 text-left text-[12px] font-medium text-slate-600 hover:bg-[var(--ld-bg-hover)] dark:text-zinc-300 cursor-pointer"
        >
          <span className="inline-flex items-center gap-2">
            <Clock className="h-3.5 w-3.5 text-slate-400" />
            Recent Activity
          </span>
          {showActivity ? (
            <ChevronUp className="h-3.5 w-3.5 text-slate-400" />
          ) : (
            <ChevronDown className="h-3.5 w-3.5 text-slate-400" />
          )}
        </button>
        {showActivity && (
          <div className="space-y-1.5 border-t border-[var(--ld-border)] px-4 py-2.5 text-[11.5px] text-slate-600 dark:text-zinc-300">
            {activityLines.length === 0 ? (
              <p className="text-slate-400 dark:text-zinc-500">
                No recent activity recorded yet.
              </p>
            ) : (
              activityLines.map((line, i) => (
                <div
                  key={`${i}-${line.slice(0, 12)}`}
                  title={line}
                  className="overflow-hidden text-ellipsis whitespace-pre font-mono text-[11.5px]"
                >
                  {line}
                </div>
              ))
            )}
          </div>
        )}
      </div>
    </div>
  );
}
