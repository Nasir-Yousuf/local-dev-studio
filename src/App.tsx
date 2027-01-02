import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  Database,
  FileText,
  FolderGit2,
  Globe,
  Home,
  Moon,
  Package,
  PanelLeftClose,
  PanelLeftOpen,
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
  getMysqlRootPassword,
  getNginxLogs,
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
  listNginxInstallations,
  listPhpInstallations,
  listProcesses,
  listRuntimes,
  openApprovedExternalUrl,
  openPhpMyAdminInChrome,
  openProjectsRootFolder,
  openSystemTerminal,
  previewHostsBackupRestore,
  previewHostsDiff,
  quickSetupMysql,
  quitAppWithMode,
  readAppLogTail,
  readComposerConfig,
  recoverInterruptedImports,
  reloadApache,
  reloadNginx,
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
  startNginx,
  startProcess,
  startStackAll,
  stopApache,
  stopMysql,
  stopNginx,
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
  validateNginxConfig,
  validateRuntime,
  wireCaBundle,
} from "./api/client";
import { LocalDevLogoMark } from "./components/BrandIcons";

const niydSidebarLogoModules = import.meta.glob<string>("./assets/niyd-logo.png", {
  eager: true,
  import: "default",
});
const OPTIONAL_NIYD_SIDEBAR_LOGO = Object.values(niydSidebarLogoModules)[0] ?? null;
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
import { formatError, stripVerbatimPath } from "./utils/format";
import { ProjectTerminalPanel } from "./features/projects/ProjectTerminalPanel";
import {
  listProjectServers,
  listProjects,
  openProjectInBrowser,
  openProjectTerminal,
  runProjectArtisan,
  startProjectServer,
  stopProjectServer,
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
import { NginxManagerSection } from "./features/runtimes/NginxManagerSection";
import { PhpManagerSection } from "./features/runtimes/PhpManagerSection";
import { QuickSetupSection } from "./features/runtimes/QuickSetupSection";
import { RuntimeManagerPanel } from "./features/runtimes/RuntimeManagerPanel";
import type {
  ApacheDiagnostics,
  ApacheLogResult,
  ApacheOverview,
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
  NginxInstallation,
  NginxLogResult,
  NginxValidationReport,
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
type RuntimeTab = "quick" | "php" | "composer" | "nginx" | "apache" | "mysql" | "import";

interface PendingAction {
  title: string;
  description: string;
  confirmLabel: string;
  run: () => Promise<void>;
}

export default function App() {
  const bridgeAvailable = hasTauriBridge();
  const [section, setSection] = useState<NavSection>("overview");
  const [runtimeTab, setRuntimeTab] = useState<RuntimeTab>("quick");
  const mainScrollRef = useRef<HTMLDivElement | null>(null);
  const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(() => {
    try {
      return localStorage.getItem("localdev.sidebarCollapsed") === "true";
    } catch {
      return false;
    }
  });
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
  const [selectedOverviewProjectId, setSelectedOverviewProjectId] = useState<string | null>(() => {
    try {
      return localStorage.getItem("localdev.selectedOverviewProjectId");
    } catch {
      return null;
    }
  });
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
    nginxUp,
    apacheUp,
    mysqlUp,
  } = useStackStatus(bridgeAvailable);
  const {
    error,
    setError,
    notice,
    setNotice,
    noticeAction,
    bundledError,
    setBundledError,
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
  const [nginxInstallations, setNginxInstallations] = useState<NginxInstallation[]>([]);
  const [nginxValidation, setNginxValidation] = useState<NginxValidationReport | null>(null);
  const [nginxLogs, setNginxLogs] = useState<NginxLogResult | null>(null);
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
  const smartStartAllRef = useRef<() => void>(() => {});
  const smartStopAllRef = useRef<() => void>(() => {});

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
        listNginxInstallations(),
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
      const nginxData = pick(results[12], "Nginx");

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
      if (nginxData) setNginxInstallations(nginxData);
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
        smartStartAllRef.current();
      } else if (event.payload === "stop_all") {
        smartStopAllRef.current();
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
    const isApache = conflict.service === "apache";
    const isNginx = conflict.service === "nginx" || conflict.service === "web";
    const serviceLabel = isApache ? "Apache" : isNginx ? "Nginx" : "MySQL";
    setPending({
      title: `Switch ${serviceLabel} port to ${nextPort}?`,
      description: `Port ${conflict.configured_port} is currently in use by an external process. LocalDev Studio will NOT stop or modify that process. Confirm to save port ${nextPort} for ${serviceLabel}.`,
      confirmLabel: `Use port ${nextPort}`,
      run: async () => {
        const next: AppSettings = isApache
          ? { ...settings, apache_port: nextPort }
          : isNginx
            ? { ...settings, nginx_port: nextPort }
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

  function toggleSidebar() {
    setSidebarCollapsed((prev) => {
      const next = !prev;
      try {
        localStorage.setItem("localdev.sidebarCollapsed", next ? "true" : "false");
      } catch {
        /* ignore storage errors */
      }
      return next;
    });
  }

  function selectOverviewProject(projectId: string) {
    setSelectedOverviewProjectId(projectId);
    try {
      localStorage.setItem("localdev.selectedOverviewProjectId", projectId);
    } catch {
      /* ignore storage errors */
    }
  }

  function resolveActiveOverviewProject(): ProjectSummaryView | null {
    if (homeProjects.length === 0) return null;
    if (selectedOverviewProjectId) {
      const matched = homeProjects.find((p) => p.id === selectedOverviewProjectId);
      if (matched) return matched;
    }
    const sorted = [...homeProjects].sort((a, b) =>
      (b.updated_at || "").localeCompare(a.updated_at || ""),
    );
    return sorted[0] ?? homeProjects[0] ?? null;
  }

  const activeOverviewProject = resolveActiveOverviewProject();

  function handleSmartStartAll() {
    if (!ensureBridge()) return;
    const hasNginx = nginxInstallations.length > 0;
    const hasApache = Boolean(apacheOverview?.managed.length);
    const mysqlInst = mysqlOverview?.instances.find((i) => i.initialized);
    const hasMysql = Boolean(mysqlInst);
    const targetProj =
      !hasNginx &&
      !nginxUp &&
      activeOverviewProject &&
      !homeProjectServers[activeOverviewProject.id]?.running &&
      activeOverviewProject.php_runtime_id
        ? activeOverviewProject
        : null;
    setLoading(true);
    setError(null);
    setNotice(null);

    void (async () => {
      try {
        const started: string[] = [];
        const errors: string[] = [];

        if (hasNginx) {
          if (mysqlInst && !mysqlUp) {
            try {
              await startMysql(mysqlInst.id);
              started.push(`MySQL (${mysqlInst.id})`);
            } catch (e) {
              errors.push(`MySQL: ${formatError(e)}`);
            }
          }
          if (!nginxUp) {
            try {
              await startNginx();
              started.push("Nginx");
            } catch (e) {
              errors.push(`Nginx: ${formatError(e)}`);
            }
          }
        } else if (hasApache && hasMysql) {
          const rep = await startStackAll();
          setLastStackReport(rep);
          if (rep.succeeded) started.push("MySQL & Apache");
          else errors.push(rep.message);
        } else {
          if (mysqlInst && !mysqlUp) {
            try {
              await startMysql(mysqlInst.id);
              started.push(`MySQL (${mysqlInst.id})`);
            } catch (e) {
              errors.push(`MySQL: ${formatError(e)}`);
            }
          }
          if (hasApache && !apacheUp) {
            try {
              await startApache();
              started.push("Apache");
            } catch (e) {
              errors.push(`Apache: ${formatError(e)}`);
            }
          }
        }

        if (!mailCatcherStatus?.running) {
          try {
            const mc = await startMailCatcher(1025);
            setMailCatcherStatus(mc);
            started.push(
              mc.auto_shifted_from && mc.auto_shifted_from !== mc.port
                ? `Mail Catcher (:${mc.port} auto)`
                : `Mail Catcher (:${mc.port})`,
            );
          } catch (e) {
            errors.push(`Mail Catcher: ${formatError(e)}`);
          }
        }

        if (targetProj) {
          try {
            const srv = await startProjectServer(targetProj.id);
            started.push(
              srv.url ? `${targetProj.name} (${srv.url})` : targetProj.name,
            );
          } catch (e) {
            errors.push(`${targetProj.name}: ${formatError(e)}`);
          }
        }

        if (started.length > 0) {
          setNotice(`Started ${started.join(", ")}.`);
        } else if (errors.length === 0) {
          if (
            hasNginx ||
            hasApache ||
            hasMysql ||
            mailCatcherStatus?.running ||
            Object.values(homeProjectServers).some((s) => s.running)
          ) {
            setNotice("All configured services are already running.");
          } else {
            setNotice(
              "Nothing configured to start yet. Create a Laravel project or set up Nginx/MySQL in Runtimes.",
            );
          }
        }
        if (errors.length > 0) {
          setError(errors.join(" • "));
        }
      } finally {
        await refreshAll();
        setLoading(false);
      }
    })();
  }

  function handleSmartStopAll() {
    if (!ensureBridge()) return;
    setLoading(true);
    setError(null);
    setNotice(null);

    void (async () => {
      try {
        const stopped: string[] = [];
        const errors: string[] = [];
        if (nginxUp) {
          try {
            await stopNginx();
            stopped.push("Nginx");
          } catch (e) {
            errors.push(`Nginx: ${formatError(e)}`);
          }
        }
        if (apacheUp && mysqlUp) {
          const rep = await stopStackAll();
          setLastStackReport(rep);
          if (rep.succeeded) stopped.push("Apache & MySQL");
          else errors.push(rep.message);
        } else {
          if (apacheUp) {
            try {
              await stopApache();
              stopped.push("Apache");
            } catch (e) {
              errors.push(`Apache: ${formatError(e)}`);
            }
          }
          if (mysqlUp) {
            const inst = mysqlOverview?.instances.find((i) => i.initialized);
            if (inst) {
              try {
                await stopMysql(inst.id);
                stopped.push(`MySQL (${inst.id})`);
              } catch (e) {
                errors.push(`MySQL: ${formatError(e)}`);
              }
            }
          }
        }
        if (mailCatcherStatus?.running) {
          try {
            const st = await stopMailCatcher();
            setMailCatcherStatus(st);
            stopped.push("Mail Catcher");
          } catch (e) {
            errors.push(`Mail Catcher: ${formatError(e)}`);
          }
        }
        for (const srv of Object.values(homeProjectServers)) {
          if (srv.running) {
            try {
              await stopProjectServer(srv.project_id);
              stopped.push(
                homeProjects.find((p) => p.id === srv.project_id)?.name ?? srv.project_id,
              );
            } catch (e) {
              errors.push(`${srv.project_id}: ${formatError(e)}`);
            }
          }
        }
        if (stopped.length > 0) setNotice(`Stopped ${stopped.join(", ")}.`);
        if (errors.length > 0) setError(errors.join(" • "));
      } finally {
        await refreshAll();
        setLoading(false);
      }
    })();
  }

  useEffect(() => {
    smartStartAllRef.current = handleSmartStartAll;
    smartStopAllRef.current = handleSmartStopAll;
  });

  function handleOpenWeb() {
    if (activeOverviewProject) {
      const activeSrv = homeProjectServers[activeOverviewProject.id];
      if (activeSrv?.running && activeSrv.url) {
        void openProjectInBrowser(activeSrv.url).catch((e) => setError(formatError(e)));
        return;
      }
      if (
        activeOverviewProject.vhost_enabled &&
        activeOverviewProject.effective_url &&
        (nginxUp || apacheUp)
      ) {
        void openProjectInBrowser(activeOverviewProject.effective_url).catch((e) =>
          setError(formatError(e)),
        );
        return;
      }
      if (bridgeAvailable && activeOverviewProject.php_runtime_id) {
        setLoading(true);
        setError(null);
        void startProjectServer(activeOverviewProject.id)
          .then(async (srv) => {
            if (srv.url) {
              await openProjectInBrowser(srv.url);
              setNotice(`Opened ${activeOverviewProject.name} (${srv.url}).`);
            }
            await refreshAll();
          })
          .catch((e) => setError(formatError(e)))
          .finally(() => setLoading(false));
        return;
      }
    }
    const runningServer = Object.values(homeProjectServers).find((s) => s.running && s.url);
    if (runningServer?.url) {
      void openProjectInBrowser(runningServer.url).catch((e) => setError(formatError(e)));
      return;
    }
    if (apacheUp && bridgeAvailable) {
      const port = stackStatus?.apache_port ?? settings?.apache_port ?? 80;
      const url = port === 80 ? "http://127.0.0.1/" : `http://127.0.0.1:${port}/`;
      void openProjectInBrowser(url).catch((e) => setError(formatError(e)));
      return;
    }
    setSection("projects");
  }

  function handleOneClickPhpMyAdmin() {
    if (!bridgeAvailable) {
      setRuntimeTab("mysql");
      setSection("databases");
      return;
    }
    const inst = mysqlOverview?.instances.find((i) => i.initialized);
    if (!inst || !phpMyAdminStatus?.installed) {
      setRuntimeTab("mysql");
      setSection("databases");
      return;
    }
    setLoading(true);
    setError(null);
    void (async () => {
      try {
        if (!mysqlUp) {
          await startMysql(inst.id);
        }
        const st = await openPhpMyAdminInChrome();
        setPhpMyAdminStatus(st);
        const targetInstanceId = inst.id;
        setNotice("Opened phpMyAdmin (user: root)", {
          label: "Copy root password",
          onClick: async () => {
            try {
              const secret = await getMysqlRootPassword(targetInstanceId);
              await navigator.clipboard?.writeText(secret);
              setNotice("Root password copied to clipboard (never logged or shown).");
            } catch (copyErr) {
              setError(formatError(copyErr));
            }
          },
        });
      } catch (err) {
        setError(formatError(err));
      } finally {
        await refreshAll();
        setLoading(false);
      }
    })();
  }

  interface NavItemDef {
    id: NavSection;
    label: string;
    icon: React.ReactNode;
    badge?: number;
    onClick?: () => void;
  }
  const workspaceNavItems: NavItemDef[] = [
    { id: "overview", label: "Overview", icon: <Home className="h-[15px] w-[15px]" /> },
    {
      id: "projects",
      label: "Projects",
      icon: <FolderGit2 className="h-[15px] w-[15px]" />,
      badge: bridgeAvailable ? homeProjects.length : 3,
    },
    {
      id: "databases",
      label: "Databases",
      icon: <Database className="h-[15px] w-[15px]" />,
      onClick: () => {
        setRuntimeTab("mysql");
        setSection("databases");
      },
    },
    { id: "domains", label: "Domains", icon: <Globe className="h-[15px] w-[15px]" /> },
  ];
  const systemNavItems: NavItemDef[] = [
    { id: "runtimes", label: "Runtimes", icon: <Package className="h-[15px] w-[15px]" /> },
    { id: "processes", label: "Services", icon: <Server className="h-[15px] w-[15px]" /> },
    { id: "doctor", label: "Doctor", icon: <Activity className="h-[15px] w-[15px]" /> },
    { id: "logs", label: "Logs", icon: <FileText className="h-[15px] w-[15px]" /> },
    { id: "settings", label: "Settings", icon: <SettingsIcon className="h-[15px] w-[15px]" /> },
  ];
  const navItems: NavItemDef[] = [...workspaceNavItems, ...systemNavItems];

  const phpShortVersion = bridgeAvailable
    ? phpOverview?.managed[0]?.info.version ?? phpOverview?.external[0]?.info.version ?? "PHP"
    : "8.4.29";
  const cleanRoot = stripVerbatimPath(settings?.data_root ?? "C:\\LocalDev");

  const hasManagedApache = Boolean(apacheOverview?.managed.length);
  const hasManagedNginx = nginxInstallations.length > 0;
  const hasInitializedMysql = Boolean(mysqlOverview?.instances.some((i) => i.initialized));
  const hasRelevantPortConflict =
    doctor?.port_conflicts.some(
      (c) =>
        c.in_use &&
        !(c.service === "apache" && !hasManagedApache) &&
        !(c.service === "nginx" && !hasManagedNginx) &&
        !(c.service === "web" && !hasManagedApache && !hasManagedNginx) &&
        !(c.service === "mysql" && !hasInitializedMysql),
    ) ?? false;
  const coreReady = bridgeAvailable
    ? Boolean(phpOverview?.managed.length) &&
      Boolean(composerOverview?.managed.length) &&
      !(onboardingStatus?.data_root_missing ?? false) &&
      !hasRelevantPortConflict
    : true;
  const fullStackReady = bridgeAvailable
    ? coreReady && hasManagedApache && hasInitializedMysql
    : false;
  const statusDotClass = fullStackReady || coreReady ? "bg-emerald-500" : "bg-amber-500";
  const statusDotTitle = fullStackReady
    ? "Full Stack Ready"
    : coreReady
      ? "Core Ready"
      : "Setup Needed";
  const pageTitleMap: Record<NavSection, string> = {
    overview: "Overview",
    projects: "Projects",
    databases: "Databases",
    processes: "Services",
    domains: "Domains",
    runtimes: "Runtimes",
    doctor: "Doctor",
    logs: "Logs",
    settings: "Settings",
  };

  return (
    <div className="studio-backdrop flex h-screen overflow-hidden">
      {/* Slim, collapsible Laragon-minimal sidebar */}
      <aside
        className={`studio-sidebar flex shrink-0 flex-col pb-3 pt-3.5 transition-[width] duration-150 ${
          sidebarCollapsed ? "w-[56px] px-1.5" : "w-[196px] px-2.5"
        }`}
      >
        {/* Brand + Collapse Toggle */}
        <div
          className={`mb-4 flex items-center ${
            sidebarCollapsed ? "flex-col gap-2" : "justify-between px-1.5"
          }`}
        >
          <button
            type="button"
            onClick={() => setSection("overview")}
            title="LocalDev Studio"
            className="flex min-w-0 items-center gap-2 text-left cursor-pointer"
          >
            <LocalDevLogoMark className="h-6 w-6 shrink-0" />
            {!sidebarCollapsed && (
              <span className="truncate text-[13.5px] font-semibold tracking-tight text-[var(--ld-text)]">
                LocalDev Studio
              </span>
            )}
          </button>
          <button
            type="button"
            onClick={toggleSidebar}
            aria-label={sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar"}
            title={sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar"}
            className="rounded-md p-1 text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)] hover:text-[var(--ld-text)] cursor-pointer"
          >
            {sidebarCollapsed ? (
              <PanelLeftOpen className="h-4 w-4" />
            ) : (
              <PanelLeftClose className="h-4 w-4" />
            )}
          </button>
        </div>

        {/* Minimal Primary Navigation */}
        <nav className="flex-1 space-y-2 overflow-y-auto" aria-label="Primary navigation">
          <div className="space-y-0.5">
            {workspaceNavItems.map((item) => {
              const active = section === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  title={sidebarCollapsed ? item.label : undefined}
                  aria-label={sidebarCollapsed ? item.label : undefined}
                  onClick={() => (item.onClick ? item.onClick() : setSection(item.id))}
                  className={`flex w-full items-center rounded-md py-1.5 text-[12.5px] transition cursor-pointer ${
                    sidebarCollapsed ? "justify-center px-0" : "justify-between gap-2 px-2.5 text-left"
                  } ${
                    active
                      ? "nav-pill-active"
                      : "text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)] hover:text-[var(--ld-text)]"
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-2.5">
                    <span
                      className={
                        active ? "text-[var(--ld-text-active-nav)]" : "opacity-75"
                      }
                    >
                      {item.icon}
                    </span>
                    {!sidebarCollapsed && <span className="truncate">{item.label}</span>}
                  </span>
                  {!sidebarCollapsed && typeof item.badge === "number" && (
                    <span className="rounded-full bg-slate-200/70 px-1.5 py-0.5 text-[10px] font-medium tabular-nums text-[var(--ld-text-secondary)] dark:bg-white/10">
                      {item.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </div>

          <div className="mx-2 border-t border-[var(--ld-border)]" />

          <div className="space-y-0.5">
            {systemNavItems.map((item) => {
              const active = section === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  title={sidebarCollapsed ? item.label : undefined}
                  aria-label={sidebarCollapsed ? item.label : undefined}
                  onClick={() => (item.onClick ? item.onClick() : setSection(item.id))}
                  className={`flex w-full items-center rounded-md py-1.5 text-[12.5px] transition cursor-pointer ${
                    sidebarCollapsed ? "justify-center px-0" : "justify-between gap-2 px-2.5 text-left"
                  } ${
                    active
                      ? "nav-pill-active"
                      : "text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)] hover:text-[var(--ld-text)]"
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-2.5">
                    <span
                      className={
                        active ? "text-[var(--ld-text-active-nav)]" : "opacity-75"
                      }
                    >
                      {item.icon}
                    </span>
                    {!sidebarCollapsed && <span className="truncate">{item.label}</span>}
                  </span>
                </button>
              );
            })}
          </div>
        </nav>

        {/* Ultra-compact Bottom Status (+ optional NIYD attribution badge if asset exists) */}
        {!sidebarCollapsed && (
          <div className="mt-3 space-y-1.5 border-t border-[var(--ld-border)] px-2 pt-2.5 text-[11px] text-[var(--ld-text-secondary)]">
            <div className="truncate" title={`PHP ${phpShortVersion} • ${cleanRoot}`}>
              PHP {phpShortVersion} • {cleanRoot}
            </div>
            {OPTIONAL_NIYD_SIDEBAR_LOGO && (
              <div className="flex items-center gap-1.5 opacity-80">
                <img
                  src={OPTIONAL_NIYD_SIDEBAR_LOGO}
                  alt="NIYD"
                  className="h-3.5 w-auto object-contain"
                />
                <span className="truncate text-[10px]">NIYD</span>
              </div>
            )}
          </div>
        )}
      </aside>

      {/* Main Content */}
      <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
        {/* Minimal, Responsive Top Header (fits cleanly down to minWidth: 900) */}
        <header className="studio-header relative z-20 flex h-[52px] shrink-0 items-center justify-between gap-3 px-5">
          <div className="flex min-w-0 items-center gap-2.5">
            <h1 className="truncate text-[16px] font-semibold tracking-tight text-[var(--ld-text)]">
              {pageTitleMap[section]}
            </h1>
            <span
              className={`h-2 w-2 shrink-0 rounded-full ${statusDotClass}`}
              title={statusDotTitle}
              aria-label={statusDotTitle}
            />
          </div>

          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => setPaletteOpen(true)}
              aria-label="Search (Ctrl+K)"
              className="ld-btn h-8 px-2.5 text-[12px] text-[var(--ld-text-secondary)]"
            >
              <Search className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Search</span>
              <span className="ld-kbd ml-1">Ctrl+K</span>
            </button>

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

            <button
              type="button"
              aria-label="Open Settings"
              title="Settings"
              onClick={() => setSection("settings")}
              className="ld-btn h-8 w-8 p-0"
            >
              <SettingsIcon className="h-3.5 w-3.5 text-[var(--ld-text-secondary)]" />
            </button>

            <button
              type="button"
              aria-label="New Project"
              onClick={() => {
                setAutoOpenCreateKey((k) => k + 1);
                setSection("projects");
              }}
              className="ld-btn-primary h-8 whitespace-nowrap px-3"
            >
              + New Project
            </button>
          </div>
        </header>

        <div
          ref={mainScrollRef}
          className={`studio-content flex-1 overflow-y-auto px-5 py-4 ${
            section === "overview" ? "flex flex-col" : "space-y-4"
          }`}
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
            <div
              role="status"
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 text-xs text-emerald-800 backdrop-blur-sm dark:border-emerald-400/30 dark:text-emerald-200"
            >
              <span>{notice}</span>
              <div className="flex shrink-0 items-center gap-2.5">
                {noticeAction && (
                  <button
                    type="button"
                    onClick={() => void noticeAction.onClick()}
                    className="rounded-md border border-emerald-600/40 bg-white/85 px-2.5 py-1 text-[11px] font-semibold text-emerald-900 hover:bg-white dark:border-emerald-400/40 dark:bg-emerald-900/50 dark:text-emerald-100 cursor-pointer"
                  >
                    {noticeAction.label}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => setNotice(null)}
                  className="text-[11px] font-medium text-emerald-700 hover:underline dark:text-emerald-300 cursor-pointer"
                >
                  Dismiss
                </button>
              </div>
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
            <div className="flex flex-wrap items-center justify-between gap-3 pb-1">
              <div className="flex items-center gap-2.5">
                <h2 className="text-[19px] font-semibold tracking-tight text-[var(--ld-text)]">
                  Databases
                </h2>
                <span className="ld-pill-muted">MySQL 8.4 LTS</span>
              </div>
            </div>
          )}
          {section === "runtimes" && (
            <div className="flex flex-wrap items-center justify-between gap-3 pb-1">
              <h2 className="text-[19px] font-semibold tracking-tight text-[var(--ld-text)]">
                Runtimes
              </h2>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={!bridgeAvailable || checkingUpdates}
                  onClick={handleCheckUpdates}
                  title="Check official feeds for patch updates (read-only)"
                  className="ld-btn px-2.5 py-1 text-[11.5px]"
                >
                  {checkingUpdates ? "Checking…" : "Check Updates"}
                </button>
                <button
                  type="button"
                  aria-pressed={showTechnicalDetails}
                  onClick={toggleTechnicalDetails}
                  className="ld-btn px-2.5 py-1 text-[11.5px]"
                >
                  {showTechnicalDetails ? "Simple Mode" : "Technical Details"}
                </button>
              </div>
            </div>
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
              nginxInstallations={nginxInstallations}
              stackStatus={stackStatus}
              mailCatcherStatus={mailCatcherStatus}
              logs={logs}
              projects={homeProjects}
              projectServers={homeProjectServers}
              selectedProjectId={activeOverviewProject?.id ?? null}
              onSelectProject={selectOverviewProject}
              onViewAllProjects={() => setSection("projects")}
              dataRoot={stripVerbatimPath(settings?.data_root ?? "C:\\LocalDev")}
              showTechnicalDetails={showTechnicalDetails}
              onToggleTechnicalDetails={toggleTechnicalDetails}
              busy={loading}
              bundledProgress={bundledProgress}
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
              onStopProjectServer={(projectId) => {
                setLoading(true);
                setError(null);
                void stopProjectServer(projectId)
                  .then(() => {
                    setNotice("Dev server stopped.");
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
              onStartAll={handleSmartStartAll}
              onStopAll={handleSmartStopAll}
              onOpenWeb={handleOpenWeb}
              onOpenPhpMyAdmin={handleOneClickPhpMyAdmin}
              onOpenSystemTerminal={() => {
                if (!ensureBridge()) return;
                void openSystemTerminal(activeOverviewProject?.id ?? null).catch((e) =>
                  setError(formatError(e)),
                );
              }}
              onOpenDataRoot={() => {
                if (!ensureBridge()) return;
                void openProjectsRootFolder(activeOverviewProject?.id ?? null).catch((e) =>
                  setError(formatError(e)),
                );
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
              onToggleNginx={(start) => {
                setLoading(true);
                setError(null);
                void (start ? startNginx() : stopNginx())
                  .then(() => {
                    setNotice(start ? "Nginx started." : "Nginx stopped gracefully.");
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onReloadNginx={() => {
                setLoading(true);
                setError(null);
                void reloadNginx()
                  .then(() => {
                    setNotice("Nginx configuration reloaded.");
                    return refreshAll();
                  })
                  .catch((e) => setError(formatError(e)))
                  .finally(() => setLoading(false));
              }}
              onReloadApache={() => {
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
              nginxInstalled={nginxInstallations.length > 0}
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

          {section === "databases" && (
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
                      setNotice(`Installed phpMyAdmin ${st.version ?? ""}. Click Open phpMyAdmin to launch.`);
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

          {section === "runtimes" && (
            <div className="space-y-4">
              {/* Minimal Sub-Tabs (Runtimes only — never shown on Databases!) */}
              <div
                className="flex flex-wrap gap-1.5 border-b border-[var(--ld-border)] pb-2.5"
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
                      id: "nginx",
                      label: "Nginx",
                      ok: nginxInstallations.length > 0,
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
                    className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[12px] font-medium transition cursor-pointer ${
                      runtimeTab === t.id
                        ? "bg-blue-50 text-blue-700 dark:bg-blue-500/15 dark:text-blue-300"
                        : "text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)] hover:text-[var(--ld-text)]"
                    }`}
                  >
                    {t.id !== "quick" && t.id !== "import" && (
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          t.ok ? "bg-emerald-500" : "bg-slate-300 dark:bg-zinc-600"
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
                  nginxInstallations={nginxInstallations}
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
              {runtimeTab === "nginx" && (
                <NginxManagerSection
                  installations={nginxInstallations}
                  port={stackStatus?.nginx_port ?? settings?.nginx_port ?? 80}
                  autoPortFrom={stackStatus?.nginx_auto_port_from ?? settings?.nginx_auto_port_from ?? null}
                  running={nginxUp}
                  pid={stackStatus?.nginx_pid ?? null}
                  busy={loading}
                  validationReport={nginxValidation}
                  logs={nginxLogs}
                  onStart={() => {
                    setLoading(true);
                    setError(null);
                    void startNginx()
                      .then(() => {
                        setNotice("Nginx started.");
                        return refreshAll();
                      })
                      .catch((e) => setError(formatError(e)))
                      .finally(() => setLoading(false));
                  }}
                  onStop={() => {
                    setLoading(true);
                    setError(null);
                    void stopNginx()
                      .then(() => {
                        setNotice("Nginx stopped gracefully.");
                        return refreshAll();
                      })
                      .catch((e) => setError(formatError(e)))
                      .finally(() => setLoading(false));
                  }}
                  onReload={() => {
                    setLoading(true);
                    setError(null);
                    void reloadNginx()
                      .then(() => {
                        setNotice("Nginx configuration reloaded.");
                        return refreshAll();
                      })
                      .catch((e) => setError(formatError(e)))
                      .finally(() => setLoading(false));
                  }}
                  onValidate={() => {
                    setLoading(true);
                    setError(null);
                    void validateNginxConfig()
                      .then((rep) => {
                        setNginxValidation(rep);
                        if (rep.valid) setNotice("Nginx config syntax OK.");
                        else setError(rep.output || "Nginx config validation failed.");
                      })
                      .catch((e) => setError(formatError(e)))
                      .finally(() => setLoading(false));
                  }}
                  onLoadLogs={(kind) => {
                    void getNginxLogs(kind, 200)
                      .then(setNginxLogs)
                      .catch((e) => setError(formatError(e)));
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
              setNotice(
                useExisting
                  ? `Connected workspace (${res.settings.data_root}). Discovered ${res.discovered_runtimes_count} runtime(s).`
                  : `Workspace ready (${res.settings.data_root}).`,
              );
              await refreshAll();
            } catch (err) {
              setWizardError(formatError(err));
              throw err;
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
