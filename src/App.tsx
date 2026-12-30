import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Cpu,
  ExternalLink,
  FileText,
  FolderGit2,
  Globe,
  Package,
  Play,
  RefreshCw,
  Settings as SettingsIcon,
  ShieldAlert,
  Square,
  XCircle,
} from "lucide-react";
import {
  applyHostsDiff,
  checkDomainResolution,
  clearProcessOutput,
  completeOnboarding,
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
import { ConfirmDialog } from "./components/ConfirmDialog";
import { DomainsPanel } from "./features/domains/DomainsPanel";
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

type NavSection = "overview" | "projects" | "runtimes" | "domains" | "processes" | "logs" | "settings";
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
      <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-3 w-3" /> Ready
      </span>
    );
  }
  if (state === "warning") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-3 w-3" /> Warning
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded bg-red-50 px-1.5 py-0.5 text-[11px] font-medium text-red-700 dark:bg-red-950/60 dark:text-red-300">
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
  const [section, setSection] = useState<NavSection>("overview");
  const [runtimeTab, setRuntimeTab] = useState<RuntimeTab>("quick");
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

  function requestOpenUrl(label: string, url: string) {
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

  return (
    <div className="flex h-screen overflow-hidden bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      {/* Compact Sidebar */}
      <aside className="flex w-48 shrink-0 flex-col border-r border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div className="border-b border-slate-200 px-3 py-3 dark:border-slate-800">
          <div className="text-xs font-semibold tracking-tight text-slate-900 dark:text-white">
            LocalDev Studio
          </div>
          <div className="text-[11px] text-slate-500 dark:text-slate-400">
            v0.1.0 · Local Stack Manager
          </div>
        </div>

        <nav className="flex-1 space-y-0.5 p-2" aria-label="Primary navigation">
          <button
            type="button"
            onClick={() => setSection("overview")}
            className={`flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-xs font-medium ${
              section === "overview"
                ? "bg-slate-900 text-white dark:bg-sky-600"
                : "text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <Activity className="h-3.5 w-3.5" /> System Doctor
          </button>
          <button
            type="button"
            onClick={() => setSection("projects")}
            className={`flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-xs font-medium ${
              section === "projects"
                ? "bg-slate-900 text-white dark:bg-sky-600"
                : "text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <FolderGit2 className="h-3.5 w-3.5" /> Laravel Projects
          </button>
          <button
            type="button"
            onClick={() => setSection("runtimes")}
            className={`flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-xs font-medium ${
              section === "runtimes"
                ? "bg-slate-900 text-white dark:bg-sky-600"
                : "text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <Package className="h-3.5 w-3.5" /> Runtimes
          </button>
          <button
            type="button"
            onClick={() => setSection("domains")}
            className={`flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-xs font-medium ${
              section === "domains"
                ? "bg-slate-900 text-white dark:bg-sky-600"
                : "text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <Globe className="h-3.5 w-3.5" /> Local Domains
          </button>
          <button
            type="button"
            onClick={() => setSection("processes")}
            className={`flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-xs font-medium ${
              section === "processes"
                ? "bg-slate-900 text-white dark:bg-sky-600"
                : "text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <Cpu className="h-3.5 w-3.5" /> Processes
          </button>
          <button
            type="button"
            onClick={() => setSection("logs")}
            className={`flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-xs font-medium ${
              section === "logs"
                ? "bg-slate-900 text-white dark:bg-sky-600"
                : "text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <FileText className="h-3.5 w-3.5" /> App Logs
          </button>
          <button
            type="button"
            onClick={() => setSection("settings")}
            className={`flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-xs font-medium ${
              section === "settings"
                ? "bg-slate-900 text-white dark:bg-sky-600"
                : "text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <SettingsIcon className="h-3.5 w-3.5" /> Settings
          </button>
        </nav>

        <div className="border-t border-slate-200 p-2 text-[10px] text-slate-500 dark:border-slate-800 dark:text-slate-400">
          Unelevated user mode · MIT
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
        <header className="flex items-center justify-between border-b border-slate-200 bg-white px-4 py-2.5 dark:border-slate-800 dark:bg-slate-900">
          <h1 className="text-sm font-semibold">
            {section === "overview" && "System Readiness & Port Conflicts"}
            {section === "projects" && "Laravel Project Manager"}
            {section === "runtimes" && "Runtime Infrastructure & Guided Import"}
            {section === "domains" && "Local Domains & Hosts File Manager"}
            {section === "processes" && "Process Supervision & Diagnostics"}
            {section === "logs" && "Structured Application Logs"}
            {section === "settings" && "Application Settings"}
          </h1>
          <button
            type="button"
            onClick={() => void refreshAll()}
            disabled={!bridgeAvailable || loading}
            className="inline-flex items-center gap-1.5 rounded border border-slate-300 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
          >
            <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
            Refresh
          </button>
        </header>

        <div className="flex-1 overflow-y-auto p-4 space-y-4">
          {!bridgeAvailable && (
            <div className="rounded border border-amber-300 bg-amber-50 p-3 text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200">
              Running in browser preview mode without the Tauri native bridge. Launch via the desktop shell to run live Windows checks.
            </div>
          )}

          {error && (
            <div className="rounded border border-red-300 bg-red-50 p-3 text-xs text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
              {error}
            </div>
          )}

          {notice && (
            <div className="rounded border border-emerald-300 bg-emerald-50 p-3 text-xs text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200">
              {notice}
            </div>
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

          {section === "projects" && (
            <ProjectsContainer
              bridgeAvailable={bridgeAvailable}
              dataRoot={settings?.data_root ?? "C:\\LocalDev"}
              apachePort={settings?.apache_port ?? 80}
              phpOverview={phpOverview}
              composerOverview={composerOverview}
              mysqlOverview={mysqlOverview}
              apacheInstalled={(apacheOverview?.managed.length ?? 0) > 0}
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

          {section === "runtimes" && (
            <div className="space-y-4">
              {/* Clean Sub-Tabs */}
              <div
                className="flex flex-wrap gap-1.5 border-b border-slate-200 pb-2 dark:border-slate-800"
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
                    className={`inline-flex items-center gap-1.5 rounded border px-2.5 py-1 text-xs font-medium ${
                      runtimeTab === t.id
                        ? "border-slate-900 bg-slate-900 text-white dark:border-sky-600 dark:bg-sky-600"
                        : "border-slate-200 bg-white text-slate-700 hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
                    }`}
                  >
                    {t.id !== "quick" && t.id !== "import" && (
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          t.ok ? "bg-emerald-500" : "bg-slate-400"
                        }`}
                      />
                    )}
                    {t.label}
                  </button>
                ))}
              </div>

              {runtimeTab === "quick" && (
                <QuickSetupSection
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
                probe={mysqlProbe}
                databases={mysqlDbs}
                users={mysqlUsers}
                backups={mysqlBackups}
                logs={mysqlLogs}
                busy={loading}
                onOpenOfficialUrl={requestOpenUrl}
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
                  className="rounded bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800 dark:bg-sky-600 dark:hover:bg-sky-500"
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

      {exitPromptServices && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4"
          role="dialog"
          aria-modal="true"
          aria-labelledby="exit-safety-title"
        >
          <div className="w-full max-w-md space-y-3 rounded border border-slate-300 bg-white p-4 shadow-lg dark:border-slate-700 dark:bg-slate-900">
            <h2 id="exit-safety-title" className="text-sm font-semibold">
              Managed services are still running
            </h2>
            <p className="text-xs text-slate-600 dark:text-slate-300">
              Active services: <strong>{exitPromptServices.join(", ")}</strong>. Choose how to close
              LocalDev Studio safely. MySQL is never force-killed.
            </p>
            <div className="flex flex-wrap justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setExitPromptServices(null)}
                className="rounded border border-slate-300 px-3 py-1 text-xs hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => {
                  setExitPromptServices(null);
                  void quitAppWithMode("leave_running").catch((e) => setError(formatError(e)));
                }}
                className="rounded border border-amber-300 bg-amber-50 px-3 py-1 text-xs font-medium text-amber-800 hover:bg-amber-100 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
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
                className="rounded bg-slate-900 px-3 py-1 text-xs font-medium text-white hover:bg-slate-800 dark:bg-sky-600"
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
