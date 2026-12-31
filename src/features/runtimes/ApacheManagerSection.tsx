import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FileText,
  Lock,
  Play,
  RefreshCw,
  RotateCw,
  Server,
  Settings2,
  Square,
  XCircle,
} from "lucide-react";
import type {
  ApacheConfigSettings,
  ApacheDiagnostics,
  ApacheInstallation,
  ApacheLogResult,
  ApacheOverview,
  ApacheState,
  PhpOverview,
  VirtualHostDbRow,
  VirtualHostSpec,
} from "../../types/ipc";
import { stripVerbatimPath } from "../../utils/format";

interface ApacheManagerSectionProps {
  overview: ApacheOverview | null;
  phpOverview: PhpOverview | null;
  diagnostics: ApacheDiagnostics | null;
  logs: ApacheLogResult | null;
  vhosts?: VirtualHostDbRow[];
  busy: boolean;
  onOpenOfficialUrl: (label: string, url: string) => void;
  onSetActive: (runtimeId: string | null) => void;
  onRequestConfigUpdate: (next: ApacheConfigSettings) => void;
  onValidateConfig: () => void;
  onStart: () => void;
  onStop: () => void;
  onRestart: () => void;
  onReload: () => void;
  onLoadDiagnostics: () => void;
  onLoadLogs: (kind: "error" | "access") => void;
  onUpsertVhost?: (spec: VirtualHostSpec) => void;
  onToggleVhost?: (id: string, enabled: boolean) => void;
  onRequestRemoveVhost?: (vhost: VirtualHostDbRow) => void;
}

function StateBadge({ state }: { state: ApacheState }) {
  const cls =
    state === "Healthy" || state === "Installed" || state === "Configured"
      ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
      : state === "Running" || state === "Starting" || state === "Stopping"
        ? "bg-sky-50 text-sky-700 dark:bg-sky-950/60 dark:text-sky-300"
        : state === "Degraded" || state === "Crashed" || state === "Failed"
          ? "bg-red-50 text-red-700 dark:bg-red-950/60 dark:text-red-300"
          : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300";
  return (
    <span className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${cls}`}>
      {state}
    </span>
  );
}

function ApacheCard({
  item,
  isActive,
  busy,
  onSetActive,
}: {
  item: ApacheInstallation;
  isActive: boolean;
  busy: boolean;
  onSetActive: (id: string | null) => void;
}) {
  return (
    <div className="px-3 py-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="font-medium">Apache {item.info.version}</span>
          <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
            {item.info.arch}
          </code>
          {item.info.vc_tag && (
            <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
              {item.info.vc_tag}
            </code>
          )}
          <StateBadge state={item.state} />
          {!item.info.is_managed && (
            <span className="inline-flex items-center gap-1 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
              <Lock className="h-2.5 w-2.5" /> Read-only ({item.info.source_label})
            </span>
          )}
          {isActive && (
            <span className="inline-flex items-center gap-1 rounded bg-sky-50 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 dark:bg-sky-950/60 dark:text-sky-300">
              <CheckCircle2 className="h-3 w-3" /> Active
            </span>
          )}
        </div>

        {item.info.is_managed && (
          <button
            type="button"
            disabled={busy || isActive}
            onClick={() => onSetActive(item.id)}
            className="rounded border border-slate-300 px-2 py-0.5 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            {isActive ? "Selected" : "Set Active"}
          </button>
        )}
      </div>

      <div className="mt-1 space-y-0.5 font-mono text-[10px] text-slate-500">
        <div>httpd: {stripVerbatimPath(item.info.httpd_exe)}</div>
        <div>
          dist: {item.info.distribution_label} · {item.info.modules_count} modules
        </div>
        {item.info.fcgid_module_path && (
          <div>mod_fcgid: {stripVerbatimPath(item.info.fcgid_module_path)}</div>
        )}
      </div>

      {item.validation.errors.map((err) => (
        <div
          key={err}
          className="mt-1 flex items-center gap-1 text-[11px] text-red-700 dark:text-red-300"
        >
          <XCircle className="h-3 w-3 shrink-0" /> {err}
        </div>
      ))}
      {item.validation.warnings.map((w) => (
        <div
          key={w}
          className="mt-1 flex items-center gap-1 text-[11px] text-amber-700 dark:text-amber-300"
        >
          <AlertTriangle className="h-3 w-3 shrink-0" /> {w}
        </div>
      ))}
    </div>
  );
}

export function ApacheManagerSection({
  overview,
  phpOverview,
  diagnostics,
  logs,
  vhosts = [],
  busy,
  onOpenOfficialUrl,
  onSetActive,
  onRequestConfigUpdate,
  onValidateConfig,
  onStart,
  onStop,
  onRestart,
  onReload,
  onLoadDiagnostics,
  onLoadLogs,
  onUpsertVhost,
  onToggleVhost,
  onRequestRemoveVhost,
}: ApacheManagerSectionProps) {
  const [showConfig, setShowConfig] = useState(false);
  const [draft, setDraft] = useState<ApacheConfigSettings | null>(null);
  const [vhId, setVhId] = useState("");
  const [vhDomain, setVhDomain] = useState("");
  const [vhDocRoot, setVhDocRoot] = useState("");
  const [vhPhpId, setVhPhpId] = useState("");

  const status = overview?.status ?? null;
  const activeId = status?.active_runtime_id ?? null;
  const isRunning =
    status?.state === "Running" ||
    status?.state === "Healthy" ||
    status?.state === "Degraded" ||
    status?.state === "Starting";
  const hasActive = Boolean(activeId);

  return (
    <section className="rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
        <span className="inline-flex items-center gap-1.5 font-semibold">
          <Server className="h-3.5 w-3.5" /> Apache HTTP Server
        </span>
        <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-500">
          {status && <StateBadge state={status.state} />}
          <span>
            {status?.bind_address ?? "127.0.0.1"}:{status?.port ?? 80}
          </span>
          {status?.pid && <code>PID {status.pid}</code>}
          {activeId && (
            <button
              type="button"
              disabled={busy || isRunning}
              onClick={() => onSetActive(null)}
              className="rounded border border-slate-300 px-2 py-0.5 text-[10px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              Clear
            </button>
          )}
          <button
            type="button"
            disabled={!overview}
            onClick={() => {
              if (!showConfig && overview) {
                setDraft({ ...overview.config_settings });
              }
              setShowConfig(!showConfig);
            }}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[10px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <Settings2 className="h-3 w-3" /> Configure
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50 px-3 py-1.5 text-[10px] text-slate-600 dark:border-slate-800 dark:bg-slate-950 dark:text-slate-400">
        <span>
          ASF publishes source code only; Windows x64 binaries are third-party (Apache Lounge).
          FastCGI requires PHP x64 NTS + php-cgi.exe + matching mod_fcgid.so.
        </span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() =>
              onOpenOfficialUrl(
                "Apache Lounge (Third-Party Win64)",
                "https://www.apachelounge.com/download/",
              )
            }
            className="inline-flex items-center gap-1 text-sky-700 hover:underline dark:text-sky-400"
          >
            <ExternalLink className="h-2.5 w-2.5" /> Apache Lounge
          </button>
          <button
            type="button"
            onClick={() =>
              onOpenOfficialUrl(
                "Apache mod_fcgid Docs",
                "https://httpd.apache.org/docs/2.4/mod/mod_fcgid.html",
              )
            }
            className="inline-flex items-center gap-1 text-sky-700 hover:underline dark:text-sky-400"
          >
            <ExternalLink className="h-2.5 w-2.5" /> mod_fcgid Docs
          </button>
        </div>
      </div>

      {/* Live Status & Controls */}
      <div className="space-y-2 border-b border-slate-200 p-3 dark:border-slate-800">
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            disabled={busy || !hasActive || isRunning}
            onClick={onStart}
            className="inline-flex items-center gap-1 rounded border border-emerald-300 bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-800 hover:bg-emerald-100 disabled:opacity-50 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300"
          >
            <Play className="h-2.5 w-2.5" /> Start
          </button>
          <button
            type="button"
            disabled={busy || !isRunning}
            onClick={onStop}
            className="inline-flex items-center gap-1 rounded border border-red-300 bg-red-50 px-2 py-0.5 text-[11px] font-medium text-red-800 hover:bg-red-100 disabled:opacity-50 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300"
          >
            <Square className="h-2.5 w-2.5" /> Stop
          </button>
          <button
            type="button"
            disabled={busy || !hasActive}
            onClick={onRestart}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <RotateCw className="h-2.5 w-2.5" /> Restart
          </button>
          <button
            type="button"
            disabled={busy || !hasActive}
            onClick={onReload}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <RefreshCw className="h-2.5 w-2.5" /> Reload
          </button>
          <button
            type="button"
            disabled={busy || !hasActive}
            onClick={onValidateConfig}
            className="rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            Validate (httpd -t)
          </button>
          <button
            type="button"
            disabled={busy || !hasActive}
            onClick={onLoadDiagnostics}
            className="rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            Diagnostics
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => onLoadLogs("error")}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <FileText className="h-2.5 w-2.5" /> Error Log
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => onLoadLogs("access")}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <FileText className="h-2.5 w-2.5" /> Access Log
          </button>
        </div>

        {status && (
          <div className="grid grid-cols-1 gap-y-0.5 font-mono text-[10px] text-slate-500 sm:grid-cols-2">
            <div>config: {stripVerbatimPath(status.config_path)}</div>
            <div>docroot: {stripVerbatimPath(status.document_root)}</div>
            <div>
              http health: {status.http_healthy ? "Healthy (200 OK)" : "Not healthy"}
              {status.last_health_message ? ` — ${status.last_health_message}` : ""}
            </div>
            <div>
              fastcgi: {status.fastcgi_enabled ? "Enabled" : "Disabled"}
              {status.selected_php_cgi ? ` (${stripVerbatimPath(status.selected_php_cgi)})` : ""}
            </div>
          </div>
        )}
      </div>

      {/* Collapsible Config Form */}
      {showConfig && draft && (
        <div className="space-y-2 border-b border-slate-200 bg-slate-50 p-3 dark:border-slate-800 dark:bg-slate-950">
          <div className="text-[11px] font-semibold">
            Managed Apache Configuration (validated via httpd.exe -t &amp; backed up before apply)
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">Bind Address</span>
              <input
                type="text"
                value={draft.bind_address}
                onChange={(e) => setDraft({ ...draft, bind_address: e.target.value })}
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">Port</span>
              <input
                type="number"
                min={1}
                max={65535}
                value={draft.port}
                onChange={(e) => setDraft({ ...draft, port: Number(e.target.value) })}
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">ServerName</span>
              <input
                type="text"
                value={draft.server_name}
                onChange={(e) => setDraft({ ...draft, server_name: e.target.value })}
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">AllowOverride</span>
              <select
                value={draft.allow_override}
                onChange={(e) => setDraft({ ...draft, allow_override: e.target.value })}
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-900"
              >
                <option value="All">All</option>
                <option value="None">None</option>
                <option value="FileInfo">FileInfo</option>
              </select>
            </label>
          </div>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">DocumentRoot</span>
              <input
                type="text"
                value={draft.document_root}
                onChange={(e) => setDraft({ ...draft, document_root: e.target.value })}
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">
                PHP NTS Runtime (for mod_fcgid)
              </span>
              <select
                value={draft.php_runtime_id ?? ""}
                onChange={(e) =>
                  setDraft({ ...draft, php_runtime_id: e.target.value || null })
                }
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-900"
              >
                <option value="">None selected</option>
                {(phpOverview?.managed ?? []).map((p) => (
                  <option key={p.info.runtime_id ?? p.info.executable_path} value={p.info.runtime_id ?? ""}>
                    PHP {p.info.version} ({p.info.is_nts ? "NTS" : "TS — refused"})
                  </option>
                ))}
              </select>
            </label>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-3 text-[11px]">
              <label className="inline-flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={draft.fastcgi_enabled}
                  onChange={(e) => setDraft({ ...draft, fastcgi_enabled: e.target.checked })}
                />
                Enable PHP NTS FastCGI (mod_fcgid)
              </label>
              <label className="inline-flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={draft.enable_directory_listing}
                  onChange={(e) =>
                    setDraft({ ...draft, enable_directory_listing: e.target.checked })
                  }
                />
                Allow Directory Listing (off by default)
              </label>
            </div>
            <button
              type="button"
              disabled={busy || !hasActive}
              onClick={() => onRequestConfigUpdate(draft)}
              className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600"
            >
              Validate &amp; Apply…
            </button>
          </div>
        </div>
      )}

      {/* Managed Installations */}
      {overview && overview.managed.length > 0 && (
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {overview.managed.map((item) => (
            <ApacheCard
              key={item.id}
              item={item}
              isActive={item.id === activeId}
              busy={busy}
              onSetActive={onSetActive}
            />
          ))}
        </div>
      )}

      {/* Diagnostics */}
      {diagnostics && (
        <div className="border-t border-slate-200 p-3 dark:border-slate-800">
          <div className="mb-1 text-[11px] font-semibold">
            Diagnostics — Syntax: {diagnostics.syntax_ok ? "OK" : "FAILED"} ·{" "}
            {diagnostics.loaded_modules.length} loaded modules
          </div>
          <pre className="max-h-36 overflow-auto rounded bg-slate-950 p-2 font-mono text-[10px] text-slate-200">
            {diagnostics.syntax_output}
            {diagnostics.loaded_modules.length > 0
              ? `\nModules: ${diagnostics.loaded_modules.join(", ")}`
              : ""}
          </pre>
        </div>
      )}

      {/* Logs */}
      {logs && (
        <div className="border-t border-slate-200 p-3 dark:border-slate-800">
          <div className="mb-1 flex items-center justify-between text-[11px]">
            <span className="font-semibold">Apache {logs.log_kind}.log</span>
            <code className="text-[10px] text-slate-500">{stripVerbatimPath(logs.file_path)}</code>
          </div>
          <pre className="max-h-40 overflow-auto rounded bg-slate-950 p-2 font-mono text-[10px] text-slate-200">
            {logs.lines.length > 0 ? logs.lines.join("\n") : "(log is empty)"}
          </pre>
        </div>
      )}

      {/* Managed VirtualHosts (Windows hosts file untouched in Phase 3F) */}
      {onUpsertVhost && (
        <div className="space-y-2 border-t border-slate-200 p-3 dark:border-slate-800">
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <span className="font-semibold">Managed VirtualHosts ({vhosts.length})</span>
            <span className="text-[10px] text-slate-500">
              Validated via httpd.exe -t/-S · Windows hosts file untouched
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <input
              type="text"
              placeholder="id (e.g. myapp)"
              value={vhId}
              onChange={(e) => setVhId(e.target.value)}
              className="w-28 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
            />
            <input
              type="text"
              placeholder="myapp.test"
              value={vhDomain}
              onChange={(e) => setVhDomain(e.target.value)}
              className="w-32 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
            />
            <input
              type="text"
              placeholder="C:\projects\myapp\public"
              value={vhDocRoot}
              onChange={(e) => setVhDocRoot(e.target.value)}
              className="min-w-44 flex-1 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
            />
            <select
              value={vhPhpId}
              onChange={(e) => setVhPhpId(e.target.value)}
              className="rounded border border-slate-300 bg-white px-1.5 py-0.5 text-[10px] dark:border-slate-700 dark:bg-slate-900"
            >
              <option value="">Static only</option>
              {(phpOverview?.managed ?? []).map((p) => (
                <option key={p.info.runtime_id ?? p.info.executable_path} value={p.info.runtime_id ?? ""}>
                  PHP {p.info.version} ({p.info.is_nts ? "NTS" : "TS"})
                </option>
              ))}
            </select>
            <button
              type="button"
              disabled={busy || !hasActive || !vhId.trim() || !vhDomain.trim() || !vhDocRoot.trim()}
              onClick={() => {
                onUpsertVhost({
                  id: vhId.trim(),
                  project_id: null,
                  server_name: vhDomain.trim(),
                  document_root: vhDocRoot.trim(),
                  port: status?.port ?? 8080,
                  php_runtime_id: vhPhpId.trim() || null,
                  allow_override: "All",
                  enable_directory_listing: false,
                  enabled: true,
                });
                setVhId("");
                setVhDomain("");
                setVhDocRoot("");
                setVhPhpId("");
              }}
              className="rounded border border-slate-300 px-2 py-0.5 text-[10px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              Add VHost
            </button>
          </div>
          {vhosts.length > 0 && (
            <div className="space-y-1">
              {vhosts.map((v) => (
                <div
                  key={v.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-200 px-2 py-1 text-[10px] dark:border-slate-800"
                >
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="font-semibold">{v.domain}</span>
                    <code className="text-slate-500">{stripVerbatimPath(v.document_root)}</code>
                    {v.php_runtime_id && (
                      <code className="rounded bg-slate-100 px-1 dark:bg-slate-800">
                        {v.php_runtime_id}
                      </code>
                    )}
                    <span className="text-slate-400">
                      {v.hosts_synced ? "hosts synced" : "hosts not modified"}
                    </span>
                  </div>
                  <div className="flex items-center gap-1">
                    {onToggleVhost && (
                      <button
                        type="button"
                        disabled={busy || !hasActive}
                        onClick={() => onToggleVhost(v.id, !v.enabled)}
                        className="rounded border border-slate-300 px-1.5 py-0.5 dark:border-slate-700"
                      >
                        {v.enabled ? "Disable" : "Enable"}
                      </button>
                    )}
                    {onRequestRemoveVhost && (
                      <button
                        type="button"
                        disabled={busy || !hasActive}
                        onClick={() => onRequestRemoveVhost(v)}
                        className="rounded border border-red-300 px-1.5 py-0.5 text-red-700 dark:border-red-800 dark:text-red-300"
                      >
                        Remove…
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Read-Only External Apache Installations */}
      {overview && overview.external.length > 0 && (
        <div className="border-t border-slate-200 dark:border-slate-800">
          <div className="bg-slate-50 px-3 py-1 text-[10px] font-semibold uppercase tracking-wide text-slate-500 dark:bg-slate-950">
            Detected External Apache (Read-Only)
          </div>
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {overview.external.map((item) => (
              <ApacheCard
                key={item.info.httpd_exe}
                item={item}
                isActive={false}
                busy={busy}
                onSetActive={onSetActive}
              />
            ))}
          </div>
        </div>
      )}

      {(!overview || (overview.managed.length === 0 && overview.external.length === 0)) && (
        <p className="px-3 py-3 text-[11px] text-slate-500 dark:text-slate-400">
          No Apache installations detected yet. Import a Win64 Apache 2.4 archive below.
        </p>
      )}
    </section>
  );
}
