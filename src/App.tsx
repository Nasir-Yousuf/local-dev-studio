import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  Bell,
  Database,
  FileText,
  FolderGit2,
  Globe,
  Home,
  Moon,
  Package,
  RefreshCw,
  Search,
  Server,
  Settings as SettingsIcon,
  ShieldAlert,
  Sun,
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
  openDataRootFolder,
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
  retryBundledProvision,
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
import { CommandPalette, type CommandPaletteItem } from "./components/CommandPalette";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { ErrorExplainerButton } from "./components/ErrorExplainerButton";
import { PageBanner } from "./components/PageBanner";
import { checkRuntimeUpdates, getMailCatcherStatus, startMailCatcher, stopMailCatcher, type MailCatcherStatus, type RuntimeUpdateReport } from "./api/tools";
import { MailCatcherPanel } from "./features/mail/MailCatcherPanel";
import { DoctorView } from "./features/doctor/DoctorView";
import { DomainsPanel } from "./features/domains/DomainsPanel";
import { HomeDashboard } from "./features/home/HomeDashboard";
import { LogsView } from "./features/logs/LogsView";
import { SettingsView } from "./features/settings/SettingsView";
import { useNotifications } from "./hooks/useNotifications";
import { useOnboarding } from "./hooks/useOnboarding";
import { useStackStatus } from "./hooks/useStackStatus";
import { useTheme } from "./hooks/useTheme";
import { useTechnicalDetails } from "./hooks/useTechnicalDetails";
import { stripVerbatimPath } from "./utils/format";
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
  OnboardingWizard,
  type BundledStepProgress,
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
  PhpMyAdminStatus,
  PhpOverview,
  PortConflictReport,
  ProcessDiagnostics,
  ProcessSummary,
  RuntimeMetadata,
  VirtualHostDbRow,
} from "./types/ipc";

type NavSection =
  | "overview"
  | "projects"
  | "databases"
  | "processes"
  | "domains"
  | "runtimes"
  | "doctor"
  | "logs"
  | "settings";
type RuntimeTab = "quick" | "php" | "composer" | "apache" | "mysql" | "import";

interface PendingAction {
  title: string;
  description: string;
  confirmLabel: string;
  run: () => Promise<void>;
}

function formatError(err: unknown): string {
  if (typeof err === "object" && err !== null && "message" in err) {
    const apiErr = err as ApiError;
    return apiErr.remediation ? `${apiErr.message} ${apiErr.remediation}` : apiErr.message;
  }
  return String(err);
}

export default function App() {
  const bridgeAvailable = hasTauriBridge();
  const [section, setSection] = useState<NavSection>("overview");
  const [runtimeTab, setRuntimeTab] = useState<RuntimeTab>("quick");
  const mainScrollRef = useRef<HTMLDivElement | null>(null);
  const [globalQuery, setGlobalQuery] = useState("");
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [updateReport, setUpdateReport] = useState<RuntimeUpdateReport | null>(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [autoOpenCreateKey, setAutoOpenCreateKey] = useState(0);
  const [initialProjectId, setInitialProjectId] = useState<string | null>(null);
  const [terminalProject, setTerminalProject] = useState<{ id: string; name: string } | null>(null);
  const [phpMyAdminStatus, setPhpMyAdminStatus] = useState<PhpMyAdminStatus | null>(null);
  const [mailCatcherStatus, setMailCatcherStatus] = useState<MailCatcherStatus | null>(null);
  const [homeProjects, setHomeProjects] = useState<ProjectSummaryView[]>([]);
  const [homeProjectServers, setHomeProjectServers] = useState<Record<string, ProjectServerStatus>>({});
  const { showTechnicalDetails, setShowTechnicalDetails, toggleTechnicalDetails } =
    useTechnicalDetails();
  const [userName, setUserName] = useState<string>(() => {
    try {
      return localStorage.getItem("localdev.displayName") || "Developer";
    } catch {
      return "Developer";
    }
  });
  const { themeMode, setThemeMode, isDarkEffective } = useTheme();
  const {
    onboardingStatus,
    setOnboardingStatus,
    wizardOpen,
    setWizardOpen,
    wizardStep,
    wizardError,
    setWizardError,
    wizardBusy,
    setWizardBusy,
    openWizardAt,
  } = useOnboarding();
  const {
    stackStatus,
    setStackStatus,
    lastStackReport,
    setLastStackReport,
    apacheUp,
    mysqlUp,
  } = useStackStatus(bridgeAvailable);
  const {
    error,
    setError,
    notice,
    setNotice,
    bundledError,
    setBundledError,
    notifOpen,
    setNotifOpen,
    notifCount,
  } = useNotifications(Boolean(onboardingStatus?.data_root_missing));
  const [offers, setOffers] = useState<AvailableRuntimeOffer[]>([]);
  const [offersLoading, setOffersLoading] = useState(false);
  const [doctor, setDoctor] = useState<DoctorSnapshot | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [draftSettings, setDraftSettings] = useState<AppSettings | null>(null);
  const [logs, setLogs] = useState<LogTailResult | null>(null);
  const [processes, setProcesses] = useState<ProcessSummary[]>([]);
  const [selectedProcess, setSelectedProcess] = useState<ProcessDiagnostics | null>(null);
  const selectedProcessRef = useRef<ProcessDiagnostics | null>(null);
  useEffect(() => {
    selectedProcessRef.current = selectedProcess;
  }, [selectedProcess]);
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

  const [domains, setDomains] = useState<DomainStatusView[]>([]);
  const [hostsBackups, setHostsBackups] = useState<HostsBackupRow[]>([]);
  const [diffPreview, setDiffPreview] = useState<HostsDiffPreview | null>(null);
  const [diffMode, setDiffMode] = useState<"apply" | "remove" | null>(null);
  const [domainChecks, setDomainChecks] = useState<Record<string, DomainCheckResult>>({});
  const [exitPromptServices, setExitPromptServices] = useState<string[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [bundledProgress, setBundledProgress] = useState<BundledStepProgress[]>([]);
  const [pending, setPending] = useState<PendingAction | null>(null);
  const loadedSectionsRef = useRef<Set<NavSection>>(new Set());

  async function loadSectionData(target: NavSection, failedSections?: string[]) {
    if (!bridgeAvailable) return;
    const errs = failedSections ?? [];
    const pick = <T,>(res: PromiseSettledResult<T>, label: string): T | null => {
      if (res.status === "fulfilled") return res.value;
      errs.push(label);
      return null;
    };
    if (target === "runtimes" || target === "databases") {
      const res = await Promise.allSettled([
        getVendorGuides(),
        listRuntimes(),
        detectDownloads(),
        readComposerConfig(),
        inspectCaBundle(),
        listApacheVhosts(),
      ]);
      const guideList = pick(res[0], "Guides");
      const rtList = pick(res[1], "Runtimes");
      const dlList = pick(res[2], "Downloads");
      const compCfg = pick(res[3], "Composer Config");
      const caData = pick(res[4], "CA Bundle");
      const vhData = pick(res[5], "VirtualHosts");
      if (guideList) setGuides(guideList);
      if (rtList) setRuntimes(rtList);
      if (dlList) setDetectedArchives(dlList);
      if (compCfg) setComposerConfig(compCfg);
      if (caData) setCaBundle(caData);
      if (vhData) setVhosts(vhData);
    } else if (target === "domains") {
      const res = await Promise.allSettled([listDomains(), listHostsBackups(), listApacheVhosts()]);
      const domData = pick(res[0], "Domains");
      const hbakData = pick(res[1], "Hosts Backups");
      const vhData = pick(res[2], "VirtualHosts");
      if (domData) setDomains(domData);
      if (hbakData) setHostsBackups(hbakData);
      if (vhData) setVhosts(vhData);
    } else if (target === "logs") {
      const res = await Promise.allSettled([readAppLogTail(200)]);
      const logTail = pick(res[0], "Logs");
      if (logTail) setLogs(logTail);
    } else if (target === "processes") {
      const res = await Promise.allSettled([listProcesses()]);
      const procList = pick(res[0], "Processes");
      if (procList) {
        setProcesses(procList);
        const activeSelected = selectedProcessRef.current;
        if (activeSelected) {
          const refreshed = procList.some((proc) => proc.id === activeSelected.summary.id)
            ? await getProcessDiagnostics(activeSelected.summary.id).catch(() => null)
            : null;
          setSelectedProcess(refreshed);
        }
      }
    } else if (target === "overview") {
      const res = await Promise.allSettled([readAppLogTail(40)]);
      const logTail = pick(res[0], "Recent Activity");
      if (logTail) setLogs(logTail);
    }
    loadedSectionsRef.current.add(target);
  }

  async function refreshAll(targetSection?: NavSection) {
    if (!bridgeAvailable) return;
    setLoading(true);
    setError(null);
    const failedSections: string[] = [];
    const pick = <T,>(res: PromiseSettledResult<T>, label: string): T | null => {
      if (res.status === "fulfilled") return res.value;
      failedSections.push(label);
      return null;
    };
    try {
      const results = await Promise.allSettled([
        getDoctorSnapshot(),
        getSettings(),
        getStackStatus(),
        getOnboardingStatus(),
        listPhpInstallations(),
        listComposerInstallations(),
        listApacheInstallations(),
        listMysqlInstallations(),
        listProjects(),
        listProjectServers(),
        getPhpMyAdminStatus(),
        getMailCatcherStatus(),
      ]);

      const doc = pick(results[0], "Doctor");
      const cfg = pick(results[1], "Settings");
      const stkData = pick(results[2], "Stack");
      const onboardData = pick(results[3], "Onboarding");
      const phpData = pick(results[4], "PHP");
      const compData = pick(results[5], "Composer");
      const apData = pick(results[6], "Apache");
      const myData = pick(results[7], "MySQL");
      const projList = pick(results[8], "Projects");
      const projSrvList = pick(results[9], "Dev Servers");
      const pmaData = pick(results[10], "phpMyAdmin");
      const mailData = pick(results[11], "Mail Catcher");

      if (doc) setDoctor(doc);
      if (cfg) {
        setSettings(cfg);
        setDraftSettings(cfg);
      }
      if (stkData) setStackStatus(stkData);
      if (onboardData) {
        setOnboardingStatus(onboardData);
        if (onboardData.needs_onboarding) {
          openWizardAt(1);
        }
      }
      if (phpData) setPhpOverview(phpData);
      if (compData) setComposerOverview(compData);
      if (apData) setApacheOverview(apData);
      if (myData) setMysqlOverview(myData);
      if (pmaData) setPhpMyAdminStatus(pmaData);
      if (mailData) setMailCatcherStatus(mailData);
      if (projList) setHomeProjects(projList);
      if (projSrvList) {
        const srvMap: Record<string, ProjectServerStatus> = {};
        for (const s of projSrvList) srvMap[s.project_id] = s;
        setHomeProjectServers(srvMap);
      }

      await loadSectionData(targetSection ?? section, failedSections);

      if (failedSections.length > 0) {
        setError(`Partial refresh failed for: ${failedSections.join(", ")}. Healthy sections were updated.`);
      }
    } catch (e) {
      setError(formatError(e));
    } finally {
      setLoading(false);
    }
  }

  function handleCheckUpdates() {
    if (!ensureBridge()) return;
    setCheckingUpdates(true);
    void checkRuntimeUpdates()
      .then((rep) => {
        setUpdateReport(rep);
        const avail = rep.items.filter((i) => i.update_available).length;
        setNotice(
          avail > 0
            ? `${avail} runtime update(s) available (manual upgrade only).`
            : "Official feeds checked: installed runtimes are up to date.",
        );
      })
      .catch((e) => setError(formatError(e)))
      .finally(() => setCheckingUpdates(false));
  }

  // Reset the main content scroll position to top whenever switching pages or runtime tabs
  useEffect(() => {
    const el = mainScrollRef.current;
    if (!el) return;
    if (typeof el.scrollTo === "function") {
      el.scrollTo({ top: 0, behavior: "instant" });
    } else {
      el.scrollTop = 0;
    }
  }, [section, runtimeTab]);

  // Lazy-load section-specific IPC data when navigating between tabs
  useEffect(() => {
    if (!bridgeAvailable) return;
    if (loadedSectionsRef.current.has(section)) return;
    void loadSectionData(section);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [section, bridgeAvailable]);

  useEffect(() => {
    void refreshAll();
    if (!bridgeAvailable) return;
    let unlisten: (() => void) | undefined;
    let unlistenBundled: (() => void) | undefined;
    let unlistenBundledErr: (() => void) | undefined;
    let unlistenBundledProg: (() => void) | undefined;
    let unlistenTray: (() => void) | undefined;
    void listen<string[]>("localdev://exit-requested", (event) => {
      setExitPromptServices(Array.isArray(event.payload) ? event.payload : ["Managed services"]);
    }).then((fn) => {
      unlisten = fn;
    });
    void listen<string[]>("localdev://bundled-ready", (event) => {
      const items = Array.isArray(event.payload) ? event.payload : [];
      if (items.length > 0) {
        setBundledError(null);
        setNotice(`Ready to use! Auto-installed bundled runtimes: ${items.join(", ")}.`);
        void refreshAll();
      }
    }).then((fn) => {
      unlistenBundled = fn;
    });
    void listen<BundledStepProgress>("localdev://bundled-progress", (event) => {
      const ev = event.payload;
      if (!ev || typeof ev.step !== "number") return;
      setBundledProgress((prev) => {
        const next = prev.filter((p) => p.step !== ev.step);
        next.push(ev);
        return next.sort((a, b) => a.step - b.step);
      });
    }).then((fn) => {
      unlistenBundledProg = fn;
    });
    void listen<{ errors?: string[]; remediation?: string }>("localdev://bundled-error", (event) => {
      const errs = Array.isArray(event.payload?.errors) ? event.payload.errors : [];
      if (errs.length > 0) {
        setBundledError({
          errors: errs,
          remediation:
            event.payload?.remediation ||
            "Click Retry Setup to re-run bundled runtime provisioning.",
        });
      }
    }).then((fn) => {
      unlistenBundledErr = fn;
    });
    void listen<string>("localdev://tray-action", (event) => {
      if (event.payload === "start_all") {
        void startStackAll()
          .then((rep) => {
            setLastStackReport(rep);
            if (rep.succeeded) setNotice(rep.message);
            else setError(rep.message);
            return refreshAll();
          })
          .catch((e) => setError(formatError(e)));
      } else if (event.payload === "stop_all") {
        void stopStackAll()
          .then((rep) => {
            setLastStackReport(rep);
            if (rep.succeeded) setNotice(rep.message);
            else setError(rep.message);
            return refreshAll();
          })
          .catch((e) => setError(formatError(e)));
      }
    }).then((fn) => {
      unlistenTray = fn;
    });
    return () => {
      if (unlisten) unlisten();
      if (unlistenBundled) unlistenBundled();
      if (unlistenBundledProg) unlistenBundledProg();
      if (unlistenBundledErr) unlistenBundledErr();
      if (unlistenTray) unlistenTray();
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

  // F-08: Keyboard shortcut Ctrl+K toggles the global Command Palette
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // F-17: Gentle Downloads auto-detection polling while on guided import screens
  useEffect(() => {
    if (!bridgeAvailable) return;
    const onGuidedImportScreen =
      section === "databases" ||
      (section === "runtimes" &&
        (runtimeTab === "quick" ||
          runtimeTab === "mysql" ||
          runtimeTab === "apache" ||
          runtimeTab === "import"));
    if (!onGuidedImportScreen) return;
    let cancelled = false;
    const timer = window.setInterval(() => {
      void detectDownloads()
        .then((list) => {
          if (!cancelled) setDetectedArchives(list);
        })
        .catch(() => {});
    }, 4000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [bridgeAvailable, section, runtimeTab]);

  interface NavItemDef {
    id: NavSection;
    label: string;
    icon: React.ReactNode;
    badge?: number;
    onClick?: () => void;
  }
  const workspaceNavItems: NavItemDef[] = [
    { id: "overview", label: "Overview", icon: <Home className="h-[16px] w-[16px]" /> },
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
    { id: "domains", label: "Local Domains", icon: <Globe className="h-[16px] w-[16px]" /> },
  ];
  const systemNavItems: NavItemDef[] = [
    { id: "processes", label: "Services", icon: <Server className="h-[16px] w-[16px]" /> },
    { id: "runtimes", label: "Runtimes", icon: <Package className="h-[16px] w-[16px]" /> },
    { id: "doctor", label: "System Doctor", icon: <Activity className="h-[16px] w-[16px]" /> },
    { id: "logs", label: "Logs", icon: <FileText className="h-[16px] w-[16px]" /> },
    { id: "settings", label: "Settings", icon: <SettingsIcon className="h-[16px] w-[16px]" /> },
  ];
  const navItems: NavItemDef[] = [...workspaceNavItems, ...systemNavItems];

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


  const coreReady = bridgeAvailable
    ? Boolean(phpOverview?.managed.length) &&
      Boolean(composerOverview?.managed.length) &&
      !(onboardingStatus?.data_root_missing ?? false) &&
      !(doctor?.port_conflicts.some((c) => c.in_use) ?? false)
    : true;
  const fullStackReady = bridgeAvailable
    ? coreReady &&
      Boolean(apacheOverview?.managed.length) &&
      Boolean(mysqlOverview?.instances.some((i) => i.initialized))
    : false;
  const headerStatusLabel = fullStackReady
    ? "Full Stack Ready"
    : coreReady
      ? "Core Ready (SQLite/CLI)"
      : "Setup Needed";
  const headerStatusTone = fullStackReady
    ? { pill: "ld-pill-ready", dot: "bg-emerald-500" }
    : coreReady
      ? { pill: "ld-pill-core", dot: "bg-sky-500" }
      : { pill: "ld-pill-muted", dot: "bg-amber-500" };
  const pageTitleMap: Record<NavSection, string> = {
    overview: "Overview",
    projects: "Projects",
    databases: "Databases",
    processes: "Services",
    domains: "Local Domains",
    runtimes: "Runtimes",
    doctor: "System Doctor",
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
          onClick={() => setSection("overview")}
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

        {/* Primary Nav — grouped into Workspace & System */}
        <nav className="flex-1 space-y-3 overflow-y-auto" aria-label="Primary navigation">
          {(
            [
              { heading: "Workspace", items: workspaceNavItems },
              { heading: "System", items: systemNavItems },
            ] as const
          ).map((group) => (
            <div key={group.heading} className="space-y-0.5">
              <div className="px-2.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-zinc-500">
                {group.heading}
              </div>
              {group.items.map((item) => {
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
            </div>
          ))}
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
        {/* Top Header — responsive down to 900px window minWidth */}
        <header className="studio-header relative z-20 flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 lg:px-5">
          <div className="flex min-w-0 items-center gap-2">
            <h1 className="truncate text-[16px] font-semibold tracking-tight text-slate-900 dark:text-zinc-100 lg:text-[17px]">
              {pageTitleMap[section]}
            </h1>
            <span className={`shrink-0 ${headerStatusTone.pill}`}>
              <span className={`h-1.5 w-1.5 rounded-full ${headerStatusTone.dot}`} />
              {headerStatusLabel}
            </span>
          </div>

          <div className="flex min-w-0 flex-wrap items-center gap-1.5 lg:gap-2">
            {/* Search Input */}
            <div className="relative hidden w-40 sm:block md:w-48 lg:w-64">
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
              <span className="ld-kbd pointer-events-none absolute right-2 top-1/2 hidden -translate-y-1/2 lg:inline-flex">
                Ctrl+K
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
              className="ld-btn h-8 w-8 shrink-0 p-0"
            >
              {isDarkEffective ? (
                <Sun className="h-3.5 w-3.5 text-amber-400" />
              ) : (
                <Moon className="h-3.5 w-3.5 text-slate-600" />
              )}
            </button>

            <div className="relative shrink-0">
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
                    {bundledError && (
                      <div className="rounded border border-rose-400/30 bg-rose-500/10 p-2 text-rose-700 dark:text-rose-200">
                        Bundled runtime setup error ({bundledError.errors.length})
                      </div>
                    )}
                    {notice && (
                      <div className="rounded border border-emerald-400/30 bg-emerald-500/10 p-2 text-emerald-700 dark:text-emerald-200">
                        {notice}
                      </div>
                    )}
                    {!error && !bundledError && !notice && (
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
              className="ld-btn h-8 w-8 shrink-0 p-0"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            </button>

            <button
              type="button"
              aria-label="New Laravel Project"
              onClick={() => {
                setAutoOpenCreateKey((k) => k + 1);
                setSection("projects");
              }}
              className="ld-btn-primary h-8 shrink-0 whitespace-nowrap px-2.5 lg:px-3"
            >
              + New <span className="hidden xl:inline">Laravel </span>Project
            </button>
          </div>
        </header>

        <div
          ref={mainScrollRef}
          className="studio-content flex-1 space-y-4 overflow-y-auto px-5 py-4"
        >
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

          {bundledError && (
            <div
              role="alert"
              className="flex flex-wrap items-start justify-between gap-3 rounded-xl border border-red-500/35 bg-red-500/10 px-3.5 py-2.5 text-xs text-red-800 backdrop-blur-sm dark:border-red-400/30 dark:text-red-200"
            >
              <div className="min-w-0 flex-1 space-y-1">
                <div className="font-semibold">Bundled runtime setup encountered error(s)</div>
                <ul className="list-disc pl-4 text-[11px]">
                  {bundledError.errors.map((e, i) => (
                    <li key={`${i}-${e.slice(0, 16)}`}>{e}</li>
                  ))}
                </ul>
                <p className="text-[11px] opacity-90">{bundledError.remediation}</p>
              </div>
              <div className="flex shrink-0 items-center gap-2">
                <button
                  type="button"
                  disabled={loading}
                  onClick={() => {
                    setLoading(true);
                    setError(null);
                    void retryBundledProvision()
                      .then((rep) => {
                        if (rep.errors.length === 0) {
                          setBundledError(null);
                          setNotice(
                            rep.provisioned.length > 0
                              ? `Setup recovered: installed ${rep.provisioned.join(", ")}.`
                              : "All bundled runtimes are already installed.",
                          );
                        } else {
                          setBundledError({
                            errors: rep.errors,
                            remediation:
                              "Check permissions and disk space, or install via Runtimes → Quick Setup.",
                          });
                        }
                        return refreshAll();
                      })
                      .catch((e) => setError(formatError(e)))
                      .finally(() => setLoading(false));
                  }}
                  className="rounded bg-red-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-red-800 disabled:opacity-50 cursor-pointer"
                >
                  Retry Setup
                </button>
                <button
                  type="button"
                  onClick={() => setBundledError(null)}
                  className="text-[11px] font-medium text-red-700 hover:underline dark:text-red-300 cursor-pointer"
                >
                  Dismiss
                </button>
              </div>
            </div>
          )}

          {error && (
            <div className="flex flex-wrap items-start justify-between gap-3 rounded-xl border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-xs text-red-700 backdrop-blur-sm dark:border-red-400/30 dark:text-red-200">
              <div className="min-w-0 flex-1 space-y-1.5">
                <div>{error}</div>
                <ErrorExplainerButton
                  errorText={error}
                  onNavigate={(target) => {
                    if (
                      target === "overview" ||
                      target === "projects" ||
                      target === "databases" ||
                      target === "processes" ||
                      target === "domains" ||
                      target === "runtimes" ||
                      target === "doctor" ||
                      target === "logs" ||
                      target === "settings"
                    ) {
                      setSection(target);
                    }
                  }}
                />
              </div>
              <button
                type="button"
                onClick={() => setError(null)}
                className="text-[11px] font-medium text-red-600 hover:underline dark:text-red-300 cursor-pointer"
              >
                Dismiss
              </button>
            </div>
          )}

          {updateReport && updateReport.items.some((i) => i.update_available) && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-sky-500/30 bg-sky-500/10 px-3.5 py-2 text-xs text-sky-900 dark:text-sky-200">
              <span>
                <strong>Update available</strong> (never auto-installed):{" "}
                {updateReport.items
                  .filter((i) => i.update_available)
                  .map((i) => `${i.kind.toUpperCase()} ${i.installed_version} → ${i.latest_version}`)
                  .join(" · ")}
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => {
                    setRuntimeTab("quick");
                    setSection("runtimes");
                  }}
                  className="ld-btn px-2 py-0.5 text-[11px]"
                >
                  Open Runtimes
                </button>
                <button
                  type="button"
                  onClick={() => setUpdateReport(null)}
                  className="text-[11px] hover:underline cursor-pointer"
                >
                  Dismiss
                </button>
              </div>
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

          {section === "doctor" && (
            <PageBanner
              icon={<Activity className="h-5 w-5" />}
              iconGradient="from-emerald-500 to-teal-600"
              title="System Doctor"
              subtitle="Live Windows prerequisites, port checks, and storage health."
              badge={doctor ? (doctor.is_loopback_bind ? "Loopback Safe" : "Check Bindings") : "Diagnostics"}
              actions={
                <button
                  type="button"
                  aria-pressed={showTechnicalDetails}
                  onClick={toggleTechnicalDetails}
                  className="ld-btn px-2.5 py-1 text-[11px]"
                >
                  {showTechnicalDetails ? "Simple Mode" : "Technical Details"}
                </button>
              }
            />
          )}
          {section === "databases" && (
            <PageBanner
              icon={<Database className="h-5 w-5" />}
              iconGradient="from-cyan-500 to-blue-600"
              title="Databases"
              subtitle="Manage MySQL 8.4 LTS instances, databases, scoped users, verified backups, and server logs."
              badge="MySQL 8.4 LTS"
              actions={
                <button
                  type="button"
                  aria-pressed={showTechnicalDetails}
                  onClick={toggleTechnicalDetails}
                  className="ld-btn px-2.5 py-1 text-[11px]"
                >
                  {showTechnicalDetails ? "Simple Mode" : "Technical Details"}
                </button>
              }
            />
          )}
          {section === "runtimes" && (
            <PageBanner
              icon={<Package className="h-5 w-5" />}
              iconGradient="from-violet-500 to-fuchsia-600"
              title="Runtime Manager"
              subtitle="One-click Quick Setup, isolated PHP, Composer, Apache, MySQL runtimes, and verified archive imports."
              badge="Isolated Stack"
              actions={
                <button
                  type="button"
                  aria-pressed={showTechnicalDetails}
                  onClick={toggleTechnicalDetails}
                  className="ld-btn px-2.5 py-1 text-[11px]"
                >
                  {showTechnicalDetails ? "Simple Mode" : "Technical Details"}
                </button>
              }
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

          {section === "overview" && (
            <HomeDashboard
              bridgeAvailable={bridgeAvailable}
              doctor={doctor}
              onboardingStatus={onboardingStatus}
              phpOverview={phpOverview}
              composerOverview={composerOverview}
              mysqlOverview={mysqlOverview}
              apacheOverview={apacheOverview}
              stackStatus={stackStatus}
              mailCatcherStatus={mailCatcherStatus}
              logs={logs}
              projects={homeProjects}
              projectServers={homeProjectServers}
              dataRoot={stripVerbatimPath(settings?.data_root ?? "C:\\LocalDev")}
              showTechnicalDetails={showTechnicalDetails}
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
              onOpenDoctor={() => setSection("doctor")}
              onOpenMailCatcher={() => setSection("processes")}
              onStartAll={() => {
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
              onStopAll={() => {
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
              onOpenPhpMyAdmin={() => {
                if (!bridgeAvailable) {
                  setRuntimeTab("mysql");
                  setSection("databases");
                  return;
                }
                setLoading(true);
                setError(null);
                void openPhpMyAdminInChrome()
                  .then((st) => {
                    setPhpMyAdminStatus(st);
                    setNotice(st.url ? `phpMyAdmin opened at ${st.url}.` : "phpMyAdmin launched.");
                  })
                  .catch(() => {
                    setRuntimeTab("mysql");
                    setSection("databases");
                  })
                  .finally(() => setLoading(false));
              }}
              onOpenDataRoot={() => {
                void openDataRootFolder().catch((e) => setError(formatError(e)));
              }}
              onRequestPortChange={requestPortChange}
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
              onToggleMailCatcher={(start) => {
                setLoading(true);
                setError(null);
                void (start ? startMailCatcher(1025) : stopMailCatcher())
                  .then((st) => {
                    setMailCatcherStatus(st);
                    setNotice(start ? `Mail Catcher listening on :${st.port}.` : "Mail Catcher stopped.");
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onEditorError={(msg) => {
                setNotice(null);
                setError(msg);
              }}
              onEditorOpened={(editorName) => {
                setError(null);
                setNotice(`Opened project in ${editorName}.`);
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
                  onClick={() => openWizardAt(2)}
                  className="rounded bg-red-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-red-800"
                >
                  Locate / Choose Data Root
                </button>
              </div>
            </div>
          )}

          {section === "doctor" && (
            <DoctorView
              bridgeAvailable={bridgeAvailable}
              loading={loading}
              doctor={doctor}
              onboardingStatus={onboardingStatus}
              stackStatus={stackStatus}
              lastStackReport={lastStackReport}
              showTechnicalDetails={showTechnicalDetails}
              onManageRuntimes={() => setSection("runtimes")}
              onOpenWizard={() => openWizardAt(1)}
              onStartAll={() => {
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
              onStopAll={() => {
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
              onRequestPortChange={requestPortChange}
              onOpenOfficialUrl={requestOpenUrl}
            />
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
              onAutoOpenHandled={() => setAutoOpenCreateKey(0)}
              onProjectsChanged={(list, srvMap) => {
                setHomeProjects(list);
                setHomeProjectServers(srvMap);
              }}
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
                <button
                  type="button"
                  disabled={!bridgeAvailable || checkingUpdates}
                  onClick={handleCheckUpdates}
                  title="Check official feeds for patch updates (read-only)"
                  className="ld-btn ml-auto h-7 px-2.5 text-[11px]"
                >
                  {checkingUpdates ? "Checking…" : "Check Updates"}
                </button>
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
                showTechnicalDetails={showTechnicalDetails}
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
                onApplyPreset={(runtimeId, preset) => {
                  setLoading(true);
                  setError(null);
                  void updateManagedPhpIni(runtimeId, preset.directives, [])
                    .then(() => {
                      setNotice(`Applied '${preset.label}' preset to ${runtimeId} (backup saved).`);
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
            <div className="space-y-4">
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
              <MailCatcherPanel />
            </div>
          )}

          {section === "logs" && (
            <LogsView
              logs={logs}
              apacheLogs={apacheLogs}
              mysqlLogs={mysqlLogs}
              onNavigate={(target) => {
                if (
                  target === "overview" ||
                  target === "projects" ||
                  target === "databases" ||
                  target === "processes" ||
                  target === "domains" ||
                  target === "runtimes" ||
                  target === "doctor" ||
                  target === "logs" ||
                  target === "settings"
                ) {
                  setSection(target);
                }
              }}
            />
          )}

          {section === "settings" && (
            <SettingsView
              themeMode={themeMode}
              onChangeTheme={setThemeMode}
              userName={userName}
              onChangeUserName={setUserName}
              draftSettings={draftSettings}
              onChangeDraft={setDraftSettings}
              onSaveSettings={(e) => void handleSaveSettings(e)}
              bridgeAvailable={bridgeAvailable}
              checkingUpdates={checkingUpdates}
              onCheckUpdates={handleCheckUpdates}
              showTechnicalDetails={showTechnicalDetails}
              onChangeShowTechnicalDetails={setShowTechnicalDetails}
            />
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
          bundledProgress={bundledProgress}
          bundledError={bundledError}
          onRetryBundled={() => {
            setBundledProgress([]);
            setWizardBusy(true);
            void retryBundledProvision()
              .then((rep) => {
                if (rep.errors.length === 0) {
                  setBundledError(null);
                  setNotice("Bundled runtimes verified.");
                }
                return refreshAll();
              })
              .catch((e) => setWizardError(formatError(e)))
              .finally(() => setWizardBusy(false));
          }}
          onCreateFirstSqliteProject={() => {
            setWizardOpen(false);
            setAutoOpenCreateKey((k) => k + 1);
            setSection("projects");
          }}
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

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        items={(() => {
          const list: CommandPaletteItem[] = [
            ...navItems.map((n) => ({
              id: `nav-${n.id}`,
              label: n.label,
              group: "Page",
              run: () => (n.onClick ? n.onClick() : setSection(n.id)),
            })),
            ...homeProjects.map((p) => ({
              id: `proj-${p.id}`,
              label: `Project: ${p.name}`,
              group: "Project",
              hint: p.domain ?? "SQLite/Local",
              run: () => {
                setInitialProjectId(p.id);
                setSection("projects");
              },
            })),
            {
              id: "act-start-all",
              label: "Start Stack (MySQL → Apache)",
              group: "Action",
              run: () => {
                if (!ensureBridge()) return;
                void startStackAll()
                  .then((rep) => {
                    setLastStackReport(rep);
                    if (rep.succeeded) setNotice(rep.message);
                    else setError(rep.message);
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)));
              },
            },
            {
              id: "act-stop-all",
              label: "Stop Stack Gracefully",
              group: "Action",
              run: () => {
                if (!ensureBridge()) return;
                void stopStackAll()
                  .then((rep) => {
                    setLastStackReport(rep);
                    if (rep.succeeded) setNotice(rep.message);
                    else setError(rep.message);
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)));
              },
            },
            {
              id: "act-pma",
              label: "Open phpMyAdmin in Chrome",
              group: "Action",
              run: () => {
                if (!ensureBridge()) return;
                void openPhpMyAdminInChrome()
                  .then((st) => {
                    setPhpMyAdminStatus(st);
                    setNotice(st.url ? `phpMyAdmin opened at ${st.url}.` : "phpMyAdmin launched.");
                  })
                  .catch((e) => setError(formatError(e)));
              },
            },
            {
              id: "act-doctor",
              label: "Run System Doctor Checks",
              group: "Action",
              run: () => {
                setSection("doctor");
                void refreshAll("doctor");
              },
            },
            {
              id: "act-check-updates",
              label: "Check for Runtime Updates (Read-Only)",
              group: "Action",
              run: () => {
                if (!ensureBridge()) return;
                setCheckingUpdates(true);
                void checkRuntimeUpdates()
                  .then((rep) => {
                    setUpdateReport(rep);
                    const avail = rep.items.filter((i) => i.update_available).length;
                    setNotice(
                      avail > 0
                        ? `${avail} runtime update(s) available (manual upgrade only).`
                        : "Checked official feeds: no newer patch versions needed.",
                    );
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setCheckingUpdates(false));
              },
            },
          ];
          return list;
        })()}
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
