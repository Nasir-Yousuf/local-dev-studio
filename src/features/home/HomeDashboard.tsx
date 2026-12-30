import {
  Check,
  Clock,
  ExternalLink,
  Folder,
  Play,
  Server,
  Settings,
  Stethoscope,
  Terminal,
} from "lucide-react";
import {
  ComposerBoxIcon,
  LaravelMark,
  MysqlDolphinIcon,
  PhpBadgeIcon,
} from "../../components/BrandIcons";
import { EditorPickerButton } from "../../components/EditorPickerButton";
import type {
  ApacheOverview,
  ComposerOverview,
  DoctorSnapshot,
  LogTailResult,
  MysqlOverview,
  OnboardingStatus,
  PhpOverview,
  StackStatus,
} from "../../types/ipc";
import type { ProjectServerStatus, ProjectSummaryView } from "../../types/projects";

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
  logs: LogTailResult | null;
  projects: ProjectSummaryView[];
  projectServers: Record<string, ProjectServerStatus>;
  busy: boolean;
  onCreateProject: () => void;
  onOpenProjectDetail: (projectId: string) => void;
  onOpenProjectUrl: (url: string) => void;
  onOpenProjectTerminal: (projectId: string, projectName: string) => void;
  onStartProjectServer: (projectId: string) => void;
  onOpenRuntimesTab: (tab: RuntimeTabTarget) => void;
  onOpenDatabases: () => void;
  onToggleApache: (start: boolean) => void;
  onToggleMysql: (start: boolean) => void;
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
  const mysqlRunning = props.bridgeAvailable
    ? isRunningState(props.stackStatus?.mysql_state)
    : false;
  const canToggleMysql = props.bridgeAvailable
    ? Boolean(props.mysqlOverview?.instances.some((i) => i.initialized))
    : false;

  // Build table rows (live Tauri data or clearly labeled preview sample rows)
  type RowStatus = "Running" | "Configured" | "Pending hosts" | "Stopped";
  const previewRows: {
    id: string;
    name: string;
    framework: string;
    phpLabel: string;
    url: string;
    status: RowStatus;
    canOpen: boolean;
    isPreview: boolean;
  }[] = [
    {
      id: "preview-starter-blog",
      name: "starter-blog",
      framework: "Laravel 12",
      phpLabel: "PHP 8.4",
      url: "http://starter-blog.test",
      status: "Running",
      canOpen: true,
      isPreview: true,
    },
    {
      id: "preview-ecommerce",
      name: "ecommerce",
      framework: "Laravel 12",
      phpLabel: "PHP 8.4",
      url: "http://ecommerce.test",
      status: "Stopped",
      canOpen: false,
      isPreview: true,
    },
    {
      id: "preview-demo-shop",
      name: "demo-shop",
      framework: "Laravel 12",
      phpLabel: "PHP 8.4",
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
        const canOpen = Boolean(srv?.running || (p.vhost_enabled && apacheRunning && p.domain_state === "Active"));
        const phpLabel = p.php_runtime_id
          ? p.php_runtime_id.replace(/^php-/, "PHP ").replace(/-nts$/i, "")
          : `PHP ${phpVersion}`;
        const laravelVer = p.laravel_version
          ? `Laravel ${p.laravel_version.replace(/^v/i, "").split(".")[0]}`
          : "Laravel";
        return {
          id: p.id,
          name: p.name,
          framework: laravelVer,
          phpLabel,
          url: srv?.url ?? p.effective_url ?? (p.domain ? `http://${p.domain}` : "—"),
          status,
          canOpen,
          isPreview: false,
        };
      })
    : previewRows;

  // Recent Activity lines (real app log tail or sample lines in browser preview)
  const activityLines = props.bridgeAvailable
    ? (props.logs?.lines ?? []).slice(-4).reverse().map((line) => {
        const cleaned = line.replace(/^\d{4}-\d{2}-\d{2}T[\d:.]+Z\s+\w+\s+/, "");
        return cleaned.length > 96 ? `${cleaned.slice(0, 93)}...` : cleaned;
      })
    : [
        "Apache 2.4 started on port 80",
        "PHP 8.4 (mod_fcgid / php-cgi.exe) initialized successfully",
        "MySQL 8.4 listening on port 3306",
      ];

  // System Doctor checklist
  const doctorItems = props.bridgeAvailable && props.doctor
    ? [
        ...props.doctor.prerequisites
          .filter((p) => p.id === "webview2" || p.id === "vc_redist_x64")
          .map((p) => ({
            label: `${p.label.replace("Microsoft Edge ", "").replace(" Runtime", "")} (${p.state === "ready" ? "Ready" : p.state === "warning" ? "Warning" : "Missing"})`,
            ok: p.state === "ready",
          })),
        {
          label: `Ports ${props.doctor.port_conflicts.map((c) => c.configured_port).join("/")} (${props.doctor.port_conflicts.some((c) => c.in_use) ? "In Use" : "Available"})`,
          ok: !props.doctor.port_conflicts.some((c) => c.in_use),
        },
        {
          label: `Disk Space (${props.onboardingStatus?.data_root_missing ? "Missing Root" : "Healthy"})`,
          ok: !(props.onboardingStatus?.data_root_missing ?? false),
        },
      ]
    : [
        { label: "WebView2 (Ready)", ok: true },
        { label: "VC++ x64 (Ready)", ok: true },
        { label: "Ports 80/3306 (Available)", ok: true },
        { label: "Disk Space (Healthy)", ok: true },
      ];

  return (
    <div className="space-y-4 pb-2">
      {/* Row 1: 4 Clean Environment / Service Cards */}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-4">
        {/* PHP Card */}
        <button
          type="button"
          onClick={() => props.onOpenRuntimesTab("php")}
          className="ld-card flex flex-col justify-between gap-3 p-4 text-left transition hover:border-slate-300 dark:hover:border-white/20 cursor-pointer"
        >
          <div className="flex items-center gap-2">
            <PhpBadgeIcon className="h-5 w-8 shrink-0" />
            <span className="truncate text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
              PHP {phpVersion}
            </span>
          </div>
          <div>
            <span className={phpReady ? "ld-pill-ready" : "ld-pill-muted"}>
              {phpReady ? "Ready" : "Not Installed"}
            </span>
          </div>
        </button>

        {/* Composer Card */}
        <button
          type="button"
          onClick={() => props.onOpenRuntimesTab("composer")}
          className="ld-card flex flex-col justify-between gap-3 p-4 text-left transition hover:border-slate-300 dark:hover:border-white/20 cursor-pointer"
        >
          <div className="flex items-center gap-2 text-slate-600 dark:text-zinc-300">
            <ComposerBoxIcon className="h-4.5 w-4.5 shrink-0" />
            <span className="truncate text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
              Composer {compVersion}
            </span>
          </div>
          <div>
            <span className={compReady ? "ld-pill-ready" : "ld-pill-muted"}>
              {compReady ? "Ready" : "Not Installed"}
            </span>
          </div>
        </button>

        {/* Apache Card with sibling interactive controls (no nested buttons/switches) */}
        <div className="ld-card flex flex-col justify-between gap-3 p-4 text-left transition hover:border-slate-300 dark:hover:border-white/20">
          <button
            type="button"
            onClick={() => props.onOpenRuntimesTab("apache")}
            className="flex items-center gap-2 text-left text-slate-600 hover:text-blue-600 dark:text-zinc-300 dark:hover:text-blue-400 cursor-pointer"
          >
            <Server className="h-4 w-4 shrink-0" />
            <span className="truncate text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
              Apache {apacheVersion}
            </span>
          </button>
          <div className="flex items-center justify-between gap-2">
            <span
              className={`text-[12px] font-medium ${
                apacheRunning
                  ? "text-slate-700 dark:text-zinc-200"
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
          </div>
        </div>

        {/* MySQL Card with sibling interactive controls (no nested buttons/switches) */}
        <div className="ld-card flex flex-col justify-between gap-3 p-4 text-left transition hover:border-slate-300 dark:hover:border-white/20">
          <button
            type="button"
            onClick={props.onOpenDatabases}
            className="flex items-center gap-2 text-left text-slate-600 hover:text-blue-600 dark:text-zinc-300 dark:hover:text-blue-400 cursor-pointer"
          >
            <MysqlDolphinIcon className="h-4.5 w-4.5 shrink-0" />
            <span className="truncate text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
              MySQL {mysqlVersion}
            </span>
          </button>
          <div className="flex items-center justify-between gap-2">
            <span
              className={`text-[12px] font-medium ${
                mysqlRunning
                  ? "text-slate-700 dark:text-zinc-200"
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
          </div>
        </div>
      </div>

      {/* Row 2: Projects Table Card */}
      <div className="ld-card overflow-hidden">
        <div className="flex items-center justify-between border-b border-[var(--ld-border)] px-4 py-3">
          <div className="flex items-center gap-2">
            <Folder className="h-4 w-4 text-slate-500 dark:text-zinc-400" />
            <h2 className="text-[14px] font-semibold text-slate-900 dark:text-zinc-100">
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
          <div className="px-6 py-10 text-center">
            <p className="text-[13px] font-medium text-slate-700 dark:text-zinc-200">
              No Laravel projects registered yet
            </p>
            <p className="mt-1 text-[12px] text-slate-500 dark:text-zinc-400">
              Create your first Laravel project or import an existing folder to manage it here.
            </p>
            <button
              type="button"
              onClick={props.onCreateProject}
              className="ld-btn-primary mt-4"
            >
              + New Laravel Project
            </button>
          </div>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[700px] border-collapse text-left text-[12.5px]">
              <thead>
                <tr className="border-b border-[var(--ld-border)] text-[11.5px] font-medium text-slate-500 dark:text-zinc-400">
                  <th className="px-4 py-2.5 font-medium">Name</th>
                  <th className="px-4 py-2.5 font-medium">Framework &amp; Runtime</th>
                  <th className="px-4 py-2.5 font-medium">Local URL</th>
                  <th className="px-4 py-2.5 font-medium">Status</th>
                  <th className="px-4 py-2.5 font-medium">Actions</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--ld-border)]">
                {projectRows.map((row) => (
                  <tr
                    key={row.id}
                    className="transition-colors hover:bg-[var(--ld-bg-hover)]"
                  >
                    <td className="px-4 py-3 font-medium text-slate-900 dark:text-zinc-100">
                      <button
                        type="button"
                        onClick={() => props.onOpenProjectDetail(row.id)}
                        className="hover:text-blue-600 dark:hover:text-blue-400 cursor-pointer"
                      >
                        {row.name}
                      </button>
                    </td>
                    <td className="px-4 py-3 text-slate-600 dark:text-zinc-300">
                      <span className="inline-flex items-center gap-1.5">
                        <LaravelMark className="h-3.5 w-3.5 shrink-0" />
                        <span>
                          {row.framework} • {row.phpLabel}
                        </span>
                      </span>
                    </td>
                    <td className="px-4 py-3">
                      {row.url !== "—" ? (
                        <button
                          type="button"
                          onClick={() =>
                            row.isPreview
                              ? props.onOpenProjectDetail(row.id)
                              : props.onOpenProjectUrl(row.url)
                          }
                          className="text-slate-700 hover:text-blue-600 hover:underline dark:text-zinc-300 dark:hover:text-blue-400 cursor-pointer"
                        >
                          {row.url}
                        </button>
                      ) : (
                        <span className="text-slate-400">—</span>
                      )}
                    </td>
                    <td className="px-4 py-3">
                      <span className="inline-flex items-center gap-1.5 font-medium">
                        <span
                          className={`h-2 w-2 rounded-full ${
                            row.status === "Running"
                              ? "bg-emerald-500"
                              : row.status === "Pending hosts"
                                ? "bg-amber-500"
                                : row.status === "Configured"
                                  ? "bg-sky-500"
                                  : "bg-slate-300 dark:bg-zinc-600"
                          }`}
                        />
                        <span
                          className={
                            row.status === "Running"
                              ? "text-emerald-700 dark:text-emerald-400"
                              : row.status === "Pending hosts"
                                ? "text-amber-700 dark:text-amber-400"
                                : row.status === "Configured"
                                  ? "text-sky-700 dark:text-sky-400"
                                  : "text-slate-500 dark:text-zinc-400"
                          }
                        >
                          {row.status}
                        </span>
                      </span>
                    </td>
                    <td className="px-4 py-3">
                      <div className="flex items-center gap-1.5">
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
                        <button
                          type="button"
                          onClick={() => props.onOpenProjectTerminal(row.id, row.name)}
                          className="ld-btn px-2.5 py-1 text-[11.5px]"
                        >
                          <Terminal className="h-3 w-3" />
                          Terminal
                        </button>
                        {!row.isPreview && <EditorPickerButton projectId={row.id} compact />}
                        <button
                          type="button"
                          onClick={() => props.onOpenProjectDetail(row.id)}
                          className="ld-btn px-2.5 py-1 text-[11.5px]"
                        >
                          <Settings className="h-3 w-3" />
                          Settings
                        </button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Row 3: Recent Activity + System Doctor */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <div className="ld-card p-4">
          <div className="mb-3 flex items-center gap-2 text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
            <Clock className="h-4 w-4 text-slate-500 dark:text-zinc-400" />
            Recent Activity
          </div>
          <div className="space-y-2 text-[12.5px] text-slate-600 dark:text-zinc-300">
            {activityLines.length === 0 ? (
              <p className="text-slate-400 dark:text-zinc-500">
                No recent activity recorded yet.
              </p>
            ) : (
              activityLines.map((line, i) => (
                <div key={`${i}-${line.slice(0, 12)}`} className="truncate">
                  {line}
                </div>
              ))
            )}
          </div>
        </div>

        <div className="ld-card p-4">
          <div className="mb-3 flex items-center gap-2 text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
            <Stethoscope className="h-4 w-4 text-slate-500 dark:text-zinc-400" />
            System Doctor
          </div>
          <ul className="space-y-2 text-[12.5px]">
            {doctorItems.map((item) => (
              <li
                key={item.label}
                className="flex items-center gap-2 text-slate-700 dark:text-zinc-300"
              >
                <Check
                  className={`h-3.5 w-3.5 shrink-0 ${
                    item.ok
                      ? "text-emerald-600 dark:text-emerald-400"
                      : "text-amber-500 dark:text-amber-400"
                  }`}
                />
                <span>{item.label}</span>
              </li>
            ))}
          </ul>
        </div>
      </div>
    </div>
  );
}
