import { useEffect, useState } from "react";
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  Globe,
  Lock,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  XCircle,
} from "lucide-react";
import { hasTauriBridge } from "../../api/client";
import {
  generateLocalHttpsCert,
  getLocalHttpsStatus,
  manageLocalHttpsTrust,
  previewLocalHttpsCert,
  type HttpsTrustPreview,
  type LocalHttpsStatus,
} from "../../api/tools";
import type {
  DomainCheckResult,
  DomainState,
  DomainStatusView,
  HostsBackupRow,
  HostsDiffPreview,
} from "../../types/ipc";
import { formatError, stripVerbatimPath } from "../../utils/format";

interface DomainsPanelProps {
  domains: DomainStatusView[];
  backups: HostsBackupRow[];
  diffPreview: HostsDiffPreview | null;
  diffMode: "apply" | "remove" | null;
  checkResults: Record<string, DomainCheckResult>;
  busy: boolean;
  onPreviewSync: () => void;
  onPreviewRemoveAll: () => void;
  onPreviewRestoreBackup: (backupId: string) => void;
  onConfirmApplyDiff: (preview: HostsDiffPreview, mode: "apply" | "remove") => void;
  onCloseDiff: () => void;
  onCheckResolution: (id: string) => void;
  onToggleIpv6: (id: string, includeIpv6: boolean) => void;
  onToggleVhost: (id: string, enabled: boolean, alsoPreviewHosts: boolean) => void;
  onRequestRemoveDomain: (domain: DomainStatusView) => void;
}

function DomainBadge({ state }: { state: DomainState }) {
  const cls =
    state === "Active"
      ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
      : state === "VhostOnly"
        ? "bg-sky-50 text-sky-700 dark:bg-sky-950/60 dark:text-sky-300"
        : state === "Conflict" || state === "Error"
          ? "bg-red-50 text-red-700 dark:bg-red-950/60 dark:text-red-300"
          : state === "Drifted"
            ? "bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300"
            : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300";
  return (
    <span className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${cls}`}>{state}</span>
  );
}

export function DomainsPanel({
  domains,
  backups,
  diffPreview,
  diffMode,
  checkResults,
  busy,
  onPreviewSync,
  onPreviewRemoveAll,
  onPreviewRestoreBackup,
  onConfirmApplyDiff,
  onCloseDiff,
  onCheckResolution,
  onToggleIpv6,
  onToggleVhost,
  onRequestRemoveDomain,
}: DomainsPanelProps) {
  const [ackUac, setAckUac] = useState(false);
  const [removeHostsOnDisable, setRemoveHostsOnDisable] = useState(false);
  const [httpsStatus, setHttpsStatus] = useState<LocalHttpsStatus | null>(null);
  const [httpsPreview, setHttpsPreview] = useState<HttpsTrustPreview | null>(null);
  const [httpsBusy, setHttpsBusy] = useState(false);
  const [httpsMsg, setHttpsMsg] = useState<string | null>(null);
  const [httpsErr, setHttpsErr] = useState<string | null>(null);
  const [ackTrustCa, setAckTrustCa] = useState(false);
  const [ackRemoveCa, setAckRemoveCa] = useState(false);
  const [showRemoveCaModal, setShowRemoveCaModal] = useState(false);
  const bridge = hasTauriBridge();

  useEffect(() => {
    if (!bridge) return;
    let active = true;
    void getLocalHttpsStatus()
      .then((s) => {
        if (active) setHttpsStatus(s);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [bridge]);

  function refreshHttpsStatus() {
    if (!bridge) return;
    void getLocalHttpsStatus()
      .then(setHttpsStatus)
      .catch(() => {});
  }

  function openHttpsModal(domain: string) {
    setHttpsErr(null);
    setHttpsMsg(null);
    setAckTrustCa(false);
    setHttpsBusy(true);
    void previewLocalHttpsCert(domain)
      .then((prev) => setHttpsPreview(prev))
      .catch((e) => setHttpsErr(formatError(e)))
      .finally(() => setHttpsBusy(false));
  }

  function closeHttpsModal() {
    setAckTrustCa(false);
    setHttpsPreview(null);
    setHttpsErr(null);
    setHttpsMsg(null);
  }

  return (
    <div className="space-y-4">
      <section className="rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
          <div className="flex flex-wrap items-center gap-2">
            <span className="inline-flex items-center gap-1.5 font-semibold">
              <Globe className="h-3.5 w-3.5" /> Local Domains (*.test)
            </span>
            <span className="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-300">
              <Lock className="h-2.5 w-2.5" /> HTTP-only (default)
            </span>
            {httpsStatus?.ca_cert_exists && (
              <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                <ShieldCheck className="h-2.5 w-2.5" /> Local CA Generated
              </span>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            {httpsStatus?.ca_cert_exists && (
              <button
                type="button"
                disabled={busy || httpsBusy}
                onClick={() => {
                  setAckRemoveCa(false);
                  setHttpsErr(null);
                  setHttpsMsg(null);
                  setShowRemoveCaModal(true);
                }}
                className="rounded border border-amber-300 bg-amber-50 px-2.5 py-0.5 text-[11px] font-medium text-amber-800 hover:bg-amber-100 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
              >
                Remove / Untrust CA…
              </button>
            )}
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setAckUac(false);
                onPreviewSync();
              }}
              className="rounded border border-slate-300 bg-white px-2.5 py-0.5 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:bg-slate-800 dark:hover:bg-slate-700"
            >
              Preview Hosts Sync…
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setAckUac(false);
                onPreviewRemoveAll();
              }}
              className="rounded border border-red-300 bg-red-50 px-2.5 py-0.5 text-[11px] font-medium text-red-800 hover:bg-red-100 disabled:opacity-50 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300"
            >
              Remove Managed Block…
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50 px-3 py-1.5 text-[10px] text-slate-600 dark:border-slate-800 dark:bg-slate-950 dark:text-slate-400">
          <span>
            Unelevated by default. Only LocalDev Studio&apos;s managed <code>*.test</code> marker
            block is modified via <code>localdev-helper.exe</code> after diff review &amp; UAC.
          </span>
          <label className="inline-flex cursor-pointer items-center gap-1">
            <input
              type="checkbox"
              checked={removeHostsOnDisable}
              onChange={(e) => setRemoveHostsOnDisable(e.target.checked)}
            />
            Preview hosts removal on disable (UAC)
          </label>
        </div>

        {domains.length === 0 ? (
          <p className="px-3 py-4 text-[11px] text-slate-500 dark:text-slate-400">
            No VirtualHost domains configured yet. Create a VirtualHost under{" "}
            <strong>Runtimes → Apache</strong> using an RFC 2606 <code>*.test</code> name, then
            preview and sync Windows <code>hosts</code> here.
          </p>
        ) : (
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {domains.map((d) => {
              const check = checkResults[d.id];
              return (
                <div key={d.id} className="space-y-1.5 px-3 py-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-semibold">{d.domain}</span>
                      <DomainBadge state={d.state} />
                      <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
                        {d.effective_url}
                      </code>
                      {d.php_runtime_id && (
                        <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
                          {d.php_runtime_id}
                        </code>
                      )}
                    </div>
                    <div className="flex flex-wrap items-center gap-1">
                      <label
                        className="mr-1 inline-flex cursor-pointer items-center gap-1 text-[10px] text-slate-500"
                        title="Only enable ::1 if Apache listens on IPv6"
                      >
                        <input
                          type="checkbox"
                          disabled={busy}
                          checked={d.include_ipv6}
                          onChange={(e) => onToggleIpv6(d.id, e.target.checked)}
                        />
                        ::1
                      </label>
                      <button
                        type="button"
                        disabled={busy || httpsBusy || !bridge}
                        onClick={() => openHttpsModal(d.domain)}
                        className="inline-flex items-center gap-1 rounded border border-emerald-300 bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-800 hover:bg-emerald-100 disabled:opacity-50 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300"
                      >
                        <Lock className="h-2.5 w-2.5" /> Enable Local HTTPS (.test)
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => onCheckResolution(d.id)}
                        className="inline-flex items-center gap-1 rounded border border-slate-300 px-1.5 py-0.5 text-[10px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
                      >
                        <RefreshCw className="h-2.5 w-2.5" /> Check
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() =>
                          onToggleVhost(
                            d.id,
                            !d.vhost_enabled,
                            d.vhost_enabled && removeHostsOnDisable,
                          )
                        }
                        className="rounded border border-slate-300 px-1.5 py-0.5 text-[10px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
                      >
                        {d.vhost_enabled ? "Disable" : "Enable"}
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => onRequestRemoveDomain(d)}
                        className="inline-flex items-center gap-0.5 rounded border border-red-300 px-1.5 py-0.5 text-[10px] text-red-700 dark:border-red-800 dark:text-red-300"
                      >
                        <Trash2 className="h-2.5 w-2.5" /> Remove…
                      </button>
                    </div>
                  </div>
                  <div className="font-mono text-[10px] text-slate-500">
                    docroot: {stripVerbatimPath(d.document_root)}
                  </div>
                  <div className="text-[10px] text-slate-600 dark:text-slate-400">
                    {d.state_detail}
                  </div>
                  {check && (
                    <div className="inline-flex items-center gap-1 text-[10px]">
                      {check.resolves && check.is_loopback_only ? (
                        <CheckCircle2 className="h-3 w-3 text-emerald-600" />
                      ) : (
                        <AlertTriangle className="h-3 w-3 text-amber-600" />
                      )}
                      <span>{check.detail}</span>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Hosts Backups */}
      {backups.length > 0 && (
        <section className="rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center gap-1.5 border-b border-slate-200 px-3 py-2 font-semibold dark:border-slate-800">
            <Archive className="h-3.5 w-3.5" /> Hosts Backups ({backups.length})
          </div>
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {backups.map((b) => (
              <div
                key={b.id}
                className="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5 text-[10px]"
              >
                <div>
                  <span className="font-mono">{stripVerbatimPath(b.file_path)}</span>{" "}
                  <span className="text-slate-400">({b.size_bytes} B)</span>
                </div>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    setAckUac(false);
                    onPreviewRestoreBackup(b.id);
                  }}
                  className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-amber-800 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
                >
                  Preview Restore…
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Hosts Diff Confirmation Modal */}
      {diffPreview && diffMode && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/70 p-4 backdrop-blur-sm"
          role="dialog"
          aria-modal="true"
          aria-labelledby="hosts-diff-title"
        >
          <div className="glass-card w-full max-w-2xl space-y-3 rounded-2xl border border-white/15 p-5 shadow-2xl">
            <h2 id="hosts-diff-title" className="text-sm font-semibold">
              {diffMode === "remove"
                ? "Remove LocalDev Managed Hosts Block?"
                : "Confirm Windows Hosts Diff Preview"}
            </h2>
            <p className="text-[11px] text-slate-600 dark:text-slate-300">
              Only lines inside LocalDev Studio&apos;s managed marker block are changed. All
              unrelated entries in <code>C:\Windows\System32\drivers\etc\hosts</code> are preserved
              byte-for-byte. A timestamped backup is saved first.
            </p>

            {diffPreview.conflicts.length > 0 && (
              <div className="space-y-1 rounded border border-red-300 bg-red-50 p-2 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
                <div className="inline-flex items-center gap-1 font-semibold">
                  <ShieldAlert className="h-3.5 w-3.5" /> External conflicts detected (Apply
                  blocked)
                </div>
                {diffPreview.conflicts.map((c) => (
                  <div key={`${c.domain}-${c.line_number}`} className="font-mono text-[10px]">
                    {c.detail}
                  </div>
                ))}
              </div>
            )}

            <pre className="max-h-56 overflow-auto rounded bg-slate-950 p-2.5 font-mono text-[10px] leading-relaxed text-slate-200">
              {diffPreview.has_changes
                ? diffPreview.diff_lines
                    .map((l) => {
                      const prefix = l.kind === "add" ? "+ " : l.kind === "remove" ? "- " : "  ";
                      return `${prefix}${l.text}`;
                    })
                    .join("\n")
                : "(No changes — managed hosts block is already in sync.)"}
            </pre>

            {diffPreview.has_changes && diffPreview.conflicts.length === 0 && (
              <label className="flex cursor-pointer items-center gap-2 text-[11px]">
                <input
                  type="checkbox"
                  checked={ackUac}
                  onChange={(e) => setAckUac(e.target.checked)}
                />
                <span>
                  I approve launching <code>localdev-helper.exe</code> via one Windows UAC prompt to
                  apply this exact diff.
                </span>
              </label>
            )}

            {diffPreview.conflicts.length > 0 && (
              <div className="flex items-center gap-1 text-[10px] text-red-700 dark:text-red-300">
                <XCircle className="h-3 w-3" /> Resolve conflicting unmanaged entries manually
                before applying.
              </div>
            )}

            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => {
                  setAckUac(false);
                  onCloseDiff();
                }}
                className="rounded border border-slate-300 px-3 py-1 text-xs hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={
                  busy ||
                  !ackUac ||
                  !diffPreview.has_changes ||
                  diffPreview.conflicts.length > 0
                }
                onClick={() => {
                  setAckUac(false);
                  onConfirmApplyDiff(diffPreview, diffMode);
                }}
                className="rounded bg-slate-900 px-3 py-1 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600"
              >
                {diffMode === "remove" ? "Remove Managed Block (UAC)" : "Apply via UAC"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Local HTTPS Opt-In Trust Preview Modal (F-09) */}
      {httpsPreview && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/70 p-4 backdrop-blur-sm"
          role="dialog"
          aria-modal="true"
          aria-labelledby="local-https-title"
        >
          <div className="glass-card w-full max-w-2xl space-y-3 rounded-2xl border border-white/15 p-5 shadow-2xl">
            <div className="flex items-start justify-between gap-2">
              <h2 id="local-https-title" className="inline-flex items-center gap-1.5 text-sm font-semibold">
                <Lock className="h-4 w-4 text-emerald-500" /> Enable Local HTTPS for {httpsPreview.domain}
              </h2>
              <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-300">
                Opt-In (HTTP-only default)
              </span>
            </div>

            <p className="text-[11px] text-slate-600 dark:text-slate-300">
              {httpsPreview.trust_store_impact}
            </p>

            {httpsStatus && !httpsStatus.openssl_available && (
              <div className="rounded border border-amber-300 bg-amber-50 p-2 text-[11px] text-amber-800 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200">
                <code>openssl.exe</code> was not detected in managed Apache/PHP runtimes or Git for
                Windows. You can stay on HTTP-only safely, or install/import Apache/PHP with OpenSSL.
              </div>
            )}

            <div className="divide-y divide-slate-200 rounded border border-slate-200 bg-slate-50 text-[11px] dark:divide-slate-800 dark:border-slate-800 dark:bg-slate-950">
              <div className="grid grid-cols-[140px_1fr] gap-2 px-3 py-1.5">
                <span className="text-slate-500">Target Domain</span>
                <code className="font-mono font-semibold">{httpsPreview.domain}</code>
              </div>
              <div className="grid grid-cols-[140px_1fr] gap-2 px-3 py-1.5">
                <span className="text-slate-500">CA Subject</span>
                <code className="font-mono">{httpsPreview.ca_subject}</code>
              </div>
              <div className="grid grid-cols-[140px_1fr] gap-2 px-3 py-1.5">
                <span className="text-slate-500">Certificate Store</span>
                <span>Windows Current User → Trusted Root Certification Authorities</span>
              </div>
              <div className="grid grid-cols-[140px_1fr] gap-2 px-3 py-1.5">
                <span className="text-slate-500">SHA-256 Fingerprint</span>
                <code className="break-all font-mono text-[10px]">
                  {httpsPreview.ca_sha256_fingerprint ??
                    "Not generated yet — click Generate CA & Leaf Cert first"}
                </code>
              </div>
              <div className="grid grid-cols-[140px_1fr] gap-2 px-3 py-1.5">
                <span className="text-slate-500">CA Cert Path</span>
                <code className="break-all font-mono text-[10px]">
                  {stripVerbatimPath(httpsPreview.ca_cert_path)}
                </code>
              </div>
            </div>

            <div className="space-y-1 text-[10px] text-slate-500">
              <div>
                Manual trust command: <code className="font-mono">{httpsPreview.manual_trust_command}</code>
              </div>
              <div>
                Manual remove command: <code className="font-mono">{httpsPreview.manual_remove_command}</code>
              </div>
            </div>

            {httpsErr && (
              <div className="rounded border border-red-300 bg-red-50 p-2 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
                {httpsErr}
              </div>
            )}
            {httpsMsg && (
              <div className="rounded border border-emerald-300 bg-emerald-50 p-2 text-[11px] text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200">
                {httpsMsg}
              </div>
            )}

            <label className="flex cursor-pointer items-center gap-2 text-[11px]">
              <input
                type="checkbox"
                checked={ackTrustCa}
                onChange={(e) => setAckTrustCa(e.target.checked)}
              />
              <span>
                I explicitly approve adding <strong>{httpsPreview.ca_subject}</strong> to my Windows
                Current User Trusted Root store.
              </span>
            </label>

            <div className="flex flex-wrap justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={closeHttpsModal}
                className="rounded border border-slate-300 px-3 py-1 text-xs hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={httpsBusy || (httpsStatus ? !httpsStatus.openssl_available : false)}
                onClick={() => {
                  setHttpsBusy(true);
                  setHttpsErr(null);
                  setHttpsMsg(null);
                  void generateLocalHttpsCert(httpsPreview.domain)
                    .then((updated) => {
                      setHttpsPreview(updated);
                      setHttpsMsg(
                        "Generated local Root CA and leaf certificate. Windows trust store was NOT modified yet.",
                      );
                      refreshHttpsStatus();
                    })
                    .catch((e) => setHttpsErr(formatError(e)))
                    .finally(() => setHttpsBusy(false));
                }}
                className="rounded border border-slate-300 bg-white px-3 py-1 text-xs font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:bg-slate-800"
              >
                Generate CA &amp; Leaf Cert
              </button>
              <button
                type="button"
                disabled={httpsBusy || !ackTrustCa || !httpsPreview.ca_cert_exists}
                onClick={() => {
                  setHttpsBusy(true);
                  setHttpsErr(null);
                  setHttpsMsg(null);
                  void manageLocalHttpsTrust(true, true)
                    .then((msg) => {
                      setHttpsMsg(msg);
                      setAckTrustCa(false);
                      refreshHttpsStatus();
                    })
                    .catch((e) => setHttpsErr(formatError(e)))
                    .finally(() => setHttpsBusy(false));
                }}
                className="rounded bg-emerald-700 px-3 py-1 text-xs font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
              >
                Confirm &amp; Trust CA
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Remove / Untrust Local CA Confirmation Modal */}
      {showRemoveCaModal && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/70 p-4 backdrop-blur-sm"
          role="dialog"
          aria-modal="true"
          aria-labelledby="untrust-ca-title"
        >
          <div className="glass-card w-full max-w-lg space-y-3 rounded-2xl border border-white/15 p-5 shadow-2xl">
            <h2 id="untrust-ca-title" className="text-sm font-semibold">
              Remove / Untrust LocalDev Studio Root CA?
            </h2>
            <p className="text-[11px] text-slate-600 dark:text-slate-300">
              Runs <code>certutil -user -delstore Root &quot;LocalDev Studio Local CA&quot;</code>{" "}
              to remove the local dev CA from your Windows Current User Trusted Root store and
              return browsers to HTTP-only trust defaults.
            </p>
            {httpsErr && (
              <div className="rounded border border-red-300 bg-red-50 p-2 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
                {httpsErr}
              </div>
            )}
            {httpsMsg && (
              <div className="rounded border border-emerald-300 bg-emerald-50 p-2 text-[11px] text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200">
                {httpsMsg}
              </div>
            )}
            <label className="flex cursor-pointer items-center gap-2 text-[11px]">
              <input
                type="checkbox"
                checked={ackRemoveCa}
                onChange={(e) => setAckRemoveCa(e.target.checked)}
              />
              <span>Confirm removing LocalDev Studio Local CA from Current User Root store.</span>
            </label>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => {
                  setAckRemoveCa(false);
                  setShowRemoveCaModal(false);
                }}
                className="rounded border border-slate-300 px-3 py-1 text-xs hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={httpsBusy || !ackRemoveCa}
                onClick={() => {
                  setHttpsBusy(true);
                  setHttpsErr(null);
                  setHttpsMsg(null);
                  void manageLocalHttpsTrust(false, true)
                    .then((msg) => {
                      setHttpsMsg(msg);
                      setAckRemoveCa(false);
                      refreshHttpsStatus();
                    })
                    .catch((e) => setHttpsErr(formatError(e)))
                    .finally(() => setHttpsBusy(false));
                }}
                className="rounded bg-amber-700 px-3 py-1 text-xs font-medium text-white hover:bg-amber-800 disabled:opacity-50"
              >
                Remove / Untrust CA
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
