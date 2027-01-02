import { useState } from "react";
import { AlertTriangle, CheckCircle2, ChevronDown, ChevronRight, Lock, ShieldCheck, Terminal, XCircle } from "lucide-react";
import type { CaBundleInfo, ExtensionToggle, PhpInspection, PhpOverview } from "../../types/ipc";
import { stripVerbatimPath } from "../../utils/format";

export interface PhpIniPreset {
  id: string;
  label: string;
  description: string;
  directives: Record<string, string>;
}

export const PHP_INI_PRESETS: PhpIniPreset[] = [
  {
    id: "laravel_standard",
    label: "Laravel Standard",
    description: "memory_limit 256M, upload 16M, max_execution_time 60s",
    directives: {
      memory_limit: "256M",
      upload_max_filesize: "16M",
      post_max_size: "24M",
      max_execution_time: "60",
      display_errors: "On",
    },
  },
  {
    id: "high_upload",
    label: "High Upload (64M/128M)",
    description: "memory_limit 512M, upload 64M, post 128M, timeout 180s",
    directives: {
      memory_limit: "512M",
      upload_max_filesize: "64M",
      post_max_size: "128M",
      max_execution_time: "180",
    },
  },
  {
    id: "debug",
    label: "Debug / Xdebug",
    description: "memory_limit 512M, error_reporting E_ALL, timeout 300s",
    directives: {
      memory_limit: "512M",
      display_errors: "On",
      error_reporting: "E_ALL",
      max_execution_time: "300",
    },
  },
];

interface PhpManagerSectionProps {
  overview: PhpOverview | null;
  caBundle?: CaBundleInfo | null;
  busy: boolean;
  onSetActive: (runtimeId: string | null) => void;
  onToggleExtension: (runtimeId: string, toggle: ExtensionToggle) => void;
  onApplyPreset?: (runtimeId: string, preset: PhpIniPreset) => void;
  onImportCaBundle?: (sourcePath: string, expectedSha256: string | null) => void;
  onWireCaBundle?: (runtimeId: string) => void;
  showTechnicalDetails?: boolean;
}

function PhpCard({
  item,
  isActive,
  busy,
  showTechnicalDetails = false,
  onSetActive,
  onToggleExtension,
}: {
  item: PhpInspection;
  isActive: boolean;
  busy: boolean;
  showTechnicalDetails?: boolean;
  onSetActive: (runtimeId: string | null) => void;
  onToggleExtension: (runtimeId: string, toggle: ExtensionToggle) => void;
}) {
  const [showExts, setShowExts] = useState(false);
  const { info, validation } = item;

  return (
    <div className="px-3 py-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="font-medium">PHP {info.version}</span>
          {showTechnicalDetails && (
            <>
              <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
                {info.arch}
              </code>
              <span
                className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
                  info.is_nts
                    ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                    : "bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300"
                }`}
              >
                {info.is_nts ? "NTS" : "TS"}
              </span>
              {info.vc_tag && (
                <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] uppercase dark:bg-slate-800">
                  {info.vc_tag}
                </code>
              )}
            </>
          )}
          {!info.is_managed && (
            <span className="inline-flex items-center gap-1 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
              <Lock className="h-2.5 w-2.5" /> Read-only ({info.source_label})
            </span>
          )}
          {isActive && (
            <span className="inline-flex items-center gap-1 rounded bg-sky-50 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 dark:bg-sky-950/60 dark:text-sky-300">
              <CheckCircle2 className="h-3 w-3" /> Active CLI
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setShowExts(!showExts)}
            className="rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            {showExts ? "Hide Details ▴" : "Show Details ▾"}
          </button>
          {info.is_managed && info.runtime_id && (
            <button
              type="button"
              disabled={busy || isActive}
              onClick={() => onSetActive(info.runtime_id)}
              className="rounded border border-slate-300 px-2 py-0.5 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              {isActive ? "Selected" : "Set Active"}
            </button>
          )}
        </div>
      </div>

      {(showTechnicalDetails || showExts) && (
        <div className="mt-1 space-y-0.5 font-mono text-[10px] text-slate-500">
          <div>exe: {stripVerbatimPath(info.executable_path)}</div>
          <div>ini: {stripVerbatimPath(info.managed_ini ?? info.loaded_ini ?? "none loaded")}</div>
        </div>
      )}

      {validation.errors.map((err) => (
        <div
          key={err}
          className="mt-1 flex items-center gap-1 text-[11px] text-red-700 dark:text-red-300"
        >
          <XCircle className="h-3 w-3 shrink-0" /> {err}
        </div>
      ))}
      {validation.warnings.map((warn) => (
        <div
          key={warn}
          className="mt-1 flex items-center gap-1 text-[11px] text-amber-700 dark:text-amber-300"
        >
          <AlertTriangle className="h-3 w-3 shrink-0" /> {warn}
        </div>
      ))}

      {showExts && (
        <div className="mt-2 rounded bg-slate-50 p-2 dark:bg-slate-950">
          <div className="mb-1.5 text-[10px] font-semibold uppercase tracking-wide text-slate-500">
            Laravel Extension Matrix ({info.enabled_extensions.length} total loaded)
          </div>
          <div className="grid grid-cols-2 gap-1 sm:grid-cols-3">
            {validation.laravel_extensions.map((ext) => (
              <div
                key={ext.name}
                className="flex items-center justify-between rounded border border-slate-200 bg-white px-2 py-1 text-[10px] dark:border-slate-800 dark:bg-slate-900"
              >
                <span className="font-mono">
                  {ext.name}
                  {ext.built_in ? " (core)" : ""}
                </span>
                {info.is_managed && info.runtime_id && !ext.built_in && ext.dll_present ? (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                      onToggleExtension(info.runtime_id!, {
                        name: ext.name,
                        enabled: !ext.enabled,
                      })
                    }
                    className={`rounded px-1.5 py-0.5 font-medium ${
                      ext.enabled
                        ? "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"
                        : "bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-400"
                    }`}
                  >
                    {ext.enabled ? "On" : "Off"}
                  </button>
                ) : (
                  <span
                    className={
                      ext.enabled
                        ? "text-emerald-700 dark:text-emerald-400"
                        : "text-slate-400"
                    }
                  >
                    {ext.enabled ? "On" : ext.dll_present ? "Off" : "Missing"}
                  </span>
                )}
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

export function PhpManagerSection({
  overview,
  caBundle = null,
  busy,
  onSetActive,
  onToggleExtension,
  onApplyPreset,
  onImportCaBundle,
  onWireCaBundle,
  showTechnicalDetails = false,
}: PhpManagerSectionProps) {
  const activeId = overview?.active_selection?.runtime_id ?? null;
  const [caPath, setCaPath] = useState("");
  const [caSha, setCaSha] = useState("");
  const [showCaAdvanced, setShowCaAdvanced] = useState(false);
  const [showExternal, setShowExternal] = useState(false);

  return (
    <section className="rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
        <span className="inline-flex items-center gap-1.5 font-semibold">
          <Terminal className="h-3.5 w-3.5" /> PHP Installations
        </span>
        <div className="flex items-center gap-2 text-[11px] text-slate-500">
          <span>
            Active CLI:{" "}
            {overview?.active_selection
              ? `PHP ${overview.active_selection.version}`
              : "None selected"}
          </span>
          {activeId && (
            <button
              type="button"
              disabled={busy}
              onClick={() => onSetActive(null)}
              className="rounded border border-slate-300 px-2 py-0.5 text-[10px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              Clear
            </button>
          )}
        </div>
      </div>

      {onImportCaBundle && (
        <div className="space-y-1.5 border-b border-slate-200 bg-slate-50/60 px-3 py-2 text-[11px] dark:border-slate-800 dark:bg-slate-950/60">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <span className="inline-flex items-center gap-1 font-medium">
                <ShieldCheck className="h-3.5 w-3.5 text-emerald-600" />
                HTTPS Certificates
              </span>
              {caBundle?.exists ? (
                <span className="ld-pill-ready">
                  CA Bundle Ready · {caBundle.certificate_count} certs
                </span>
              ) : (
                <span className="ld-pill-muted">Not imported</span>
              )}
              {showTechnicalDetails && caBundle?.exists && caBundle.sha256 && (
                <code className="font-mono text-[10px] text-slate-500">
                  sha256 {caBundle.sha256.slice(0, 12)}…
                </code>
              )}
            </div>
            <div className="flex items-center gap-1.5">
              {onWireCaBundle && caBundle?.exists && activeId && (showCaAdvanced || showTechnicalDetails) && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onWireCaBundle(activeId)}
                  className="rounded border border-emerald-300 bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-800 disabled:opacity-50 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300 cursor-pointer"
                >
                  Wire to Active PHP
                </button>
              )}
              {caBundle?.exists && (
                <button
                  type="button"
                  onClick={() => setShowCaAdvanced((v) => !v)}
                  className="text-[10.5px] font-medium text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200 cursor-pointer"
                >
                  {showCaAdvanced ? "Hide Advanced ▴" : "Replace / Advanced"}
                </button>
              )}
            </div>
          </div>
          {(!caBundle?.exists || showCaAdvanced) && (
            <div className="flex flex-wrap items-center gap-1.5 pt-1">
              <input
                type="text"
                placeholder="C:\path\to\cacert.pem"
                value={caPath}
                onChange={(e) => setCaPath(e.target.value)}
                className="min-w-48 flex-1 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
              />
              <input
                type="text"
                placeholder="Expected SHA-256 (optional)"
                value={caSha}
                onChange={(e) => setCaSha(e.target.value)}
                className="w-44 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
              />
              <button
                type="button"
                disabled={busy || !caPath.trim()}
                onClick={() => {
                  onImportCaBundle(caPath.trim(), caSha.trim() || null);
                  setCaPath("");
                  setCaSha("");
                }}
                className="rounded border border-slate-300 px-2 py-0.5 text-[10px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800 cursor-pointer"
              >
                Import PEM
              </button>
              {onWireCaBundle && !caBundle?.exists && (
                <button
                  type="button"
                  disabled={busy || !activeId}
                  onClick={() => activeId && onWireCaBundle(activeId)}
                  className="rounded border border-emerald-300 bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-800 disabled:opacity-50 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300 cursor-pointer"
                >
                  Wire to Active PHP
                </button>
              )}
            </div>
          )}
        </div>
      )}

      {onApplyPreset && activeId && (
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-sky-50/60 px-3 py-2 text-[11px] dark:border-slate-800 dark:bg-sky-950/20">
          <span className="font-medium text-slate-700 dark:text-slate-200">
            php.ini Presets (managed backup + validation):
          </span>
          <div className="flex flex-wrap gap-1.5">
            {PHP_INI_PRESETS.map((preset) => (
              <button
                key={preset.id}
                type="button"
                disabled={busy}
                title={preset.description}
                onClick={() => onApplyPreset(activeId, preset)}
                className="ld-btn px-2 py-0.5 text-[10.5px]"
              >
                {preset.label}
              </button>
            ))}
          </div>
        </div>
      )}

      {overview && overview.managed.length > 0 && (
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {overview.managed.map((item) => (
            <PhpCard
              key={item.info.executable_path}
              item={item}
              isActive={item.info.runtime_id === activeId}
              busy={busy}
              showTechnicalDetails={showTechnicalDetails}
              onSetActive={onSetActive}
              onToggleExtension={onToggleExtension}
            />
          ))}
        </div>
      )}

      {overview && overview.external.length > 0 && (
        <div className="border-t border-slate-200 dark:border-slate-800">
          <button
            type="button"
            aria-expanded={showExternal}
            onClick={() => setShowExternal((v) => !v)}
            className="flex w-full items-center justify-between px-3 py-2 text-left text-[11px] text-slate-500 hover:bg-slate-50 dark:hover:bg-slate-800/40 cursor-pointer"
          >
            <span className="inline-flex items-center gap-1">
              {showExternal ? (
                <ChevronDown className="h-3 w-3" />
              ) : (
                <ChevronRight className="h-3 w-3" />
              )}
              External installs detected (read-only) · {overview.external.length}
            </span>
          </button>
          {showExternal && (
            <div className="divide-y divide-slate-200 border-t border-slate-200 dark:divide-slate-800 dark:border-slate-800">
              {overview.external.map((item) => (
                <PhpCard
                  key={item.info.executable_path}
                  item={item}
                  isActive={false}
                  busy={busy}
                  showTechnicalDetails={showTechnicalDetails}
                  onSetActive={onSetActive}
                  onToggleExtension={onToggleExtension}
                />
              ))}
            </div>
          )}
        </div>
      )}

      {(!overview || (overview.managed.length === 0 && overview.external.length === 0)) && (
        <p className="px-3 py-3 text-[11px] text-slate-500 dark:text-slate-400">
          No PHP installations detected yet. Import an official Windows x64 NTS archive below.
        </p>
      )}
    </section>
  );
}
