import { useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  FolderDown,
  RefreshCw,
} from "lucide-react";
import type {
  ApacheOverview,
  AvailableRuntimeOffer,
  CaBundleInfo,
  ComposerOverview,
  DetectedArchive,
  MysqlOverview,
  OfficialVendorGuide,
  PhpOverview,
  RuntimeKind,
} from "../../types/ipc";

interface QuickSetupSectionProps {
  bridgeAvailable?: boolean;
  phpOverview: PhpOverview | null;
  composerOverview: ComposerOverview | null;
  apacheOverview: ApacheOverview | null;
  mysqlOverview: MysqlOverview | null;
  caBundle: CaBundleInfo | null;
  guides: OfficialVendorGuide[];
  detected: DetectedArchive[];
  offers: AvailableRuntimeOffer[];
  offersLoading: boolean;
  busy: boolean;
  onRefreshOffers: () => void;
  onRequestDownloadInstall: (offer: AvailableRuntimeOffer) => void;
  onRequestInstallCoreBundle?: () => void;
  onRequestQuickSetupMysql?: (runtimeId: string) => void;
  onRequestQuickImport: (archive: DetectedArchive) => void;
  onOpenOfficialUrl: (label: string, url: string) => void;
  onOpenTab: (tab: RuntimeKind | "import") => void;
}

export function QuickSetupSection({
  bridgeAvailable = true,
  phpOverview,
  composerOverview,
  apacheOverview,
  mysqlOverview,
  caBundle,
  guides,
  detected,
  offers,
  offersLoading,
  busy,
  onRefreshOffers,
  onRequestDownloadInstall,
  onRequestInstallCoreBundle,
  onRequestQuickSetupMysql,
  onRequestQuickImport,
  onOpenOfficialUrl,
  onOpenTab,
}: QuickSetupSectionProps) {
  const [showExternal, setShowExternal] = useState(false);
  const actionsDisabled = busy || !bridgeAvailable;
  const desktopOnlyTitle = !bridgeAvailable
    ? "Available only in the LocalDev Studio desktop app"
    : undefined;

  const phpManaged = phpOverview?.managed ?? [];
  const compManaged = composerOverview?.managed ?? [];
  const apacheManaged = apacheOverview?.managed ?? [];
  const mysqlManaged = mysqlOverview?.managed ?? [];

  const extPhpCount = phpOverview?.external.length ?? 0;
  const extCompCount = composerOverview?.external.length ?? 0;
  const extApacheCount = apacheOverview?.external.length ?? 0;
  const extMysqlCount = mysqlOverview?.external.length ?? 0;
  const totalExternal = extPhpCount + extCompCount + extApacheCount + extMysqlCount;

  const phpOffer = offers.find((o) => o.offer_kind === "php");
  const compOffer = offers.find((o) => o.offer_kind === "composer");
  const caOffer = offers.find((o) => o.offer_kind === "ca_bundle");

  const apacheGuide = guides.find((g) => g.kind === "apache");
  const mysqlGuide = guides.find((g) => g.kind === "mysql");

  const detectedApache = detected.find((d) => d.guessed_kind === "apache");
  const detectedMysql = detected.find((d) => d.guessed_kind === "mysql");
  const caReady = Boolean(caBundle?.exists && caBundle.certificate_count > 0);
  const coreReady = phpManaged.length > 0 && compManaged.length > 0 && caReady;
  const mysqlNeedsInit =
    mysqlManaged.length > 0 && !(mysqlOverview?.instances.some((i) => i.initialized) ?? false);

  const rows: {
    key: string;
    title: string;
    subtitle: string;
    ready: boolean;
    readyLabel: string;
    tab: RuntimeKind | "import";
    primary: React.ReactNode;
  }[] = [
    {
      key: "php",
      title: "PHP (NTS x64)",
      subtitle: "Needed for Laravel CLI, Artisan, Composer & Apache FastCGI",
      ready: phpManaged.length > 0,
      readyLabel: phpManaged[0]
        ? `PHP ${phpManaged[0].info.version} (${phpManaged[0].info.is_nts ? "NTS" : "TS"})`
        : "Ready",
      tab: "php",
      primary: phpOffer ? (
        <button
          type="button"
          disabled={actionsDisabled}
          title={desktopOnlyTitle}
          onClick={() => onRequestDownloadInstall(phpOffer)}
          className="inline-flex items-center gap-1 rounded bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600 dark:hover:bg-sky-500"
        >
          <Download className="h-3 w-3" /> Install {phpOffer.version}
        </button>
      ) : (
        <button
          type="button"
          disabled={actionsDisabled || offersLoading}
          title={desktopOnlyTitle}
          onClick={onRefreshOffers}
          className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
        >
          <RefreshCw className={`h-3 w-3 ${offersLoading ? "animate-spin" : ""}`} /> Check Latest
        </button>
      ),
    },
    {
      key: "composer",
      title: "Composer",
      subtitle: "Needed to create Laravel projects & install PHP packages",
      ready: compManaged.length > 0,
      readyLabel: compManaged[0]?.version ? `Composer ${compManaged[0].version}` : "Ready",
      tab: "composer",
      primary: compOffer ? (
        <button
          type="button"
          disabled={actionsDisabled}
          title={desktopOnlyTitle}
          onClick={() => onRequestDownloadInstall(compOffer)}
          className="inline-flex items-center gap-1 rounded bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600 dark:hover:bg-sky-500"
        >
          <Download className="h-3 w-3" /> Install {compOffer.version}
        </button>
      ) : (
        <button
          type="button"
          disabled={actionsDisabled || offersLoading}
          title={desktopOnlyTitle}
          onClick={onRefreshOffers}
          className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
        >
          <RefreshCw className={`h-3 w-3 ${offersLoading ? "animate-spin" : ""}`} /> Check Latest
        </button>
      ),
    },
    {
      key: "ca_bundle",
      title: "CA Bundle (cacert.pem)",
      subtitle: "Enables secure HTTPS for Composer & curl (auto-wired into PHP)",
      ready: Boolean(caBundle?.exists && caBundle.certificate_count > 0),
      readyLabel: `${caBundle?.certificate_count ?? 0} certs`,
      tab: "php",
      primary: caOffer ? (
        <button
          type="button"
          disabled={actionsDisabled}
          title={desktopOnlyTitle}
          onClick={() => onRequestDownloadInstall(caOffer)}
          className="inline-flex items-center gap-1 rounded bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600 dark:hover:bg-sky-500"
        >
          <Download className="h-3 w-3" /> Install &amp; Wire
        </button>
      ) : (
        <button
          type="button"
          disabled={actionsDisabled || offersLoading}
          title={desktopOnlyTitle}
          onClick={onRefreshOffers}
          className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
        >
          <RefreshCw className={`h-3 w-3 ${offersLoading ? "animate-spin" : ""}`} /> Check Latest
        </button>
      ),
    },
    {
      key: "apache",
      title: "Apache 2.4 + mod_fcgid",
      subtitle: "Optional local web server for .test domains (Apache Lounge official download)",
      ready: apacheManaged.length > 0,
      readyLabel: apacheManaged[0] ? `Apache ${apacheManaged[0].info.version}` : "Ready",
      tab: "apache",
      primary: (
        <div className="flex flex-wrap items-center gap-1.5">
          {detectedApache && (
            <button
              type="button"
              disabled={actionsDisabled}
              title={desktopOnlyTitle}
              onClick={() => onRequestQuickImport(detectedApache)}
              className="inline-flex items-center gap-1 rounded bg-emerald-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
            >
              <FolderDown className="h-3 w-3" /> Import {detectedApache.guessed_version ?? "ZIP"}
            </button>
          )}
          {apacheGuide && (
            <button
              type="button"
              disabled={!bridgeAvailable}
              title={desktopOnlyTitle}
              onClick={() => onOpenOfficialUrl(apacheGuide.display_name, apacheGuide.official_url)}
              className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              <ExternalLink className="h-3 w-3" /> Download Official
            </button>
          )}
        </div>
      ),
    },
    {
      key: "mysql",
      title: "MySQL 8.4 LTS",
      subtitle: "Optional local database server (GPLv2 — SQLite works without MySQL)",
      ready: mysqlManaged.length > 0 && !mysqlNeedsInit,
      readyLabel: mysqlManaged[0]
        ? mysqlNeedsInit
          ? `MySQL ${mysqlManaged[0].info.version.raw} (needs init)`
          : `MySQL ${mysqlManaged[0].info.version.raw}`
        : "Ready",
      tab: "mysql",
      primary: (
        <div className="flex flex-wrap items-center gap-1.5">
          {mysqlNeedsInit && onRequestQuickSetupMysql && mysqlManaged[0] && (
            <button
              type="button"
              disabled={actionsDisabled}
              title={desktopOnlyTitle}
              onClick={() => onRequestQuickSetupMysql(mysqlManaged[0].id)}
              className="inline-flex items-center gap-1 rounded bg-emerald-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
            >
              1-Click Initialize MySQL
            </button>
          )}
          {detectedMysql && mysqlManaged.length === 0 && (
            <button
              type="button"
              disabled={actionsDisabled}
              title={desktopOnlyTitle}
              onClick={() => onRequestQuickImport(detectedMysql)}
              className="inline-flex items-center gap-1 rounded bg-emerald-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
            >
              <FolderDown className="h-3 w-3" /> Import {detectedMysql.guessed_version ?? "ZIP"}
            </button>
          )}
          {mysqlGuide && mysqlManaged.length === 0 && (
            <button
              type="button"
              disabled={!bridgeAvailable}
              title={desktopOnlyTitle}
              onClick={() => onOpenOfficialUrl(mysqlGuide.display_name, mysqlGuide.official_url)}
              className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              <ExternalLink className="h-3 w-3" /> Download Official
            </button>
          )}
        </div>
      ),
    },
  ];

  return (
    <div className="space-y-4 text-xs">
      {/* One-Click Core Stack Banner */}
      {!coreReady && onRequestInstallCoreBundle && (
        <section className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-sky-500/25 bg-gradient-to-r from-sky-50 via-indigo-50 to-purple-50 px-4 py-3.5 text-slate-900 shadow-sm dark:border-cyan-400/25 dark:from-cyan-950/60 dark:via-slate-900/80 dark:to-purple-950/50 dark:text-slate-100 dark:shadow-lg">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold text-slate-900 dark:text-white">Fastest Way to Start Laravel</div>
            <p className="mt-0.5 text-[11px] text-slate-600 dark:text-slate-300">
              Install <strong>PHP (NTS x64)</strong>, <strong>Composer</strong>, and{" "}
              <strong>CA Bundle</strong> in one click (official HTTPS + SHA-256 verified). SQLite
              works out of the box — no MySQL download needed!
            </p>
          </div>
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={onRequestInstallCoreBundle}
            className="btn-gradient-primary inline-flex shrink-0 items-center gap-1.5 rounded-full px-4 py-2 text-xs font-semibold text-white disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer"
          >
            <Download className="h-3.5 w-3.5" /> Install PHP + Composer + CA Bundle
          </button>
        </section>
      )}

      {/* Main Quick Setup Checklist */}
      <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2.5 dark:border-slate-800">
          <div>
            <div className="text-xs font-semibold">Quick Setup</div>
            <div className="text-[11px] text-slate-500 dark:text-slate-400">
              Install PHP &amp; Composer in one click (verified via SHA-256). Nothing downloads
              until you confirm.
            </div>
          </div>
          <button
            type="button"
            disabled={actionsDisabled || offersLoading}
            title={desktopOnlyTitle}
            onClick={onRefreshOffers}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <RefreshCw className={`h-3 w-3 ${offersLoading ? "animate-spin" : ""}`} />
            {offersLoading ? "Checking…" : "Check Official Versions"}
          </button>
        </div>

        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {rows.map((row) => (
            <div
              key={row.key}
              className="flex flex-wrap items-center justify-between gap-3 px-3 py-3"
            >
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="font-medium">{row.title}</span>
                  {row.ready ? (
                    <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                      <CheckCircle2 className="h-3 w-3" /> {row.readyLabel}
                    </span>
                  ) : (
                    <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      Not installed
                    </span>
                  )}
                </div>
                <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                  {row.subtitle}
                </p>
              </div>
              <div className="flex items-center gap-2">
                {row.primary}
                <button
                  type="button"
                  onClick={() => onOpenTab(row.tab)}
                  className="rounded border border-slate-200 px-2 py-1 text-[11px] text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
                >
                  Manage
                </button>
              </div>
            </div>
          ))}
        </div>
      </section>

      {/* Auto-detected archives in Downloads */}
      {detected.length > 0 && (
        <section className="rounded border border-emerald-300 bg-emerald-50/70 dark:border-emerald-800 dark:bg-emerald-950/30">
          <div className="border-b border-emerald-200 px-3 py-2 text-[11px] font-semibold text-emerald-900 dark:border-emerald-900 dark:text-emerald-200">
            Found {detected.length} runtime archive(s) in your Downloads folder
          </div>
          <div className="divide-y divide-emerald-200/70 dark:divide-emerald-900/70">
            {detected.map((item) => (
              <div
                key={item.path}
                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2"
              >
                <div className="min-w-0">
                  <div className="truncate font-mono text-[11px]">{item.filename}</div>
                  <div className="text-[10px] text-slate-600 dark:text-slate-400">
                    {(item.size_bytes / (1024 * 1024)).toFixed(1)} MB · {item.source_label}
                    {item.guessed_kind ? ` · ${item.guessed_kind.toUpperCase()}` : ""}
                    {item.suggested_id ? ` → ${item.suggested_id}` : ""}
                  </div>
                </div>
                <button
                  type="button"
                  disabled={actionsDisabled}
                  title={desktopOnlyTitle}
                  onClick={() => onRequestQuickImport(item)}
                  className="inline-flex items-center gap-1 rounded bg-emerald-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
                >
                  <FolderDown className="h-3 w-3" /> 1-Click Import
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Quiet collapsed external read-only installations summary */}
      {totalExternal > 0 && (
        <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
          <button
            type="button"
            onClick={() => setShowExternal((v) => !v)}
            className="flex w-full items-center justify-between px-3 py-2 text-left text-[11px] text-slate-600 hover:bg-slate-50 dark:text-slate-400 dark:hover:bg-slate-800/50"
          >
            <span className="inline-flex items-center gap-1.5">
              {showExternal ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              {totalExternal} external installation(s) detected on this PC (read-only — never
              modified)
            </span>
            <span className="text-[10px] text-slate-400">
              {showExternal ? "Hide" : "Show"}
            </span>
          </button>
          {showExternal && (
            <div className="space-y-1 border-t border-slate-200 px-3 py-2 text-[11px] text-slate-600 dark:border-slate-800 dark:text-slate-400">
              {extPhpCount > 0 && <div>• PHP: {extPhpCount} external build(s)</div>}
              {extCompCount > 0 && <div>• Composer: {extCompCount} external build(s)</div>}
              {extApacheCount > 0 && <div>• Apache: {extApacheCount} external build(s)</div>}
              {extMysqlCount > 0 && <div>• MySQL/MariaDB: {extMysqlCount} external build(s)</div>}
              <p className="pt-1 text-[10px] text-slate-500">
                External installations (such as Laragon or XAMPP) are shown for reference only.
                LocalDev Studio keeps its own isolated runtimes inside your Data Root.
              </p>
            </div>
          )}
        </section>
      )}
    </div>
  );
}
