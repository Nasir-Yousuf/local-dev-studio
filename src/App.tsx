import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  AlertTriangle,
  Bell,
  CheckCircle2,
  Database,
  ExternalLink,
  FileText,
  FolderGit2,
  Globe,
  Home,
  Moon,
  Package,
  Play,
  RefreshCw,
  Search,
  Server,
  Settings as SettingsIcon,
  ShieldAlert,
  Square,
  Sun,
  XCircle,
} from "lucide-react";
import {
  applyHostsDiff,
  checkDomainResolution,
  clearProcessOutput,
  completeOnboarding,
  createBridgeUnavailableError,
  createMysqlBackup,
  createMysqlDatabase,
  createMysqlInstance,
  createMysqlUser,
  deleteMysqlUser,
  detectDownloads,
  discoverRuntimesFromDisk,
  downloadAndInstallRuntime,
  dropMysqlDatabase,
  fetchOfficialOffers,
  getApacheDiagnostics,
  getApacheLogs,
  getDoctorSnapshot,
  getMysqlLogs,
  getOnboardingStatus,
  getPhpMyAdminStatus,
  getProcessDiagnostics,
  getSettings,
  getStackStatus,
  getVendorGuides,
  grantMysqlDatabase,
  hasTauriBridge,
  importCaBundle,
  importDetectedArchive,
  importRuntimeArchive,
  initializeMysqlInstance,
  installCoreBundle,
  installPhpMyAdmin,
  inspectCaBundle,
  inspectDataRoot,
  installComposerPhar,
  listApacheInstallations,
  listApacheVhosts,
  listComposerInstallations,
  listDomains,
  listHostsBackups,
  listMysqlBackups,
  listMysqlDatabases,
  listMysqlInstallations,
  listMysqlUsers,
  listPhpInstallations,
  listProcesses,
  listRuntimes,
  openApprovedExternalUrl,
  openPhpMyAdminInChrome,
  previewHostsBackupRestore,
  previewHostsDiff,
  quickSetupMysql,
  quitAppWithMode,
  readAppLogTail,
  readComposerConfig,
  recoverInterruptedImports,
  reloadApache,
  removeApacheVhost,
  removeManagedHosts,
  removeRuntime,
  restartApache,
  restartProcess,
  restoreMysqlBackup,
  runComposerAction,
  setActiveApacheVersion,
  setActiveMysqlRuntime,
  setApacheVhostEnabled,
  setDefaultCliPhp,
  setDefaultComposer,
  setDomainIpv6,
  startApache,
  startMysql,
  startProcess,
  startStackAll,
  stopApache,
  stopMysql,
  stopPhpMyAdmin,
  stopProcess,
  stopStackAll,
  testMysqlConnection,
  updateApacheConfig,
  updateComposerConfig,
  updateMysqlUserPassword,
  updateManagedPhpIni,
  updateSettings,
  upsertApacheVhost,
  validateApacheConfig,
  validateRuntime,
  wireCaBundle,
} from "./api/client";
import { LocalDevLogoMark } from "./components/BrandIcons";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { PageBanner } from "./components/PageBanner";
import { DomainsPanel } from "./features/domains/DomainsPanel";
import { HomeDashboard } from "./features/home/HomeDashboard";
import { ProjectTerminalPanel } from "./features/projects/ProjectTerminalPanel";
import {
  listProjectServers,
  listProjects,
  openProjectInBrowser,
  openProjectTerminal,
  runProjectArtisan,
  startProjectServer,
} from "./api/projects";
import type { ProjectServerStatus, ProjectSummaryView } from "./types/projects";
import {
  HelperStatusBadge,
  OnboardingWizard,
  RuntimeReadinessBadge,
} from "./features/onboarding/OnboardingWizard";
import { ProjectsContainer } from "./features/projects/ProjectsContainer";
import { ProcessDiagnosticsPanel } from "./features/processes/ProcessDiagnosticsPanel";
import { ApacheManagerSection } from "./features/runtimes/ApacheManagerSection";
import { ComposerManagerSection } from "./features/runtimes/ComposerManagerSection";
import { MysqlManagerSection } from "./features/runtimes/MysqlManagerSection";
import { PhpManagerSection } from "./features/runtimes/PhpManagerSection";
import { QuickSetupSection } from "./features/runtimes/QuickSetupSection";
import { RuntimeManagerPanel } from "./features/runtimes/RuntimeManagerPanel";
import type {
  ApacheDiagnostics,
  ApacheLogResult,
  ApacheOverview,
  ApiError,
  AppSettings,
  AvailableRuntimeOffer,
  BackupRecord,
  CaBundleInfo,
  ComposerConfigSettings,
  ComposerExecutionResult,
  ComposerOverview,
  DatabaseInfo,
  DetectedArchive,
  DoctorSnapshot,
  DomainCheckResult,
  DomainStatusView,
  HostsBackupRow,
  HostsDiffPreview,
  LogTailResult,
  MysqlIdentityProbe,
  MysqlLogResult,
  MysqlOverview,
  MysqlUserInfo,
  OfficialVendorGuide,
  OnboardingStatus,
  PhpMyAdminStatus,
  PhpOverview,
  PortConflictReport,
  PrerequisiteState,
  ProcessDiagnostics,
  ProcessSummary,
  RuntimeMetadata,
  StackOperationReport,
  StackStatus,
  VirtualHostDbRow,
} from "./types/ipc";

type NavSection =
  | "home"
  | "projects"
  | "databases"
  | "processes"
  | "domains"
  | "runtimes"
  | "overview"
  | "logs"
  | "settings";
type RuntimeTab = "quick" | "php" | "composer" | "apache" | "mysql" | "import";

interface PendingAction {
  title: string;
  description: string;
  confirmLabel: string;
  run: () => Promise<void>;
}

function StatusBadge({ state }: { state: PrerequisiteState }) {
  if (state === "ready") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/25 bg-emerald-500/12 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:border-emerald-400/25 dark:bg-emerald-500/15 dark:text-emerald-300">
        <CheckCircle2 className="h-3 w-3" /> Ready
      </span>
    );
  }
  if (state === "warning") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full border border-amber-500/25 bg-amber-500/12 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:border-amber-400/25 dark:bg-amber-500/15 dark:text-amber-300">
        <AlertTriangle className="h-3 w-3" /> Warning
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded-full border border-red-500/25 bg-red-500/12 px-2 py-0.5 text-[11px] font-medium text-red-700 dark:border-red-400/25 dark:bg-red-500/15 dark:text-red-300">
      <XCircle className="h-3 w-3" /> Missing
    </span>
  );
}

function formatError(err: unknown): string {
  if (typeof err === "object" && err !== null && "message" in err) {
    const apiErr = err as ApiError;
    return apiErr.remediation ? `${apiErr.message} ${apiErr.remediation}` : apiErr.message;
  }
  return String(err);
}

export default function App() {
  const [section, setSection] = useState<NavSection>("home");
  const [runtimeTab, setRuntimeTab] = useState<RuntimeTab>("quick");
  const [globalQuery, setGlobalQuery] = useState("");
  const [notifOpen, setNotifOpen] = useState(false);
  const [autoOpenCreateKey, setAutoOpenCreateKey] = useState(0);
  const [initialProjectId, setInitialProjectId] = useState<string | null>(null);
  const [terminalProject, setTerminalProject] = useState<{ id: string; name: string } | null>(null);
  const [phpMyAdminStatus, setPhpMyAdminStatus] = useState<PhpMyAdminStatus | null>(null);
  const [homeProjects, setHomeProjects] = useState<ProjectSummaryView[]>([]);
  const [homeProjectServers, setHomeProjectServers] = useState<Record<string, ProjectServerStatus>>({});
  const [userName, setUserName] = useState<string>(() => {
    try {
      return localStorage.getItem("localdev.displayName") || "Nasir";
    } catch {
      return "Nasir";
    }
  });
  const [themeMode, setThemeMode] = useState<"light" | "dark" | "system">(() => {
    try {
      const saved = localStorage.getItem("localdev.theme");
      if (saved === "light" || saved === "dark" || saved === "system") return saved;
    } catch {
      /* ignore */
    }
    return "light";
  });
  const [isDarkEffective, setIsDarkEffective] = useState<boolean>(themeMode === "dark");

  useEffect(() => {
    const mq =
      typeof window !== "undefined" && typeof window.matchMedia === "function"
        ? window.matchMedia("(prefers-color-scheme: dark)")
        : null;
    const apply = () => {
      const effectiveDark =
        themeMode === "dark" || (themeMode === "system" && Boolean(mq?.matches));
      setIsDarkEffective(effectiveDark);
      document.documentElement.classList.toggle("dark", effectiveDark);
    };
    apply();
    try {
      localStorage.setItem("localdev.theme", themeMode);
    } catch {
      /* ignore */
    }
    if (themeMode === "system" && mq) {
      mq.addEventListener("change", apply);
      return () => mq.removeEventListener("change", apply);
    }
  }, [themeMode]);
  const [offers, setOffers] = useState<AvailableRuntimeOffer[]>([]);
  const [offersLoading, setOffersLoading] = useState(false);
  const [doctor, setDoctor] = useState<DoctorSnapshot | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [draftSettings, setDraftSettings] = useState<AppSettings | null>(null);
  const [logs, setLogs] = useState<LogTailResult | null>(null);
  const [processes, setProcesses] = useState<ProcessSummary[]>([]);
  const [selectedProcess, setSelectedProcess] = useState<ProcessDiagnostics | null>(null);
  const [guides, setGuides] = useState<OfficialVendorGuide[]>([]);
  const [runtimes, setRuntimes] = useState<RuntimeMetadata[]>([]);
  const [detectedArchives, setDetectedArchives] = useState<DetectedArchive[]>([]);
  const [phpOverview, setPhpOverview] = useState<PhpOverview | null>(null);
  const [composerOverview, setComposerOverview] = useState<ComposerOverview | null>(null);
  const [composerConfig, setComposerConfig] = useState<ComposerConfigSettings | null>(null);
  const [composerResult, setComposerResult] = useState<ComposerExecutionResult | null>(null);
  const [apacheOverview, setApacheOverview] = useState<ApacheOverview | null>(null);
  const [apacheDiagnostics, setApacheDiagnostics] = useState<ApacheDiagnostics | null>(null);
  const [apacheLogs, setApacheLogs] = useState<ApacheLogResult | null>(null);
  const [mysqlOverview, setMysqlOverview] = useState<MysqlOverview | null>(null);
  const [mysqlProbe, setMysqlProbe] = useState<MysqlIdentityProbe | null>(null);
  const [mysqlDbs, setMysqlDbs] = useState<DatabaseInfo[]>([]);
  const [mysqlUsers, setMysqlUsers] = useState<MysqlUserInfo[]>([]);
  const [mysqlBackups, setMysqlBackups] = useState<BackupRecord[]>([]);
  const [mysqlLogs, setMysqlLogs] = useState<MysqlLogResult | null>(null);
  const [caBundle, setCaBundle] = useState<CaBundleInfo | null>(null);
  const [vhosts, setVhosts] = useState<VirtualHostDbRow[]>([]);
  const [stackStatus, setStackStatus] = useState<StackStatus | null>(null);
  const [lastStackReport, setLastStackReport] = useState<StackOperationReport | null>(null);
  const [domains, setDomains] = useState<DomainStatusView[]>([]);
  const [hostsBackups, setHostsBackups] = useState<HostsBackupRow[]>([]);
  const [diffPreview, setDiffPreview] = useState<HostsDiffPreview | null>(null);
  const [diffMode, setDiffMode] = useState<"apply" | "remove" | null>(null);
  const [domainChecks, setDomainChecks] = useState<Record<string, DomainCheckResult>>({});
  const [exitPromptServices, setExitPromptServices] = useState<string[] | null>(null);
  const [onboardingStatus, setOnboardingStatus] = useState<OnboardingStatus | null>(null);
  const [wizardOpen, setWizardOpen] = useState(false);
  const [wizardStep, setWizardStep] = useState<1 | 2 | 3 | 4>(1);
  const [wizardError, setWizardError] = useState<string | null>(null);
  const [wizardBusy, setWizardBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [pending, setPending] = useState<PendingAction | null>(null);
  const bridgeAvailable = hasTauriBridge();

  async function refreshAll() {
    if (!bridgeAvailable) return;
    setLoading(true);
    setError(null);
    try {
      const [
        doc,
        cfg,
        logTail,
        procList,
        guideList,
        rtList,
        dlList,
        phpData,
        compData,
        compCfg,
        apData,
        myData,
        caData,
        vhData,
        stkData,
        domData,
        hbakData,
        onboardData,
        projList,
        projSrvList,
        pmaData,
      ] = await Promise.all([
        getDoctorSnapshot(),
        getSettings(),
        readAppLogTail(200),
        listProcesses(),
        getVendorGuides(),
        listRuntimes(),
        detectDownloads(),
        listPhpInstallations(),
        listComposerInstallations(),
        readComposerConfig(),
        listApacheInstallations(),
        listMysqlInstallations(),
        inspectCaBundle(),
        listApacheVhosts(),
        getStackStatus(),
        listDomains(),
        listHostsBackups(),
        getOnboardingStatus(),
        listProjects().catch(() => [] as ProjectSummaryView[]),
        listProjectServers().catch(() => [] as ProjectServerStatus[]),
        getPhpMyAdminStatus().catch(() => null),
      ]);
      setDoctor(doc);
      setSettings(cfg);
      setDraftSettings(cfg);
      setLogs(logTail);
      setProcesses(procList);
      setGuides(guideList);
      setRuntimes(rtList);
      setDetectedArchives(dlList);
      setPhpOverview(phpData);
      setComposerOverview(compData);
      setComposerConfig(compCfg);
      setApacheOverview(apData);
      setMysqlOverview(myData);
      setCaBundle(caData);
      setVhosts(vhData);
      setStackStatus(stkData);
      setDomains(domData);
      setHostsBackups(hbakData);
      setOnboardingStatus(onboardData);
      setPhpMyAdminStatus(pmaData);
      setHomeProjects(projList);
      const srvMap: Record<string, ProjectServerStatus> = {};
      for (const s of projSrvList) srvMap[s.project_id] = s;
      setHomeProjectServers(srvMap);
      if (onboardData.needs_onboarding) {
        setWizardStep(1);
        setWizardOpen(true);
      }
      if (selectedProcess) {
        const refreshed = procList.some((p) => p.id === selectedProcess.summary.id)
          ? await getProcessDiagnostics(selectedProcess.summary.id)
          : null;
        setSelectedProcess(refreshed);
      }
    } catch (e) {
      setError(formatError(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refreshAll();
    if (!bridgeAvailable) return;
    let unlisten: (() => void) | undefined;
    let unlistenBundled: (() => void) | undefined;
    void listen<string[]>("localdev://exit-requested", (event) => {
      setExitPromptServices(Array.isArray(event.payload) ? event.payload : ["Managed services"]);
    }).then((fn) => {
      unlisten = fn;
    });
    void listen<string[]>("localdev://bundled-ready", (event) => {
      const items = Array.isArray(event.payload) ? event.payload : [];
      if (items.length > 0) {
        setNotice(`Ready to use! Auto-installed bundled runtimes: ${items.join(", ")}.`);
        void refreshAll();
      }
    }).then((fn) => {
      unlistenBundled = fn;
    });
    return () => {
      if (unlisten) unlisten();
      if (unlistenBundled) unlistenBundled();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function requestPortChange(conflict: PortConflictReport) {
    if (!settings || !conflict.suggested_port) return;
    const nextPort = conflict.suggested_port;
    const serviceLabel = conflict.service === "apache" ? "Apache" : "MySQL";
    setPending({
      title: `Switch ${serviceLabel} port to ${nextPort}?`,
      description: `Port ${conflict.configured_port} is currently in use by an external process. LocalDev Studio will NOT stop or modify that process. Confirm to save port ${nextPort} for ${serviceLabel}.`,
      confirmLabel: `Use port ${nextPort}`,
      run: async () => {
        const next: AppSettings =
          conflict.service === "apache"
            ? { ...settings, apache_port: nextPort }
            : { ...settings, mysql_port: nextPort };
        const saved = await updateSettings(next);
        setSettings(saved);
        setDraftSettings(saved);
        setNotice(`${serviceLabel} port updated to ${nextPort}.`);
        setDoctor(await getDoctorSnapshot());
      },
    });
  }

  function ensureBridge(): boolean {
    if (bridgeAvailable) return true;
    setNotice(null);
    setError(formatError(createBridgeUnavailableError()));
    return false;
  }

  function requestOpenUrl(label: string, url: string) {
    if (!ensureBridge()) return;
    setPending({
      title: `Open official download page?`,
      description: `This will open the official vendor page for "${label}" in your default browser:\n${url}`,
      confirmLabel: "Open in Browser",
      run: async () => {
        await openApprovedExternalUrl(url);
      },
    });
  }

  async function handleSaveSettings(e: React.FormEvent) {
    e.preventDefault();
    if (!draftSettings) return;
    setError(null);
    setNotice(null);
    try {
      const saved = await updateSettings(draftSettings);
      setSettings(saved);
      setDraftSettings(saved);
      setNotice("Settings saved.");
      setDoctor(await getDoctorSnapshot());
    } catch (err) {
      setError(formatError(err));
    }
  }

  // Keyboard shortcut Ctrl/Cmd+K focuses the global search bar
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        const el = document.querySelector<HTMLInputElement>('input[aria-label="Global search"]');
        el?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const navItems: {
    id: NavSection;
    label: string;
    icon: React.ReactNode;
    badge?: number;
    onClick?: () => void;
  }[] = [
    { id: "home", label: "Overview", icon: <Home className="h-[16px] w-[16px]" /> },
    {
      id: "projects",
      label: "Projects",
      icon: <FolderGit2 className="h-[16px] w-[16px]" />,
      badge: bridgeAvailable ? homeProjects.length : 3,
    },
    {
      id: "databases",
      label: "Databases",
      icon: <Database className="h-[16px] w-[16px]" />,
      onClick: () => {
        setRuntimeTab("mysql");
        setSection("databases");
      },
    },
    { id: "processes", label: "Services", icon: <Server className="h-[16px] w-[16px]" /> },
    { id: "domains", label: "Local Domains", icon: <Globe className="h-[16px] w-[16px]" /> },
    { id: "runtimes", label: "Runtimes", icon: <Package className="h-[16px] w-[16px]" /> },
    { id: "overview", label: "System Doctor", icon: <Activity className="h-[16px] w-[16px]" /> },
    { id: "logs", label: "Logs", icon: <FileText className="h-[16px] w-[16px]" /> },
    { id: "settings", label: "Settings", icon: <SettingsIcon className="h-[16px] w-[16px]" /> },
  ];

  // Global search quick-jump matches
  const q = globalQuery.trim().toLowerCase();
  const searchResults = q
    ? [
        ...navItems
          .filter((n) => n.label.toLowerCase().includes(q))
          .map((n) => ({
            key: `nav-${n.id}`,
            title: n.label,
            kind: "Page",
            run: () => {
              if (n.onClick) n.onClick();
              else setSection(n.id);
              setGlobalQuery("");
            },
          })),
        ...homeProjects
          .filter(
            (p) =>
              p.name.toLowerCase().includes(q) ||
              (p.domain ?? "").toLowerCase().includes(q),
          )
          .map((p) => ({
            key: `proj-${p.id}`,
            title: p.name,
            kind: "Project",
            run: () => {
              setInitialProjectId(p.id);
              setSection("projects");
              setGlobalQuery("");
            },
          })),
        ...(
          [
            { key: "rt-php", title: "PHP Runtime", tab: "php" as RuntimeTab },
            { key: "rt-composer", title: "Composer Manager", tab: "composer" as RuntimeTab },
            { key: "rt-mysql", title: "MySQL Databases", tab: "mysql" as RuntimeTab },
            { key: "rt-apache", title: "Apache HTTP Server", tab: "apache" as RuntimeTab },
          ] as const
        )
          .filter((r) => r.title.toLowerCase().includes(q))
          .map((r) => ({
            key: r.key,
            title: r.title,
            kind: "Runtime",
            run: () => {
              setRuntimeTab(r.tab);
              setSection("runtimes");
              setGlobalQuery("");
            },
          })),
      ].slice(0, 6)
    : [];

  const notifCount = (error ? 1 : 0) + (notice ? 1 : 0) + (onboardingStatus?.data_root_missing ? 1 : 0);

  const apacheUp = bridgeAvailable
    ? ["Running", "Healthy", "Starting", "Degraded"].includes(stackStatus?.apache_state ?? "")
    : true;
  const mysqlUp = bridgeAvailable
    ? ["Running", "Healthy", "Starting", "Degraded"].includes(stackStatus?.mysql_state ?? "")
    : false;
  const allReady = bridgeAvailable
    ? Boolean(phpOverview?.managed.length) &&
      Boolean(composerOverview?.managed.length) &&
      !(onboardingStatus?.data_root_missing ?? false) &&
      !(doctor?.port_conflicts.some((c) => c.in_use) ?? false)
    : true;
  const pageTitleMap: Record<NavSection, string> = {
    home: "Overview",
    projects: "Projects",
    databases: "Databases",
    processes: "Services",
    domains: "Local Domains",
    runtimes: "Runtimes",
    overview: "System Doctor",
    logs: "Logs",
    settings: "Settings",
  };

  return (
    <div className="studio-backdrop flex h-screen overflow-hidden">
      {/* Native Sidebar matching Image 1 (Light) & Image 2 (Dark) */}
      <aside className="studio-sidebar flex w-[212px] shrink-0 flex-col px-2.5 pb-3 pt-4">
        {/* Brand */}
        <button
          type="button"
          onClick={() => setSection("home")}
          className="mb-4 flex items-center gap-2.5 px-2 text-left cursor-pointer"
        >
          <LocalDevLogoMark className="h-7 w-7 shrink-0" />
          <div className="min-w-0">
            <div className="truncate text-[13.5px] font-semibold leading-tight tracking-tight text-slate-900 dark:text-zinc-100">
              LocalDev Studio
            </div>
            <div className="hidden text-[10.5px] text-zinc-400 dark:block">v0.1.0</div>
          </div>
        </button>

        {/* Primary Nav */}
        <nav className="flex-1 space-y-0.5 overflow-y-auto" aria-label="Primary navigation">
          {navItems.map((item) => {
            const active = section === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => (item.onClick ? item.onClick() : setSection(item.id))}
                className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition cursor-pointer ${
                  active
                    ? "nav-pill-active"
                    : "text-slate-600 hover:bg-[var(--ld-bg-hover)] hover:text-slate-900 dark:text-zinc-300 dark:hover:text-zinc-100"
                }`}
              >
                <span className="flex min-w-0 items-center gap-2.5">
                  <span
                    className={
                      active
                        ? "text-blue-600 dark:text-zinc-100"
                        : "text-slate-400 dark:text-zinc-400"
                    }
                  >
                    {item.icon}
                  </span>
                  <span className="truncate">{item.label}</span>
                </span>
                {typeof item.badge === "number" && (
                  <span className="rounded-full bg-slate-200/80 px-1.5 py-0.5 text-[10px] font-semibold text-slate-600 dark:bg-zinc-600/70 dark:text-zinc-200">
                    {item.badge}
                  </span>
                )}
              </button>
            );
          })}
        </nav>

        {/* Bottom Local Services Mini-Status (Image 2 style) */}
        <div className="mt-3 border-t border-[var(--ld-border)] px-2 pt-3 text-[11px]">
          <div className="mb-1.5 text-[9.5px] font-semibold uppercase tracking-wider text-slate-400 dark:text-zinc-500">
            Local Services
          </div>
          <div className="space-y-1 text-slate-600 dark:text-zinc-300">
            <div className="flex items-center justify-between gap-1">
              <span className="truncate">Apache (:{settings?.apache_port ?? 80})</span>
              <span
                className={`inline-flex items-center gap-1 text-[10.5px] font-medium ${
                  apacheUp ? "text-emerald-600 dark:text-emerald-400" : "text-slate-400"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    apacheUp ? "bg-emerald-500" : "bg-slate-400"
                  }`}
                />
                {apacheUp ? "Running" : "Stopped"}
              </span>
            </div>
            <div className="flex items-center justify-between gap-1">
              <span className="truncate">MySQL (:{settings?.mysql_port ?? 3306})</span>
              <span
                className={`inline-flex items-center gap-1 text-[10.5px] font-medium ${
                  mysqlUp ? "text-emerald-600 dark:text-emerald-400" : "text-slate-400"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    mysqlUp ? "bg-emerald-500" : "bg-slate-400"
                  }`}
                />
                {mysqlUp ? "Running" : "Stopped"}
              </span>
            </div>
          </div>
          <div className="mt-2.5 truncate border-t border-[var(--ld-border)] pt-2 text-[10.5px] text-slate-400 dark:text-zinc-500">
            Data Root: {settings?.data_root ?? "C:\\LocalDev"} •{" "}
            {onboardingStatus?.data_root_missing ? "Missing" : "Ready"}
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
        {/* Top Header matching Image 1 */}
        <header className="studio-header relative z-20 flex items-center justify-between gap-3 px-5 py-2.5">
          <div className="flex min-w-0 items-center gap-2.5">
            <h1 className="truncate text-[17px] font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
              {pageTitleMap[section]}
            </h1>
            <span className={allReady ? "ld-pill-ready" : "ld-pill-muted"}>
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  allReady ? "bg-emerald-500" : "bg-amber-500"
                }`}
              />
              {allReady ? "All Systems Ready" : "Setup Needed"}
            </span>
          </div>

          <div className="flex items-center gap-2">
            {/* Search Input */}
            <div className="relative hidden w-56 sm:block lg:w-64">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
              <input
                type="text"
                aria-label="Global search"
                value={globalQuery}
                onChange={(e) => setGlobalQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && searchResults[0]) {
                    searchResults[0].run();
                  } else if (e.key === "Escape") {
                    setGlobalQuery("");
                  }
                }}
                placeholder="Search projects..."
                className="w-full rounded-md border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] py-1.5 pl-8 pr-10 text-[12px] text-[var(--ld-text)] placeholder:text-slate-400 focus:border-blue-500 focus:outline-none"
              />
              <span className="ld-kbd pointer-events-none absolute right-2 top-1/2 -translate-y-1/2">
                ⌘K
              </span>
              {searchResults.length > 0 && (
                <div className="ld-card absolute left-0 right-0 top-[calc(100%+6px)] z-40 overflow-hidden py-1 shadow-lg">
                  {searchResults.map((res) => (
                    <button
                      key={res.key}
                      type="button"
                      onClick={res.run}
                      className="flex w-full items-center justify-between px-3 py-1.5 text-left text-[12px] hover:bg-[var(--ld-bg-hover)] cursor-pointer"
                    >
                      <span>{res.title}</span>
                      <span className="text-[10px] text-slate-400">{res.kind}</span>
                    </button>
                  ))}
                </div>
              )}
            </div>

            {/* Day / Night Mode Toggle */}
            <button
              type="button"
              aria-label={isDarkEffective ? "Switch to Light Mode" : "Switch to Dark Mode"}
              title={isDarkEffective ? "Switch to Light Mode" : "Switch to Dark Mode"}
              onClick={() => setThemeMode(isDarkEffective ? "light" : "dark")}
              className="ld-btn h-8 w-8 p-0"
            >
              {isDarkEffective ? (
                <Sun className="h-3.5 w-3.5 text-amber-400" />
              ) : (
                <Moon className="h-3.5 w-3.5 text-slate-600" />
              )}
            </button>

            <div className="relative">
              <button
                type="button"
                aria-label="Notifications"
                onClick={() => setNotifOpen((v) => !v)}
                className="ld-btn relative h-8 w-8 p-0"
              >
                <Bell className="h-3.5 w-3.5 text-slate-500 dark:text-zinc-300" />
                {notifCount > 0 && (
                  <span className="absolute right-1.5 top-1.5 h-1.5 w-1.5 rounded-full bg-blue-500" />
                )}
              </button>
              {notifOpen && (
                <div className="ld-card absolute right-0 top-[calc(100%+6px)] z-40 w-72 p-3 shadow-xl">
                  <div className="mb-2 flex items-center justify-between text-[12px] font-semibold">
                    <span>Notifications</span>
                    <button
                      type="button"
                      onClick={() => setNotifOpen(false)}
                      className="text-[11px] font-normal text-slate-400 hover:text-slate-700 cursor-pointer"
                    >
                      Close
                    </button>
                  </div>
                  <div className="space-y-1.5 text-[11.5px]">
                    {error && (
                      <div className="rounded border border-rose-400/30 bg-rose-500/10 p-2 text-rose-700 dark:text-rose-200">
                        {error}
                      </div>
                    )}
                    {notice && (
                      <div className="rounded border border-emerald-400/30 bg-emerald-500/10 p-2 text-emerald-700 dark:text-emerald-200">
                        {notice}
                      </div>
                    )}
                    {!error && !notice && (
                      <p className="py-2 text-center text-slate-400">All quiet.</p>
                    )}
                  </div>
                </div>
              )}
            </div>

            <button
              type="button"
              onClick={() => void refreshAll()}
              disabled={!bridgeAvailable || loading}
              title="Refresh"
              aria-label="Refresh"
              className="ld-btn h-8 w-8 p-0"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            </button>

            <button
              type="button"
              onClick={() => {
                setAutoOpenCreateKey((k) => k + 1);
                setSection("projects");
              }}
              className="ld-btn-primary h-8 whitespace-nowrap"
            >
              + New Laravel Project
            </button>
          </div>
        </header>

        <div className="studio-content flex-1 space-y-4 overflow-y-auto px-5 py-4">
          {!bridgeAvailable && (
            <div className="flex items-center justify-between gap-3 rounded-xl border border-amber-500/25 bg-amber-500/10 px-3.5 py-2 text-[11.5px] text-amber-800 backdrop-blur-sm dark:border-amber-400/25 dark:text-amber-200">
              <span>
                Running in browser preview mode without the Tauri native bridge. Launch via the desktop shell (<code>npm run tauri dev</code> or the installed app) to run live Windows checks and runtime installs.
              </span>
              <span className="shrink-0 rounded-full border border-amber-500/30 bg-amber-500/15 px-2 py-0.5 text-[10px] font-semibold">
                Preview Mode
              </span>
            </div>
          )}

          {error && (
            <div className="flex items-center justify-between gap-3 rounded-xl border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-xs text-red-700 backdrop-blur-sm dark:border-red-400/30 dark:text-red-200">
              <span>{error}</span>
              <button
                type="button"
                onClick={() => setError(null)}
                className="text-[11px] font-medium text-red-600 hover:underline dark:text-red-300 cursor-pointer"
              >
                Dismiss
              </button>
            </div>
          )}

          {notice && (
            <div className="flex items-center justify-between gap-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 text-xs text-emerald-800 backdrop-blur-sm dark:border-emerald-400/30 dark:text-emerald-200">
              <span>{notice}</span>
              <button
                type="button"
                onClick={() => setNotice(null)}
                className="text-[11px] font-medium text-emerald-700 hover:underline dark:text-emerald-300 cursor-pointer"
              >
                Dismiss
              </button>
            </div>
          )}

          {section === "overview" && (
            <PageBanner
              icon={<Activity className="h-5 w-5" />}
              iconGradient="from-emerald-500 to-teal-600"
              title="System Doctor"
              subtitle="Live Windows prerequisites, elevated helper verification, port conflicts, and storage health."
              badge={doctor ? (doctor.is_loopback_bind ? "Loopback Safe" : "Check Bindings") : "Diagnostics"}
            />
          )}
          {section === "databases" && (
            <PageBanner
              icon={<Database className="h-5 w-5" />}
              iconGradient="from-cyan-500 to-blue-600"
              title="Databases"
              subtitle="Manage MySQL 8.4 LTS instances, databases, scoped users, verified backups, and server logs."
              badge="MySQL 8.4 LTS"
            />
          )}
          {section === "runtimes" && (
            <PageBanner
              icon={<Package className="h-5 w-5" />}
              iconGradient="from-violet-500 to-fuchsia-600"
              title="Runtime Manager"
              subtitle="One-click Quick Setup, isolated PHP, Composer, Apache, MySQL runtimes, and verified archive imports."
              badge="Isolated Stack"
            />
          )}
          {section === "domains" && (
            <PageBanner
              icon={<Globe className="h-5 w-5" />}
              iconGradient="from-sky-500 to-indigo-600"
              title="Local Domains"
              subtitle="Configure RFC 2606 *.test Apache VirtualHosts and safe diff-reviewed Windows hosts file sync."
              badge={`${domains.length} Domains`}
            />
          )}
          {section === "processes" && (
            <PageBanner
              icon={<Server className="h-5 w-5" />}
              iconGradient="from-indigo-500 to-blue-600"
              title="Services & Processes"
              subtitle="Supervise managed local services with Windows Job Objects, health probes, and redacted logs."
              badge={`${processes.length} Tracked`}
            />
          )}
          {section === "logs" && (
            <PageBanner
              icon={<FileText className="h-5 w-5" />}
              iconGradient="from-slate-600 to-slate-800"
              title="Application Logs"
              subtitle="Structured, redacted diagnostic tail from your LocalDev Studio runtime and supervision engine."
              badge="Live Tail"
            />
          )}
          {section === "settings" && (
            <PageBanner
              icon={<SettingsIcon className="h-5 w-5" />}
              iconGradient="from-pink-500 to-purple-600"
              title="Settings"
              subtitle="Customize your Day / Night appearance, greeting profile, Data Root path, and service ports."
              badge={isDarkEffective ? "Night Mode" : "Day Mode"}
            />
          )}

          {section === "home" && (
            <HomeDashboard
              bridgeAvailable={bridgeAvailable}
              doctor={doctor}
              onboardingStatus={onboardingStatus}
              phpOverview={phpOverview}
              composerOverview={composerOverview}
              mysqlOverview={mysqlOverview}
              apacheOverview={apacheOverview}
              stackStatus={stackStatus}
              logs={logs}
              projects={homeProjects}
              projectServers={homeProjectServers}
              busy={loading}
              onCreateProject={() => {
                setAutoOpenCreateKey((k) => k + 1);
                setSection("projects");
              }}
              onOpenProjectDetail={(projectId) => {
                setInitialProjectId(projectId);
                setSection("projects");
              }}
              onOpenProjectUrl={(url) => {
                void openProjectInBrowser(url).catch((e) => setError(formatError(e)));
              }}
              onOpenProjectTerminal={(projectId, projectName) => {
                setTerminalProject({ id: projectId, name: projectName });
              }}
              onStartProjectServer={(projectId) => {
                setLoading(true);
                setError(null);
                void startProjectServer(projectId)
                  .then((srv) => {
                    setNotice(srv.url ? `Dev server running at ${srv.url}.` : "Dev server started.");
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onOpenRuntimesTab={(tab) => {
                setRuntimeTab(tab);
                setSection("runtimes");
              }}
              onOpenDatabases={() => {
                setRuntimeTab("mysql");
                setSection("databases");
              }}
              onToggleApache={(start) => {
                setLoading(true);
                setError(null);
                void (start ? startApache() : stopApache())
                  .then(() => {
                    setNotice(start ? "Apache started." : "Apache stopped gracefully.");
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onToggleMysql={(start) => {
                const inst = mysqlOverview?.instances.find((i) => i.initialized);
                if (!inst) return;
                setLoading(true);
                setError(null);
                void (start ? startMysql(inst.id) : stopMysql(inst.id))
                  .then(() => {
                    setNotice(start ? `MySQL '${inst.id}' started.` : `MySQL '${inst.id}' stopped gracefully.`);
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
            />
          )}

          {onboardingStatus?.data_root_missing && (
            <div
              role="alert"
              className="flex flex-wrap items-center justify-between gap-3 rounded border border-red-300 bg-red-50 p-3 text-xs text-red-900 dark:border-red-800 dark:bg-red-950/50 dark:text-red-200"
            >
              <div className="min-w-0 flex-1 space-y-0.5">
                <div className="flex items-center gap-1.5 font-semibold">
                  <ShieldAlert className="h-4 w-4 shrink-0" />
                  Configured Data Root is missing or inaccessible
                </div>
                <p className="text-[11px]">
                  LocalDev Studio could not access{" "}
                  <code className="font-mono">{onboardingStatus.data_root}</code> and will{" "}
                  <strong>not</strong> recreate an empty folder automatically. Reconnect the drive
                  or locate your moved Data Root.
                </p>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={loading}
                  onClick={() => void refreshAll()}
                  className="rounded border border-red-300 bg-white px-2.5 py-1 text-[11px] font-medium text-red-800 hover:bg-red-100 disabled:opacity-50 dark:border-red-700 dark:bg-red-950 dark:text-red-200"
                >
                  Retry
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setWizardError(null);
                    setWizardStep(2);
                    setWizardOpen(true);
                  }}
                  className="rounded bg-red-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-red-800"
                >
                  Locate / Choose Data Root
                </button>
              </div>
            </div>
          )}

          {section === "overview" && doctor && (
            <>
              {onboardingStatus && (
                <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
                  <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
                    <span className="text-xs font-semibold">Setup, Helper & Runtime Readiness</span>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => setSection("runtimes")}
                        className="rounded border border-slate-300 px-2 py-0.5 text-[11px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                      >
                        Manage Runtimes
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setWizardError(null);
                          setWizardStep(1);
                          setWizardOpen(true);
                        }}
                        className="rounded border border-slate-300 px-2 py-0.5 text-[11px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                      >
                        Setup Wizard…
                      </button>
                    </div>
                  </div>
                  <div className="space-y-2 p-3 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div>
                        <span className="font-medium">Elevated Helper</span>
                        <span className="ml-2 text-[11px] text-slate-500">
                          {onboardingStatus.helper.message}
                        </span>
                      </div>
                      <HelperStatusBadge status={onboardingStatus.helper} />
                    </div>
                    {onboardingStatus.helper.remediation && (
                      <p className="text-[11px] text-amber-700 dark:text-amber-300">
                        {onboardingStatus.helper.remediation}
                      </p>
                    )}
                    <div className="grid grid-cols-1 gap-1.5 pt-1 sm:grid-cols-2 lg:grid-cols-4">
                      {onboardingStatus.runtimes.map((rt) => (
                        <div
                          key={rt.kind}
                          className="rounded border border-slate-200 px-2.5 py-1.5 dark:border-slate-800"
                        >
                          <div className="flex items-center justify-between gap-1">
                            <span className="truncate text-[11px] font-medium">{rt.label}</span>
                            <RuntimeReadinessBadge state={rt.state} />
                          </div>
                          <div className="mt-0.5 truncate text-[10px] text-slate-500">
                            {rt.active_label ??
                              (rt.incomplete_count > 0
                                ? `${rt.incomplete_count} incomplete`
                                : rt.external_count > 0
                                  ? `${rt.external_count} external (read-only)`
                                  : "Not imported")}
                          </div>
                        </div>
                      ))}
                    </div>
                    <div className="text-[11px] text-slate-500 dark:text-slate-400">
                      Data Root marker (<code>.localdev-root.json</code>):{" "}
                      {onboardingStatus.data_root_inspection.marker_error ? (
                        <span className="text-red-700 dark:text-red-300">
                          {onboardingStatus.data_root_inspection.marker_error}
                        </span>
                      ) : onboardingStatus.data_root_inspection.marker ? (
                        <span className="font-mono">
                          present ({onboardingStatus.data_root_inspection.marker.root_id.slice(0, 8)}…)
                        </span>
                      ) : (
                        <span>not created yet</span>
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* Compact Managed Stack Orchestrator Card */}
              <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
                <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
                  <span className="text-xs font-semibold">Managed Stack Status</span>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      disabled={loading || !bridgeAvailable}
                      onClick={() => {
                        setLoading(true);
                        setError(null);
                        void startStackAll()
                          .then((rep) => {
                            setLastStackReport(rep);
                            if (rep.succeeded) setNotice(rep.message);
                            else setError(rep.message);
                            return refreshAll();
                          })
                          .catch((e) => setError(formatError(e)))
                          .finally(() => setLoading(false));
                      }}
                      className="inline-flex items-center gap-1 rounded border border-emerald-300 bg-emerald-50 px-2.5 py-0.5 text-[11px] font-medium text-emerald-800 hover:bg-emerald-100 disabled:opacity-50 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300"
                    >
                      <Play className="h-3 w-3" /> Start All
                    </button>
                    <button
                      type="button"
                      disabled={loading || !bridgeAvailable}
                      onClick={() => {
                        setLoading(true);
                        setError(null);
                        void stopStackAll()
                          .then((rep) => {
                            setLastStackReport(rep);
                            if (rep.succeeded) setNotice(rep.message);
                            else setError(rep.message);
                            return refreshAll();
                          })
                          .catch((e) => setError(formatError(e)))
                          .finally(() => setLoading(false));
                      }}
                      className="inline-flex items-center gap-1 rounded border border-red-300 bg-red-50 px-2.5 py-0.5 text-[11px] font-medium text-red-800 hover:bg-red-100 disabled:opacity-50 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300"
                    >
                      <Square className="h-3 w-3" /> Stop All
                    </button>
                  </div>
                </div>
                <div className="grid grid-cols-1 gap-2 p-3 text-xs sm:grid-cols-2">
                  <div className="flex items-center justify-between rounded border border-slate-200 px-2.5 py-1.5 dark:border-slate-800">
                    <div>
                      <div className="font-medium">MySQL</div>
                      <div className="text-[10px] text-slate-500">
                        {stackStatus?.mysql_instance_id ?? "No initialized instance"}
                        {stackStatus?.mysql_port ? ` · :${stackStatus.mysql_port}` : ""}
                        {stackStatus?.mysql_pid ? ` · PID ${stackStatus.mysql_pid}` : ""}
                      </div>
                    </div>
                    <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium dark:bg-slate-800">
                      {stackStatus?.mysql_state ?? "NotStarted"}
                    </span>
                  </div>
                  <div className="flex items-center justify-between rounded border border-slate-200 px-2.5 py-1.5 dark:border-slate-800">
                    <div>
                      <div className="font-medium">Apache HTTP Server</div>
                      <div className="text-[10px] text-slate-500">
                        {stackStatus?.apache_port ? `:${stackStatus.apache_port}` : "Unconfigured"}
                        {stackStatus?.apache_pid ? ` · PID ${stackStatus.apache_pid}` : ""}
                      </div>
                    </div>
                    <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium dark:bg-slate-800">
                      {stackStatus?.apache_state ?? "NotStarted"}
                    </span>
                  </div>
                </div>
                {lastStackReport && (
                  <div className="border-t border-slate-200 bg-slate-50 px-3 py-2 text-[10px] dark:border-slate-800 dark:bg-slate-950">
                    <div className="font-semibold">{lastStackReport.message}</div>
                    <div className="mt-1 space-y-0.5 font-mono">
                      {lastStackReport.steps.map((s) => (
                        <div key={s.step}>
                          [{s.succeeded ? "OK" : "FAIL"}] {s.step}: {s.detail}
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </section>

              {/* Non-loopback warning */}
              {!doctor.is_loopback_bind && (
                <div className="flex items-start gap-2 rounded border border-red-300 bg-red-50 p-3 text-xs text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
                  <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0" />
                  <span>
                    Services are not bound strictly to loopback (127.0.0.1). Exposing dev services on a LAN or public Wi-Fi increases security risk.
                  </span>
                </div>
              )}

              {/* Port Conflicts */}
              <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
                <div className="border-b border-slate-200 px-3 py-2 text-xs font-semibold dark:border-slate-800">
                  Service Port Checks (Non-Destructive)
                </div>
                <div className="divide-y divide-slate-200 dark:divide-slate-800">
                  {doctor.port_conflicts.map((conflict) => (
                    <div key={conflict.service} className="px-3 py-2.5 text-xs">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2">
                          <span className="font-medium capitalize">{conflict.service}</span>
                          <code className="rounded bg-slate-100 px-1.5 py-0.5 text-[11px] dark:bg-slate-800">
                            port {conflict.configured_port}
                          </code>
                          {conflict.in_use ? (
                            <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
                              <AlertTriangle className="h-3 w-3" /> In use externally
                            </span>
                          ) : (
                            <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                              <CheckCircle2 className="h-3 w-3" /> Available
                            </span>
                          )}
                        </div>
                        {conflict.in_use && conflict.suggested_port && (
                          <button
                            type="button"
                            onClick={() => requestPortChange(conflict)}
                            className="rounded border border-slate-300 px-2 py-1 text-[11px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                          >
                            Use {conflict.suggested_port}…
                          </button>
                        )}
                      </div>
                      {conflict.in_use && (
                        <div className="mt-1.5 space-y-1 text-[11px] text-slate-600 dark:text-slate-300">
                          <p>{conflict.explanation}</p>
                          {conflict.owners.map((owner) => (
                            <div key={owner.pid} className="font-mono text-[10px] text-slate-500">
                              PID {owner.pid}
                              {owner.process_name ? ` · ${owner.process_name}` : ""}
                              {owner.executable_path ? ` · ${owner.executable_path}` : ""}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              </section>

              {/* Prerequisites */}
              <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
                <div className="border-b border-slate-200 px-3 py-2 text-xs font-semibold dark:border-slate-800">
                  Windows & Toolchain Prerequisites
                </div>
                <div className="divide-y divide-slate-200 dark:divide-slate-800">
                  {doctor.prerequisites.map((check) => (
                    <div key={check.id} className="px-3 py-2.5 text-xs">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2">
                          <span className="font-medium">{check.label}</span>
                          {check.detected_version && (
                            <code className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                              {check.detected_version}
                            </code>
                          )}
                        </div>
                        <StatusBadge state={check.state} />
                      </div>
                      <p className="mt-1 text-[11px] text-slate-600 dark:text-slate-400">
                        {check.detail}
                      </p>
                      {check.instructions && (
                        <p className="mt-1 text-[11px] text-slate-700 dark:text-slate-300">
                          {check.instructions}
                        </p>
                      )}
                      {check.official_url && (
                        <button
                          type="button"
                          onClick={() => requestOpenUrl(check.label, check.official_url!)}
                          className="mt-1.5 inline-flex items-center gap-1 text-[11px] font-medium text-sky-700 hover:underline dark:text-sky-400"
                        >
                          <ExternalLink className="h-3 w-3" /> Open official Microsoft page
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              </section>

              {/* Storage Separation Summary */}
              <section className="rounded border border-slate-200 bg-white px-3 py-2.5 text-xs dark:border-slate-800 dark:bg-slate-900">
                <div className="mb-1.5 font-semibold">Storage Separation</div>
                <dl className="grid grid-cols-[120px_1fr] gap-y-1 text-[11px]">
                  <dt className="text-slate-500">Data Root</dt>
                  <dd className="font-mono">{doctor.data_root}</dd>
                  <dt className="text-slate-500">App Metadata</dt>
                  <dd className="font-mono">{doctor.metadata_dir}</dd>
                  <dt className="text-slate-500">App Logs</dt>
                  <dd className="font-mono">{doctor.app_logs_dir}</dd>
                </dl>
                {(doctor.path_warnings.has_spaces ||
                  doctor.path_warnings.in_program_files ||
                  doctor.path_warnings.exceeds_recommended_length) && (
                  <p className="mt-2 text-[11px] text-amber-700 dark:text-amber-300">
                    Warning: Data root contains spaces, exceeds 64 chars, or is under Program Files. Prefer a short path like C:\LocalDev.
                  </p>
                )}
              </section>
            </>
          )}

          {section === "overview" && !doctor && (
            <div className="glass-card rounded-2xl p-6 text-center text-xs text-slate-600 dark:text-slate-300">
              <Activity className="mx-auto mb-2 h-6 w-6 text-emerald-500 dark:text-cyan-400" />
              <div className="font-semibold text-slate-900 dark:text-white">System Doctor Ready</div>
              <p className="mt-1 text-slate-500 dark:text-slate-400">
                Launch inside the LocalDev Studio desktop app to inspect Windows prerequisites, ports, and helper status.
              </p>
            </div>
          )}

          {section === "projects" && (
            <ProjectsContainer
              bridgeAvailable={bridgeAvailable}
              dataRoot={settings?.data_root ?? "C:\\LocalDev"}
              apachePort={settings?.apache_port ?? 80}
              phpOverview={phpOverview}
              composerOverview={composerOverview}
              mysqlOverview={mysqlOverview}
              apacheInstalled={(apacheOverview?.managed.length ?? 0) > 0}
              autoOpenCreateKey={autoOpenCreateKey}
              initialProjectId={initialProjectId}
              onInitialProjectHandled={() => setInitialProjectId(null)}
              onNotify={(msg) => {
                setError(null);
                setNotice(msg);
              }}
              onError={(msg) => {
                setNotice(null);
                setError(msg);
              }}
              onGoToRuntimes={() => {
                setRuntimeTab("quick");
                setSection("runtimes");
              }}
              onInstallCoreBundle={async () => {
                setLoading(true);
                setError(null);
                try {
                  const res = await installCoreBundle(true);
                  setNotice(res.message);
                  await refreshAll();
                } catch (e) {
                  setError(formatError(e));
                  throw e;
                } finally {
                  setLoading(false);
                }
              }}
            />
          )}

          {(section === "runtimes" || section === "databases") && (
            <div className="space-y-4">
              {/* Clean Sub-Tabs */}
              <div
                className="flex flex-wrap gap-2 pb-1"
                role="tablist"
                aria-label="Runtime management tabs"
              >
                {(
                  [
                    { id: "quick", label: "Quick Setup", ok: false },
                    {
                      id: "php",
                      label: "PHP",
                      ok: (phpOverview?.managed.length ?? 0) > 0,
                    },
                    {
                      id: "composer",
                      label: "Composer",
                      ok: (composerOverview?.managed.length ?? 0) > 0,
                    },
                    {
                      id: "apache",
                      label: "Apache",
                      ok: (apacheOverview?.managed.length ?? 0) > 0,
                    },
                    {
                      id: "mysql",
                      label: "MySQL",
                      ok: (mysqlOverview?.managed.length ?? 0) > 0,
                    },
                    { id: "import", label: "Import Archive", ok: false },
                  ] as const
                ).map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    role="tab"
                    aria-selected={runtimeTab === t.id}
                    onClick={() => setRuntimeTab(t.id)}
                    className={`inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-medium transition cursor-pointer ${
                      runtimeTab === t.id
                        ? "nav-pill-active text-white"
                        : "border border-slate-900/10 bg-white/80 text-slate-600 hover:border-slate-900/20 hover:text-slate-900 dark:border-white/10 dark:bg-[#11172b]/80 dark:text-slate-300 dark:hover:border-white/25 dark:hover:text-white"
                    }`}
                  >
                    {t.id !== "quick" && t.id !== "import" && (
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          t.ok
                            ? "bg-emerald-400 shadow-[0_0_6px_rgba(74,222,128,0.8)]"
                            : "bg-slate-500"
                        }`}
                      />
                    )}
                    {t.label}
                  </button>
                ))}
              </div>

              {runtimeTab === "quick" && (
                <QuickSetupSection
                  bridgeAvailable={bridgeAvailable}
                  phpOverview={phpOverview}
                  composerOverview={composerOverview}
                  apacheOverview={apacheOverview}
                  mysqlOverview={mysqlOverview}
                  caBundle={caBundle}
                  guides={guides}
                  detected={detectedArchives}
                  offers={offers}
                  offersLoading={offersLoading}
                  busy={loading}
                  onRefreshOffers={() => {
                    if (!bridgeAvailable) return;
                    setOffersLoading(true);
                    setError(null);
                    void fetchOfficialOffers()
                      .then((list) => {
                        setOffers(list);
                        setNotice(
                          `Loaded ${list.length} official verified release(s). Click Install to review and proceed.`,
                        );
                      })
                      .catch((e) => setError(formatError(e)))
                      .finally(() => setOffersLoading(false));
                  }}
                  onRequestDownloadInstall={(offer) => {
                    if (!ensureBridge()) return;
                    setPending({
                      title: `Download and install ${offer.display_name}?`,
                      description: `Source: ${offer.download_url}\nLicense: ${offer.license}\nSHA-256: ${offer.expected_checksum}\n\nThe file will be downloaded to cache, verified via SHA-256 (aborted on mismatch), extracted into your isolated Data Root, and set as default if none is active.`,
                      confirmLabel: `Install ${offer.display_name}`,
                      run: async () => {
                        setLoading(true);
                        try {
                          const res = await downloadAndInstallRuntime(offer, true);
                          setNotice(res.message);
                          await refreshAll();
                        } finally {
                          setLoading(false);
                        }
                      },
                    });
                  }}
                  onRequestInstallCoreBundle={() => {
                    if (!ensureBridge()) return;
                    setPending({
                      title: "Install PHP + Composer + CA Bundle?",
                      description:
                        "Downloads the latest official PHP (NTS x64) from windows.php.net, Composer from getcomposer.org, and Mozilla cacert.pem from curl.se.\n\nEach file is verified via SHA-256 (aborted on mismatch), extracted into your isolated Data Root, set as default if none is active, and wired for HTTPS. Existing installations are never overwritten.",
                      confirmLabel: "Download & Install",
                      run: async () => {
                        setLoading(true);
                        try {
                          const res = await installCoreBundle(true);
                          setNotice(res.message);
                          await refreshAll();
                        } finally {
                          setLoading(false);
                        }
                      },
                    });
                  }}
                  onRequestQuickSetupMysql={(runtimeId) => {
                    if (!ensureBridge()) return;
                    setLoading(true);
                    setError(null);
                    void quickSetupMysql(runtimeId, null)
                      .then((inst) => {
                        setNotice(
                          `MySQL instance '${inst.id}' created and initialized on 127.0.0.1:${inst.port}.`,
                        );
                        return refreshAll();
                      })
                      .catch((e) => setError(formatError(e)))
                      .finally(() => setLoading(false));
                  }}
                  onRequestQuickImport={(archive) => {
                    if (!ensureBridge()) return;
                    setPending({
                      title: `Import ${archive.filename}?`,
                      description: `Detected ${archive.guessed_kind?.toUpperCase() ?? "runtime"} (${archive.guessed_version ?? "local"}) from ${archive.source_label}.\nRuntime ID: ${archive.suggested_id ?? "auto"}\n\nThis archive has no pre-verified checksum manifest attached. LocalDev Studio will still run ZIP/PHAR safety validation and never overwrite existing installations.`,
                      confirmLabel: "Import Anyway",
                      run: async () => {
                        setLoading(true);
                        try {
                          const res = await importDetectedArchive(archive.path, true);
                          setNotice(res.message);
                          await refreshAll();
                        } finally {
                          setLoading(false);
                        }
                      },
                    });
                  }}
                  onOpenOfficialUrl={requestOpenUrl}
                  onOpenTab={(tab) => setRuntimeTab(tab)}
                />
              )}

              {runtimeTab === "php" && (
              <PhpManagerSection
                overview={phpOverview}
                caBundle={caBundle}
                busy={loading}
                onSetActive={(runtimeId) => {
                  setLoading(true);
                  setError(null);
                  void setDefaultCliPhp(runtimeId)
                    .then((sel) => {
                      setNotice(
                        sel
                          ? `Active CLI PHP set to ${sel.version} (Windows PATH unchanged).`
                          : "Cleared LocalDev default CLI PHP selection.",
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onToggleExtension={(runtimeId, toggle) => {
                  setLoading(true);
                  setError(null);
                  void updateManagedPhpIni(runtimeId, {}, [toggle])
                    .then(() => {
                      setNotice(
                        `Extension '${toggle.name}' ${toggle.enabled ? "enabled" : "disabled"} and validated.`,
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onImportCaBundle={(sourcePath, expectedSha256) => {
                  setLoading(true);
                  setError(null);
                  void importCaBundle(sourcePath, expectedSha256)
                    .then((res) => {
                      setNotice(
                        `Imported CA bundle (${res.certificate_count} cert(s), ${res.verification_status}).`,
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onWireCaBundle={(runtimeId) => {
                  setLoading(true);
                  setError(null);
                  void wireCaBundle(runtimeId)
                    .then(() => {
                      setNotice(`Wired curl.cainfo and openssl.cafile into '${runtimeId}'.`);
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
              />
              )}
              {runtimeTab === "composer" && (
              <ComposerManagerSection
                overview={composerOverview}
                config={composerConfig}
                lastResult={composerResult}
                busy={loading}
                onOpenOfficialUrl={requestOpenUrl}
                onInstallPhar={(req) => {
                  setLoading(true);
                  setError(null);
                  setNotice(null);
                  void installComposerPhar(req)
                    .then((inst) => {
                      setNotice(
                        `Installed Composer ${inst.version ?? inst.id} (${inst.verification_status}).`,
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onSetActive={(composerId) => {
                  setLoading(true);
                  setError(null);
                  void setDefaultComposer(composerId)
                    .then((selected) => {
                      setNotice(
                        selected
                          ? `Active Composer set to '${selected}' (Windows PATH unchanged).`
                          : "Cleared active Composer selection.",
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRunAction={(action, workingDir) => {
                  setLoading(true);
                  setError(null);
                  void runComposerAction(action, workingDir)
                    .then((res) => {
                      setComposerResult(res);
                      setNotice(
                        `Composer '${res.action}' finished (exit ${res.exit_code ?? "?"}).`,
                      );
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRequestProjectAction={(title, description, confirmLabel, action, workingDir) => {
                  setPending({
                    title,
                    description,
                    confirmLabel,
                    run: async () => {
                      setLoading(true);
                      try {
                        const res = await runComposerAction(action, workingDir);
                        setComposerResult(res);
                        setNotice(
                          `Composer '${res.action}' finished (exit ${res.exit_code ?? "?"}).`,
                        );
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onSaveConfig={(nextCfg) => {
                  setLoading(true);
                  setError(null);
                  void updateComposerConfig(nextCfg)
                    .then((res) => {
                      setNotice(
                        res.backup_path
                          ? `Composer config saved (backup created).`
                          : "Composer config saved.",
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
              />
              )}
              {runtimeTab === "apache" && (
              <ApacheManagerSection
                overview={apacheOverview}
                phpOverview={phpOverview}
                diagnostics={apacheDiagnostics}
                logs={apacheLogs}
                vhosts={vhosts}
                busy={loading}
                onOpenOfficialUrl={requestOpenUrl}
                onUpsertVhost={(spec) => {
                  setLoading(true);
                  setError(null);
                  void upsertApacheVhost(spec)
                    .then((res) => {
                      setNotice(`VirtualHost '${res.row.domain}' saved (${res.validation_syntax}).`);
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onToggleVhost={(id, enabled) => {
                  setLoading(true);
                  setError(null);
                  void setApacheVhostEnabled(id, enabled)
                    .then((res) => {
                      setNotice(
                        `VirtualHost '${res.row.domain}' ${enabled ? "enabled" : "disabled"}.`,
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRequestRemoveVhost={(vh) => {
                  setPending({
                    title: `Remove VirtualHost '${vh.domain}'?`,
                    description: `Deletes the managed Apache VirtualHost config (backup saved first). Your project files in '${vh.document_root}' are NEVER modified or deleted.`,
                    confirmLabel: "Remove VirtualHost",
                    run: async () => {
                      setLoading(true);
                      try {
                        await removeApacheVhost(vh.id);
                        setNotice(`Removed VirtualHost '${vh.domain}'.`);
                        await refreshAll();
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onSetActive={(runtimeId) => {
                  setLoading(true);
                  setError(null);
                  void setActiveApacheVersion(runtimeId)
                    .then((selected) => {
                      setNotice(
                        selected
                          ? `Active Apache set to '${selected}' (Windows PATH unchanged).`
                          : "Cleared active Apache selection.",
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRequestConfigUpdate={(nextCfg) => {
                  setPending({
                    title: "Apply Apache configuration?",
                    description: `LocalDev Studio will validate the candidate config with httpd.exe -t, back up the existing config, and listen on ${nextCfg.bind_address}:${nextCfg.port}. External Apache installs will never be touched.`,
                    confirmLabel: "Validate & Apply",
                    run: async () => {
                      setLoading(true);
                      try {
                        const res = await updateApacheConfig(nextCfg);
                        setNotice(`Apache config applied (${res.validation_output}).`);
                        await refreshAll();
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onValidateConfig={() => {
                  setLoading(true);
                  setError(null);
                  void validateApacheConfig()
                    .then((res) => setNotice(`Apache syntax check: ${res.validation_output}`))
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onStart={() => {
                  setLoading(true);
                  setError(null);
                  void startApache()
                    .then(() => {
                      setNotice("Apache started (waiting for HTTP health probe).");
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onStop={() => {
                  setLoading(true);
                  setError(null);
                  void stopApache()
                    .then(() => {
                      setNotice("Apache stopped gracefully.");
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRestart={() => {
                  setLoading(true);
                  setError(null);
                  void restartApache()
                    .then(() => {
                      setNotice("Apache restarted.");
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onReload={() => {
                  setLoading(true);
                  setError(null);
                  void reloadApache()
                    .then(() => {
                      setNotice("Apache reloaded after preflight validation.");
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onLoadDiagnostics={() => {
                  void getApacheDiagnostics()
                    .then(setApacheDiagnostics)
                    .catch((e) => setError(formatError(e)));
                }}
                onLoadLogs={(kind) => {
                  void getApacheLogs(kind, 200)
                    .then(setApacheLogs)
                    .catch((e) => setError(formatError(e)));
                }}
              />
              )}
              {runtimeTab === "mysql" && (
              <MysqlManagerSection
                overview={mysqlOverview}
                phpMyAdmin={phpMyAdminStatus}
                probe={mysqlProbe}
                databases={mysqlDbs}
                users={mysqlUsers}
                backups={mysqlBackups}
                logs={mysqlLogs}
                busy={loading}
                onOpenOfficialUrl={requestOpenUrl}
                onInstallPhpMyAdmin={() => {
                  setPending({
                    title: "Download and install official phpMyAdmin?",
                    description:
                      "Downloads the latest official phpMyAdmin release from files.phpmyadmin.net (GPLv2, SHA-256 verified) into <DataRoot>\\tools\\phpmyadmin\\.\n\nIt will be served strictly on 127.0.0.1 with cookie login (no passwords stored in config files).",
                    confirmLabel: "Download & Install",
                    run: async () => {
                      setLoading(true);
                      try {
                        const st = await installPhpMyAdmin(true);
                        setPhpMyAdminStatus(st);
                        setNotice(`Installed phpMyAdmin ${st.version ?? ""}. Click Open phpMyAdmin to launch in Chrome.`);
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onOpenPhpMyAdmin={() => {
                  setLoading(true);
                  setError(null);
                  void openPhpMyAdminInChrome()
                    .then((st) => {
                      setPhpMyAdminStatus(st);
                      setNotice(
                        st.chrome_detected
                          ? `Opened phpMyAdmin in Google Chrome (${st.url ?? "127.0.0.1"}).`
                          : `Opened phpMyAdmin in your default browser (${st.url ?? "127.0.0.1"}).`,
                      );
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onStopPhpMyAdmin={() => {
                  setLoading(true);
                  setError(null);
                  void stopPhpMyAdmin()
                    .then((st) => {
                      setPhpMyAdminStatus(st);
                      setNotice("Stopped phpMyAdmin server.");
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onSetActiveRuntime={(runtimeId) => {
                  setLoading(true);
                  setError(null);
                  void setActiveMysqlRuntime(runtimeId)
                    .then(() => {
                      setNotice(
                        runtimeId
                          ? `Active MySQL runtime set to '${runtimeId}'.`
                          : "Cleared active MySQL runtime.",
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onCreateInstance={(runtimeId, instanceId, port) => {
                  setLoading(true);
                  setError(null);
                  void createMysqlInstance(runtimeId, instanceId, "127.0.0.1", port)
                    .then((inst) => {
                      setNotice(`Created uninitialized MySQL instance '${inst.id}'.`);
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onQuickSetup={(runtimeId) => {
                  setLoading(true);
                  setError(null);
                  void quickSetupMysql(runtimeId, null)
                    .then((inst) => {
                      setNotice(
                        `MySQL instance '${inst.id}' created and initialized on 127.0.0.1:${inst.port}.`,
                      );
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRequestInitialize={(inst) => {
                  setPending({
                    title: `Initialize new MySQL data directory '${inst.id}'?`,
                    description: `Runs mysqld --initialize inside the empty isolated directory:\n${inst.data_dir}\n\nExisting non-empty directories are always refused. Root credential is stored in Windows Credential Manager (never logged).`,
                    confirmLabel: "Initialize Instance",
                    run: async () => {
                      setLoading(true);
                      try {
                        await initializeMysqlInstance(inst.id);
                        setNotice(`MySQL instance '${inst.id}' initialized safely.`);
                        await refreshAll();
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onStart={(instanceId) => {
                  setLoading(true);
                  setError(null);
                  void startMysql(instanceId)
                    .then(() => {
                      setNotice(`MySQL instance '${instanceId}' started.`);
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onStop={(instanceId) => {
                  setLoading(true);
                  setError(null);
                  void stopMysql(instanceId)
                    .then(() => {
                      setNotice(`MySQL instance '${instanceId}' stopped gracefully.`);
                      return refreshAll();
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onTestConnection={(instanceId) => {
                  setLoading(true);
                  setError(null);
                  void testMysqlConnection(instanceId)
                    .then((p) => {
                      setMysqlProbe(p);
                      setNotice(`Connected to MySQL ${p.server_version}.`);
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onLoadMetadata={(instanceId) => {
                  setLoading(true);
                  setError(null);
                  void Promise.all([
                    listMysqlDatabases(instanceId),
                    listMysqlUsers(instanceId),
                    listMysqlBackups(instanceId),
                  ])
                    .then(([dbs, usrs, baks]) => {
                      setMysqlDbs(dbs);
                      setMysqlUsers(usrs);
                      setMysqlBackups(baks);
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onCreateDatabase={(instanceId, dbName) => {
                  setLoading(true);
                  setError(null);
                  void createMysqlDatabase(instanceId, dbName)
                    .then(() => listMysqlDatabases(instanceId))
                    .then((dbs) => {
                      setMysqlDbs(dbs);
                      setNotice(`Created database '${dbName}'.`);
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRequestDropDatabase={(instanceId, dbName) => {
                  setPending({
                    title: `Permanently DROP database '${dbName}'?`,
                    description: `This action is irreversible without a verified backup! Confirm dropping '${dbName}' on instance '${instanceId}'.`,
                    confirmLabel: `Drop ${dbName}`,
                    run: async () => {
                      setLoading(true);
                      try {
                        await dropMysqlDatabase(instanceId, dbName, dbName);
                        setMysqlDbs(await listMysqlDatabases(instanceId));
                        setNotice(`Dropped database '${dbName}'.`);
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onCreateUser={(instanceId, username, host, password) => {
                  setLoading(true);
                  setError(null);
                  void createMysqlUser(instanceId, username, host, password)
                    .then(() => listMysqlUsers(instanceId))
                    .then((usrs) => {
                      setMysqlUsers(usrs);
                      setNotice(`Created MySQL user '${username}'@'${host}'.`);
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onGrantDatabase={(instanceId, username, host, dbName) => {
                  setLoading(true);
                  setError(null);
                  void grantMysqlDatabase(instanceId, username, host, dbName)
                    .then(() => {
                      setNotice(
                        `Granted scoped privileges on '${dbName}' to '${username}'@'${host}'.`,
                      );
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onUpdateUserPassword={(instanceId, username, host, newPassword) => {
                  setLoading(true);
                  setError(null);
                  void updateMysqlUserPassword(instanceId, username, host, newPassword)
                    .then(() => {
                      setNotice(`Updated password for '${username}'@'${host}'.`);
                    })
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRequestDeleteUser={(instanceId, username, host) => {
                  setPending({
                    title: `Delete MySQL user '${username}'@'${host}'?`,
                    description: `Removes account '${username}'@'${host}' from instance '${instanceId}'. Protected root/system accounts cannot be deleted.`,
                    confirmLabel: `Delete ${username}`,
                    run: async () => {
                      setLoading(true);
                      try {
                        await deleteMysqlUser(instanceId, username, host);
                        setMysqlUsers(await listMysqlUsers(instanceId));
                        setNotice(`Deleted MySQL user '${username}'@'${host}'.`);
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onCreateBackup={(instanceId, dbName) => {
                  setLoading(true);
                  setError(null);
                  void createMysqlBackup(instanceId, dbName)
                    .then((b) => {
                      setNotice(`Verified backup created (${Math.round(b.size_bytes / 1024)} KB).`);
                      return listMysqlBackups(instanceId);
                    })
                    .then(setMysqlBackups)
                    .catch((e) => setError(formatError(e)))
                    .finally(() => setLoading(false));
                }}
                onRequestRestoreBackup={(instanceId, backup) => {
                  setPending({
                    title: `Restore MySQL backup?`,
                    description: `Restoring ${backup.file_path} may overwrite existing tables in '${instanceId}'. SHA-256 and completion markers are verified before restore.`,
                    confirmLabel: "Verify & Restore",
                    run: async () => {
                      setLoading(true);
                      try {
                        await restoreMysqlBackup(instanceId, backup.id, null);
                        setNotice(`Backup restored safely into '${instanceId}'.`);
                      } finally {
                        setLoading(false);
                      }
                    },
                  });
                }}
                onLoadLogs={(instanceId) => {
                  void getMysqlLogs(instanceId, 200)
                    .then(setMysqlLogs)
                    .catch((e) => setError(formatError(e)));
                }}
              />
              )}
              {runtimeTab === "import" && (
              <RuntimeManagerPanel
              bridgeAvailable={bridgeAvailable}
              guides={guides}
              runtimes={runtimes}
              detected={detectedArchives}
              busy={loading}
              onOpenOfficialUrl={requestOpenUrl}
              onImport={(req) => {
                setLoading(true);
                setError(null);
                setNotice(null);
                void importRuntimeArchive(req)
                  .then((meta) => {
                    setNotice(`Imported '${meta.id}' (${meta.verification_status}).`);
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onValidate={(id) => {
                void validateRuntime(id)
                  .then((report) => {
                    if (report.valid) {
                      setNotice(`Runtime '${id}' validation passed.`);
                    } else {
                      setError(`Runtime '${id}' issues: ${report.issues.join(" ")}`);
                    }
                  })
                  .catch((e) => setError(formatError(e)));
              }}
              onRequestRemove={(meta) => {
                setPending({
                  title: `Remove managed runtime '${meta.id}'?`,
                  description: `Only ${meta.install_dir} will be removed. Your projects, databases, configs, and backups will NOT be affected.`,
                  confirmLabel: "Remove Runtime",
                  run: async () => {
                    await removeRuntime(meta.id);
                    setNotice(`Removed managed runtime '${meta.id}'.`);
                    await refreshAll();
                  },
                });
              }}
              onRecover={() => {
                void recoverInterruptedImports()
                  .then((r) => {
                    setNotice(
                      `Cleaned ${r.staging_dirs_cleaned} staging dir(s) and marked ${r.interrupted_rows_marked} interrupted row(s).`,
                    );
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)));
              }}
              onRescan={() => {
                void discoverRuntimesFromDisk()
                  .then((found) => {
                    setNotice(`Rediscovered ${found.length} runtime(s) on disk.`);
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)));
              }}
              />
              )}
            </div>
          )}

          {section === "domains" && (
            <DomainsPanel
              domains={domains}
              backups={hostsBackups}
              diffPreview={diffPreview}
              diffMode={diffMode}
              checkResults={domainChecks}
              busy={loading}
              onPreviewSync={() => {
                setLoading(true);
                setError(null);
                void previewHostsDiff(null)
                  .then((p) => {
                    setDiffMode("apply");
                    setDiffPreview(p);
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onPreviewRemoveAll={() => {
                setLoading(true);
                setError(null);
                void previewHostsDiff([])
                  .then((p) => {
                    setDiffMode("remove");
                    setDiffPreview(p);
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onPreviewRestoreBackup={(backupId) => {
                setLoading(true);
                setError(null);
                void previewHostsBackupRestore(backupId)
                  .then((p) => {
                    setDiffMode("apply");
                    setDiffPreview(p);
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onConfirmApplyDiff={(preview, mode) => {
                setDiffPreview(null);
                setDiffMode(null);
                setLoading(true);
                setError(null);
                const call =
                  mode === "remove"
                    ? removeManagedHosts(preview.expected_hosts_sha256, true)
                    : applyHostsDiff(
                        preview.expected_hosts_sha256,
                        preview.desired_managed_entries,
                        true,
                      );
                void call
                  .then((res) => {
                    if (res.helper.ok) {
                      setNotice(res.helper.message);
                    } else {
                      setError(res.helper.message);
                    }
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onCloseDiff={() => {
                setDiffPreview(null);
                setDiffMode(null);
              }}
              onCheckResolution={(id) => {
                setLoading(true);
                void checkDomainResolution(id)
                  .then((res) =>
                    setDomainChecks((prev) => ({
                      ...prev,
                      [id]: res,
                    })),
                  )
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onToggleIpv6={(id, includeIpv6) => {
                setLoading(true);
                void setDomainIpv6(id, includeIpv6)
                  .then(() => {
                    setNotice(
                      `Updated IPv6 (::1) preference for '${id}'. Preview hosts sync to apply.`,
                    );
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onToggleVhost={(id, enabled, alsoPreviewHosts) => {
                setLoading(true);
                setError(null);
                void setApacheVhostEnabled(id, enabled)
                  .then(async (res) => {
                    setNotice(
                      `VirtualHost '${res.row.domain}' ${enabled ? "enabled" : "disabled"}.`,
                    );
                    await refreshAll();
                    if (alsoPreviewHosts) {
                      const p = await previewHostsDiff(null);
                      setDiffMode("apply");
                      setDiffPreview(p);
                    }
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onRequestRemoveDomain={(d) => {
                setPending({
                  title: `Remove domain '${d.domain}'?`,
                  description: `Deletes the managed Apache VirtualHost config (backup saved first). Project files in '${d.document_root}' are NEVER modified. You can preview removing the Windows hosts entry afterwards.`,
                  confirmLabel: "Remove Domain",
                  run: async () => {
                    setLoading(true);
                    try {
                      await removeApacheVhost(d.id);
                      setNotice(`Removed VirtualHost '${d.domain}'.`);
                      await refreshAll();
                    } finally {
                      setLoading(false);
                    }
                  },
                });
              }}
            />
          )}

          {section === "processes" && (
            <ProcessDiagnosticsPanel
              processes={processes}
              selected={selectedProcess}
              onSelect={(id) => {
                void getProcessDiagnostics(id)
                  .then(setSelectedProcess)
                  .catch((e) => setError(formatError(e)));
              }}
              onStart={(id) => {
                void startProcess(id)
                  .then(() => refreshAll())
                  .catch((e) => setError(formatError(e)));
              }}
              onStop={(id) => {
                void stopProcess(id)
                  .then(() => refreshAll())
                  .catch((e) => setError(formatError(e)));
              }}
              onRestart={(id) => {
                void restartProcess(id)
                  .then(() => refreshAll())
                  .catch((e) => setError(formatError(e)));
              }}
              onClearOutput={(id) => {
                void clearProcessOutput(id)
                  .then(() => getProcessDiagnostics(id))
                  .then(setSelectedProcess)
                  .catch((e) => setError(formatError(e)));
              }}
            />
          )}

          {section === "logs" && (
            <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
              <div className="flex items-center justify-between border-b border-slate-200 px-3 py-2 text-xs dark:border-slate-800">
                <span className="font-semibold">Latest Application Log</span>
                {logs?.file_path && (
                  <span className="font-mono text-[10px] text-slate-500">{logs.file_path}</span>
                )}
              </div>
              <pre className="max-h-[70vh] overflow-auto bg-slate-950 p-3 font-mono text-[11px] leading-relaxed text-slate-200">
                {logs && logs.lines.length > 0
                  ? logs.lines.join("\n")
                  : "No log lines recorded yet."}
              </pre>
            </section>
          )}

          {section === "settings" && (
            <div className="max-w-xl space-y-4">
              <div className="glass-card rounded-2xl p-5 text-xs">
                <div className="mb-3 text-sm font-semibold text-slate-900 dark:text-white">
                  Appearance (Day / Night Mode)
                </div>
                <div className="grid grid-cols-3 gap-2">
                  {(
                    [
                      { id: "light", label: "Day Mode", desc: "macOS Light", icon: <Sun className="h-4 w-4 text-amber-500" /> },
                      { id: "dark", label: "Night Mode", desc: "Cosmic Dark", icon: <Moon className="h-4 w-4 text-indigo-400" /> },
                      { id: "system", label: "Auto System", desc: "Follow OS", icon: <SettingsIcon className="h-4 w-4 text-slate-400" /> },
                    ] as const
                  ).map((opt) => {
                    const selected = themeMode === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => setThemeMode(opt.id)}
                        className={`flex flex-col items-start gap-1 rounded-xl border p-3 text-left transition cursor-pointer ${
                          selected
                            ? "border-blue-500/60 bg-blue-500/10 text-slate-900 shadow-sm dark:border-cyan-400/50 dark:bg-cyan-500/15 dark:text-white"
                            : "border-slate-900/10 bg-white/60 text-slate-700 hover:border-slate-900/20 dark:border-white/10 dark:bg-slate-900/40 dark:text-slate-300 dark:hover:border-white/20"
                        }`}
                      >
                        {opt.icon}
                        <span className="font-semibold">{opt.label}</span>
                        <span className="text-[10.5px] text-slate-500 dark:text-slate-400">
                          {opt.desc}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="glass-card rounded-2xl p-5 text-xs">
                <div className="mb-3 text-sm font-semibold text-slate-900 dark:text-white">
                  Profile
                </div>
                <label className="mb-1.5 block font-medium text-slate-700 dark:text-slate-300" htmlFor="display_name">
                  Greeting Name
                </label>
                <input
                  id="display_name"
                  type="text"
                  value={userName}
                  onChange={(e) => {
                    setUserName(e.target.value);
                    try {
                      localStorage.setItem("localdev.displayName", e.target.value || "Developer");
                    } catch {
                      /* ignore storage errors */
                    }
                  }}
                  placeholder="Your name"
                  className="w-full rounded-xl border px-3 py-2 text-xs"
                />
                <p className="mt-1.5 text-[11px] text-slate-500 dark:text-slate-400">
                  Shown on the Home greeting banner and sidebar profile.
                </p>
              </div>
              {!draftSettings && (
                <div className="glass-card rounded-2xl p-4 text-xs text-slate-500 dark:text-slate-400">
                  Runtime path and port settings are available when running inside the LocalDev Studio desktop shell.
                </div>
              )}
            </div>
          )}

          {section === "settings" && draftSettings && (
            <form
              onSubmit={(e) => void handleSaveSettings(e)}
              className="max-w-lg space-y-3 rounded border border-slate-200 bg-white p-4 text-xs dark:border-slate-800 dark:bg-slate-900"
            >
              <div>
                <label className="mb-1 block font-medium" htmlFor="data_root">
                  User Data Root (never deleted on uninstall)
                </label>
                <input
                  id="data_root"
                  type="text"
                  value={draftSettings.data_root}
                  onChange={(e) =>
                    setDraftSettings({ ...draftSettings, data_root: e.target.value })
                  }
                  className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
                />
              </div>

              <div className="grid grid-cols-3 gap-2">
                <div>
                  <label className="mb-1 block font-medium" htmlFor="bind_address">
                    Bind Address
                  </label>
                  <input
                    id="bind_address"
                    type="text"
                    value={draftSettings.bind_address}
                    onChange={(e) =>
                      setDraftSettings({ ...draftSettings, bind_address: e.target.value })
                    }
                    className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block font-medium" htmlFor="apache_port">
                    Apache Port
                  </label>
                  <input
                    id="apache_port"
                    type="number"
                    min={1}
                    max={65535}
                    value={draftSettings.apache_port}
                    onChange={(e) =>
                      setDraftSettings({
                        ...draftSettings,
                        apache_port: Number(e.target.value),
                      })
                    }
                    className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block font-medium" htmlFor="mysql_port">
                    MySQL Port
                  </label>
                  <input
                    id="mysql_port"
                    type="number"
                    min={1}
                    max={65535}
                    value={draftSettings.mysql_port}
                    onChange={(e) =>
                      setDraftSettings({
                        ...draftSettings,
                        mysql_port: Number(e.target.value),
                      })
                    }
                    className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
              </div>

              <div>
                <label className="mb-1 block font-medium" htmlFor="mysql_timeout">
                  MySQL Graceful Shutdown Timeout (seconds)
                </label>
                <input
                  id="mysql_timeout"
                  type="number"
                  min={10}
                  max={300}
                  value={draftSettings.graceful_mysql_timeout_secs}
                  onChange={(e) =>
                    setDraftSettings({
                      ...draftSettings,
                      graceful_mysql_timeout_secs: Number(e.target.value),
                    })
                  }
                  className="w-32 rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
                />
              </div>

              <div className="pt-1">
                <button
                  type="submit"
                  className="btn-gradient-primary rounded-xl px-4 py-2 text-xs font-semibold text-white cursor-pointer"
                >
                  Save Settings
                </button>
              </div>
            </form>
          )}
        </div>
      </main>

      {onboardingStatus && (
        <OnboardingWizard
          open={wizardOpen}
          initialStep={wizardStep}
          status={onboardingStatus}
          busy={wizardBusy}
          error={wizardError}
          canClose={!onboardingStatus.needs_onboarding}
          onInspectPath={inspectDataRoot}
          onPickFolder={async () => {
            if (!ensureBridge()) return null;
            const picked = await openDialog({ directory: true, multiple: false });
            return typeof picked === "string" ? picked : null;
          }}
          onOpenOfficialUrl={requestOpenUrl}
          onComplete={async (dataRoot, useExisting) => {
            setWizardBusy(true);
            setWizardError(null);
            try {
              const res = await completeOnboarding(dataRoot, useExisting);
              setWizardOpen(false);
              setNotice(
                useExisting
                  ? `Connected existing Data Root (${res.settings.data_root}). Discovered ${res.discovered_runtimes_count} runtime(s)${res.incomplete_runtimes_count > 0 ? ` (${res.incomplete_runtimes_count} incomplete — open Runtimes to recover)` : ""}.`
                  : `Initialized Data Root (${res.settings.data_root}). Open Runtimes anytime to import official PHP, Composer, Apache, or MySQL archives.`,
              );
              await refreshAll();
            } catch (err) {
              setWizardError(formatError(err));
            } finally {
              setWizardBusy(false);
            }
          }}
          onClose={() => {
            setWizardError(null);
            setWizardOpen(false);
          }}
        />
      )}

      <ConfirmDialog
        open={pending !== null}
        title={pending?.title ?? ""}
        description={pending?.description ?? ""}
        confirmLabel={pending?.confirmLabel ?? "Confirm"}
        onCancel={() => setPending(null)}
        onConfirm={() => {
          const action = pending;
          setPending(null);
          if (!action) return;
          setError(null);
          void action.run().catch((e) => setError(formatError(e)));
        }}
      />

      {terminalProject && (
        <div
          className="fixed inset-0 z-50 flex items-end justify-center bg-black/45 p-4 backdrop-blur-sm sm:items-center"
          role="dialog"
          aria-modal="true"
          aria-label={`Terminal for ${terminalProject.name}`}
        >
          <div className="ld-card w-full max-w-3xl space-y-3 p-4 shadow-2xl">
            <div className="flex items-center justify-between border-b border-[var(--ld-border)] pb-2">
              <div className="text-[13.5px] font-semibold text-slate-900 dark:text-zinc-100">
                Terminal — {terminalProject.name}
              </div>
              <button
                type="button"
                onClick={() => setTerminalProject(null)}
                className="ld-btn px-2.5 py-1 text-[11px]"
              >
                Close
              </button>
            </div>
            <ProjectTerminalPanel
              projectId={terminalProject.id}
              projectName={terminalProject.name}
              serverRunning={Boolean(homeProjectServers[terminalProject.id]?.running)}
              onRunArtisan={async (projectId, action) => {
                const res = await runProjectArtisan(projectId, action);
                setNotice(`artisan ${res.action} exited with code ${res.exit_code ?? "?"}.`);
              }}
              onOpenExternalPowerShell={(projectId) => {
                void openProjectTerminal(projectId).catch((e) => setError(formatError(e)));
              }}
            />
          </div>
        </div>
      )}

      {exitPromptServices && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/70 p-4 backdrop-blur-sm"
          role="dialog"
          aria-modal="true"
          aria-labelledby="exit-safety-title"
        >
          <div className="glass-card w-full max-w-md space-y-3 rounded-2xl border border-white/15 p-5 shadow-2xl">
            <h2 id="exit-safety-title" className="text-sm font-semibold text-white">
              Managed services are still running
            </h2>
            <p className="text-xs text-slate-300">
              Active services: <strong>{exitPromptServices.join(", ")}</strong>. Choose how to close
              LocalDev Studio safely. MySQL is never force-killed.
            </p>
            <div className="flex flex-wrap justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setExitPromptServices(null)}
                className="btn-glass rounded-xl px-3 py-1.5 text-xs text-slate-200 cursor-pointer"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => {
                  setExitPromptServices(null);
                  void quitAppWithMode("leave_running").catch((e) => setError(formatError(e)));
                }}
                className="rounded-xl border border-amber-400/35 bg-amber-500/15 px-3 py-1.5 text-xs font-medium text-amber-200 hover:bg-amber-500/25 cursor-pointer"
              >
                Leave Running & Quit
              </button>
              <button
                type="button"
                onClick={() => {
                  setLoading(true);
                  void quitAppWithMode("stop_all")
                    .then((rep) => {
                      if (rep && !rep.succeeded) {
                        setLastStackReport(rep);
                        setError(rep.message);
                        setExitPromptServices(null);
                      }
                    })
                    .catch((e) => {
                      setError(formatError(e));
                      setExitPromptServices(null);
                    })
                    .finally(() => setLoading(false));
                }}
                className="btn-gradient-primary rounded-xl px-3.5 py-1.5 text-xs font-semibold text-white cursor-pointer"
              >
                Stop All & Quit
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
