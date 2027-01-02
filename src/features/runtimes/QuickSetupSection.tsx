import { useState } from "react";
import {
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
  NginxInstallation,
  OfficialVendorGuide,
  PhpOverview,
  RuntimeKind,
} from "../../types/ipc";

interface QuickSetupSectionProps {
  bridgeAvailable?: boolean;
  phpOverview: PhpOverview | null;
  composerOverview: ComposerOverview | null;
  nginxInstallations?: NginxInstallation[];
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
  nginxInstallations = [],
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
  const nginxActive = nginxInstallations.find((n) => n.is_default) ?? nginxInstallations[0] ?? null;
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
    name: string;
    version: string;
    status: "Active" | "Installed" | "Optional" | "Setup";
    tab: RuntimeKind | "import";
    action?: React.ReactNode;
  }[] = [
    {
      key: "php",
      name: "PHP",
      version: phpManaged[0] ? phpManaged[0].info.version : "8.4",
      status: phpManaged.length > 0 ? "Active" : "Optional",
      tab: "php",
      action:
        phpManaged.length === 0 && phpOffer ? (
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={() => onRequestDownloadInstall(phpOffer)}
            className="inline-flex items-center gap-1 rounded-lg bg-[#1e3a8a] px-2.5 py-1 text-[11.5px] font-medium text-white hover:bg-[#1e3373] disabled:opacity-50 cursor-pointer"
          >
            <Download className="h-3 w-3" /> Install {phpOffer.version}
          </button>
        ) : undefined,
    },
    {
      key: "composer",
      name: "Composer",
      version: compManaged[0]?.version ?? "2.x",
      status: compManaged.length > 0 ? "Active" : "Optional",
      tab: "composer",
      action:
        compManaged.length === 0 && compOffer ? (
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={() => onRequestDownloadInstall(compOffer)}
            className="inline-flex items-center gap-1 rounded-lg bg-[#1e3a8a] px-2.5 py-1 text-[11.5px] font-medium text-white hover:bg-[#1e3373] disabled:opacity-50 cursor-pointer"
          >
            <Download className="h-3 w-3" /> Install {compOffer.version}
          </button>
        ) : undefined,
    },
    {
      key: "nginx",
      name: "Nginx",
      version: nginxActive?.version ?? "1.30",
      status: nginxActive ? "Active" : "Optional",
      tab: "nginx",
    },
    {
      key: "mysql",
      name: "MySQL",
      version: mysqlManaged[0]?.info.version.raw ?? "8.4 LTS",
      status:
        mysqlManaged.length > 0
          ? mysqlNeedsInit
            ? "Setup"
            : "Installed"
          : "Optional",
      tab: "mysql",
      action:
        mysqlNeedsInit && onRequestQuickSetupMysql && mysqlManaged[0] ? (
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={() => onRequestQuickSetupMysql(mysqlManaged[0].id)}
            className="inline-flex items-center gap-1 rounded-lg bg-emerald-600 px-2.5 py-1 text-[11.5px] font-medium text-white hover:bg-emerald-700 disabled:opacity-50 cursor-pointer"
          >
            Initialize
          </button>
        ) : detectedMysql && mysqlManaged.length === 0 ? (
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={() => onRequestQuickImport(detectedMysql)}
            className="ld-btn px-2.5 py-1 text-[11.5px]"
          >
            <FolderDown className="h-3 w-3" /> Import
          </button>
        ) : mysqlGuide && mysqlManaged.length === 0 ? (
          <button
            type="button"
            disabled={!bridgeAvailable}
            title={desktopOnlyTitle}
            onClick={() => onOpenOfficialUrl(mysqlGuide.display_name, mysqlGuide.official_url)}
            className="ld-btn px-2.5 py-1 text-[11.5px]"
          >
            <ExternalLink className="h-3 w-3" /> Download
          </button>
        ) : undefined,
    },
    {
      key: "ca_bundle",
      name: "SSL CA Bundle",
      version: caReady ? `${caBundle?.certificate_count ?? 0} certs` : "cacert.pem",
      status: caReady ? "Active" : "Optional",
      tab: "php",
      action:
        !caReady && caOffer ? (
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={() => onRequestDownloadInstall(caOffer)}
            className="ld-btn px-2.5 py-1 text-[11.5px]"
          >
            <Download className="h-3 w-3" /> Install
          </button>
        ) : undefined,
    },
    {
      key: "apache",
      name: "Apache",
      version: apacheManaged[0]?.info.version ?? "2.4",
      status: apacheManaged.length > 0 ? "Installed" : "Optional",
      tab: "apache",
      action:
        apacheManaged.length === 0 && detectedApache ? (
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={() => onRequestQuickImport(detectedApache)}
            className="ld-btn px-2.5 py-1 text-[11.5px]"
          >
            <FolderDown className="h-3 w-3" /> Import
          </button>
        ) : apacheManaged.length === 0 && apacheGuide ? (
          <button
            type="button"
            disabled={!bridgeAvailable}
            title={desktopOnlyTitle}
            onClick={() => onOpenOfficialUrl(apacheGuide.display_name, apacheGuide.official_url)}
            className="ld-btn px-2.5 py-1 text-[11.5px]"
          >
            <ExternalLink className="h-3 w-3" /> Official
          </button>
        ) : undefined,
    },
  ];

  return (
    <div className="space-y-4 text-[12.5px]">
      {!coreReady && onRequestInstallCoreBundle && (
        <section className="ld-card flex flex-wrap items-center justify-between gap-3 px-5 py-3.5">
          <span className="font-medium text-[var(--ld-text)]">
            Install PHP 8.4, Composer, and SSL Certs in one click.
          </span>
          <button
            type="button"
            disabled={actionsDisabled}
            title={desktopOnlyTitle}
            onClick={onRequestInstallCoreBundle}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-[#1e3a8a] px-3.5 py-1.5 text-[12px] font-medium text-white hover:bg-[#1e3373] disabled:opacity-50 cursor-pointer"
          >
            <Download className="h-3.5 w-3.5" /> Install Core Stack
          </button>
        </section>
      )}

      {/* Clean Scannable Runtime Rows */}
      <section className="ld-card overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ld-border)] px-5 py-3">
          <span className="text-[13.5px] font-semibold text-[var(--ld-text)]">Quick Setup</span>
          <button
            type="button"
            disabled={actionsDisabled || offersLoading}
            title={desktopOnlyTitle}
            onClick={onRefreshOffers}
            className="ld-btn px-2.5 py-1 text-[11.5px]"
          >
            <RefreshCw className={`h-3 w-3 ${offersLoading ? "animate-spin" : ""}`} />
            {offersLoading ? "Checking…" : "Check Official Versions"}
          </button>
        </div>

        <div className="divide-y divide-[var(--ld-border)]">
          {rows.map((row) => (
            <div
              key={row.key}
              className="grid grid-cols-[minmax(0,1.2fr)_minmax(90px,0.7fr)_minmax(90px,0.6fr)_auto] items-center gap-3 px-5 py-3"
            >
              <span className="font-medium text-[var(--ld-text)]">{row.name}</span>
              <span className="font-mono text-[12px] text-[var(--ld-text-secondary)]">
                {row.version}
              </span>
              <div>
                <span
                  className={
                    row.status === "Active" || row.status === "Installed"
                      ? "ld-pill-ready"
                      : row.status === "Setup"
                        ? "inline-flex items-center rounded-full bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300"
                        : "ld-pill-muted"
                  }
                >
                  {row.status}
                </span>
              </div>
              <div className="flex items-center justify-end gap-1.5">
                {row.action}
                <button
                  type="button"
                  onClick={() => onOpenTab(row.tab)}
                  className="ld-btn px-2.5 py-1 text-[11.5px]"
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
        <section className="ld-card overflow-hidden">
          <div className="border-b border-[var(--ld-border)] px-5 py-2.5 text-[12px] font-semibold text-[var(--ld-text)]">
            Detected archives ({detected.length})
          </div>
          <div className="divide-y divide-[var(--ld-border)]">
            {detected.map((item) => (
              <div
                key={item.path}
                className="flex flex-wrap items-center justify-between gap-2 px-5 py-2.5"
              >
                <div className="min-w-0">
                  <div className="truncate font-mono text-[12px]">{item.filename}</div>
                  <div className="text-[11px] text-[var(--ld-text-secondary)]">
                    {(item.size_bytes / (1024 * 1024)).toFixed(1)} MB · {item.source_label}
                  </div>
                </div>
                <button
                  type="button"
                  disabled={actionsDisabled}
                  title={desktopOnlyTitle}
                  onClick={() => onRequestQuickImport(item)}
                  className="ld-btn px-2.5 py-1 text-[11.5px]"
                >
                  <FolderDown className="h-3 w-3" /> 1-Click Import
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Subtle collapsed external installs toggle */}
      {totalExternal > 0 && (
        <section className="ld-card overflow-hidden">
          <button
            type="button"
            onClick={() => setShowExternal((v) => !v)}
            className="flex w-full items-center justify-between px-5 py-2.5 text-left text-[12px] text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)]/50 cursor-pointer"
          >
            <span className="inline-flex items-center gap-1.5">
              {showExternal ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              External installs detected (read-only) · {totalExternal}
            </span>
          </button>
          {showExternal && (
            <div className="space-y-1 border-t border-[var(--ld-border)] px-5 py-3 text-[11.5px] text-[var(--ld-text-secondary)]">
              {extPhpCount > 0 && <div>• PHP: {extPhpCount} external build(s)</div>}
              {extCompCount > 0 && <div>• Composer: {extCompCount} external build(s)</div>}
              {extApacheCount > 0 && <div>• Apache: {extApacheCount} external build(s)</div>}
              {extMysqlCount > 0 && <div>• MySQL/MariaDB: {extMysqlCount} external build(s)</div>}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
