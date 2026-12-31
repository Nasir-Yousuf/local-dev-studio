import { useState } from "react";
import {
  Activity,
  AlertTriangle,
  Archive,
  CheckCircle2,
  ExternalLink,
  Play,
  ShieldAlert,
  Square,
  XCircle,
} from "lucide-react";
import {
  exportSupportBundle,
  previewSupportBundle,
  type SupportBundlePreview,
  type SupportBundleResult,
} from "../../api/tools";
import { formatError, stripVerbatimPath } from "../../utils/format";
import {
  HelperStatusBadge,
  RuntimeReadinessBadge,
} from "../onboarding/OnboardingWizard";
import type {
  DoctorSnapshot,
  OnboardingStatus,
  PortConflictReport,
  PrerequisiteState,
  StackOperationReport,
  StackStatus,
} from "../../types/ipc";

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

interface DoctorViewProps {
  bridgeAvailable: boolean;
  loading: boolean;
  doctor: DoctorSnapshot | null;
  onboardingStatus: OnboardingStatus | null;
  stackStatus: StackStatus | null;
  lastStackReport: StackOperationReport | null;
  onManageRuntimes: () => void;
  onOpenWizard: () => void;
  onStartAll: () => void;
  onStopAll: () => void;
  onRequestPortChange: (conflict: PortConflictReport) => void;
  onOpenOfficialUrl: (label: string, url: string) => void;
  showTechnicalDetails?: boolean;
}

export function DoctorView({
  bridgeAvailable,
  loading,
  doctor,
  onboardingStatus,
  stackStatus,
  lastStackReport,
  onManageRuntimes,
  onOpenWizard,
  onStartAll,
  onStopAll,
  onRequestPortChange,
  onOpenOfficialUrl,
  showTechnicalDetails = false,
}: DoctorViewProps) {
  const [bundlePreview, setBundlePreview] = useState<SupportBundlePreview | null>(null);
  const [bundleResult, setBundleResult] = useState<SupportBundleResult | null>(null);
  const [bundleErr, setBundleErr] = useState<string | null>(null);
  const [showDevChecks, setShowDevChecks] = useState(false);

  const visiblePrereqs =
    showTechnicalDetails || showDevChecks
      ? doctor?.prerequisites ?? []
      : (doctor?.prerequisites ?? []).filter((c) => c.id !== "msvc_build_tools");
  const hasHiddenDevCheck =
    !showTechnicalDetails &&
    !showDevChecks &&
    (doctor?.prerequisites ?? []).some((c) => c.id === "msvc_build_tools");

  if (!doctor) {
    return (
      <div className="glass-card rounded-2xl p-6 text-center text-xs text-slate-600 dark:text-slate-300">
        <Activity className="mx-auto mb-2 h-6 w-6 text-emerald-500 dark:text-cyan-400" />
        <div className="font-semibold text-slate-900 dark:text-white">System Doctor Ready</div>
        <p className="mt-1 text-slate-500 dark:text-slate-400">
          Launch inside the LocalDev Studio desktop app to inspect Windows prerequisites, ports, and helper status.
        </p>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {onboardingStatus && (
        <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
            <span className="text-xs font-semibold">Setup, Helper &amp; Runtime Readiness</span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={onManageRuntimes}
                className="rounded border border-slate-300 px-2 py-0.5 text-[11px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800 cursor-pointer"
              >
                Manage Runtimes
              </button>
              <button
                type="button"
                onClick={onOpenWizard}
                className="rounded border border-slate-300 px-2 py-0.5 text-[11px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800 cursor-pointer"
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
            {showTechnicalDetails && (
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
            )}
          </div>
        </section>
      )}

      <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
          <span className="text-xs font-semibold">Managed Stack Status</span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={loading || !bridgeAvailable}
              onClick={onStartAll}
              className="inline-flex items-center gap-1 rounded border border-emerald-300 bg-emerald-50 px-2.5 py-0.5 text-[11px] font-medium text-emerald-800 hover:bg-emerald-100 disabled:opacity-50 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300 cursor-pointer"
            >
              <Play className="h-3 w-3" /> Start All
            </button>
            <button
              type="button"
              disabled={loading || !bridgeAvailable}
              onClick={onStopAll}
              className="inline-flex items-center gap-1 rounded border border-red-300 bg-red-50 px-2.5 py-0.5 text-[11px] font-medium text-red-800 hover:bg-red-100 disabled:opacity-50 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300 cursor-pointer"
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
                {showTechnicalDetails && stackStatus?.mysql_pid
                  ? ` · PID ${stackStatus.mysql_pid}`
                  : ""}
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
                {showTechnicalDetails && stackStatus?.apache_pid
                  ? ` · PID ${stackStatus.apache_pid}`
                  : ""}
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
            {showTechnicalDetails && (
              <div className="mt-1 space-y-0.5 font-mono">
                {lastStackReport.steps.map((s) => (
                  <div key={s.step}>
                    [{s.succeeded ? "OK" : "FAIL"}] {s.step}: {stripVerbatimPath(s.detail)}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </section>

      {!doctor.is_loopback_bind && (
        <div className="flex items-start gap-2 rounded border border-red-300 bg-red-50 p-3 text-xs text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
          <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0" />
          <span>
            Services are not bound strictly to loopback (127.0.0.1). Exposing dev services on a LAN or public Wi-Fi increases security risk.
          </span>
        </div>
      )}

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
                    onClick={() => onRequestPortChange(conflict)}
                    className="rounded border border-slate-300 px-2 py-1 text-[11px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800 cursor-pointer"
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
                      {owner.process_name ? owner.process_name : "External process"}
                      {showTechnicalDetails ? ` · PID ${owner.pid}` : ""}
                      {showTechnicalDetails && owner.executable_path
                        ? ` · ${stripVerbatimPath(owner.executable_path)}`
                        : ""}
                    </div>
                  ))}
                </div>
              )}
            </div>
          ))}
        </div>
      </section>

      <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div className="border-b border-slate-200 px-3 py-2 text-xs font-semibold dark:border-slate-800">
          Windows &amp; Toolchain Prerequisites
        </div>
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {visiblePrereqs.map((check) => (
            <div key={check.id} className="px-3 py-2.5 text-xs">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="font-medium">{check.label}</span>
                  {check.detected_version && showTechnicalDetails && (
                    <code className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      {check.detected_version}
                    </code>
                  )}
                </div>
                <StatusBadge state={check.state} />
              </div>
              <p className="mt-1 text-[11px] text-slate-600 dark:text-slate-400">
                {stripVerbatimPath(check.detail)}
              </p>
              {check.instructions && (
                <p className="mt-1 text-[11px] text-slate-700 dark:text-slate-300">
                  {check.instructions}
                </p>
              )}
              {check.official_url && (
                <button
                  type="button"
                  onClick={() => onOpenOfficialUrl(check.label, check.official_url!)}
                  className="mt-1.5 inline-flex items-center gap-1 text-[11px] font-medium text-sky-700 hover:underline dark:text-sky-400 cursor-pointer"
                >
                  <ExternalLink className="h-3 w-3" /> Open official Microsoft page
                </button>
              )}
            </div>
          ))}
        </div>
        {(hasHiddenDevCheck || (!showTechnicalDetails && showDevChecks)) && (
          <div className="border-t border-slate-200 px-3 py-2 dark:border-slate-800">
            <button
              type="button"
              onClick={() => setShowDevChecks((v) => !v)}
              className="text-[11px] font-medium text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200 cursor-pointer"
            >
              {showDevChecks
                ? "Hide developer / source-build checks ▴"
                : "Show Details (developer / source-build checks) ▾"}
            </button>
          </div>
        )}
      </section>

      <section className="rounded border border-slate-200 bg-white px-3 py-2.5 text-xs dark:border-slate-800 dark:bg-slate-900">
        <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2">
          <span className="font-semibold">Storage Separation &amp; Support Bundle</span>
          <button
            type="button"
            disabled={!bridgeAvailable}
            onClick={() => {
              setBundleErr(null);
              void previewSupportBundle()
                .then(setBundlePreview)
                .catch((e) => setBundleErr(formatError(e)));
            }}
            className="ld-btn px-2.5 py-1 text-[11px]"
          >
            <Archive className="h-3 w-3" /> Export Support Bundle (.zip)
          </button>
        </div>
        {bundleErr && (
          <div className="mb-2 rounded border border-rose-400/30 bg-rose-500/10 p-2 text-[11px] text-rose-700 dark:text-rose-200">
            {bundleErr}
          </div>
        )}
        {bundlePreview && (
          <div className="mb-2 space-y-2 rounded border border-sky-300 bg-sky-50 p-2.5 text-[11px] dark:border-sky-800 dark:bg-sky-950/40">
            <div className="font-semibold">Support Bundle Preview (Zero Secrets Guaranteed)</div>
            <ul className="list-disc pl-4 space-y-0.5">
              {bundlePreview.included_files.map((f) => (
                <li key={f}>{f}</li>
              ))}
            </ul>
            <div className="text-[10.5px] text-slate-600 dark:text-slate-300">
              {bundlePreview.guarantees.join(" ")}
            </div>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => {
                  void exportSupportBundle()
                    .then((res) => {
                      setBundleResult(res);
                      setBundlePreview(null);
                    })
                    .catch((e) => setBundleErr(formatError(e)));
                }}
                className="ld-btn-primary px-2.5 py-1 text-[11px]"
              >
                Save Redacted .zip
              </button>
              <button
                type="button"
                onClick={() => setBundlePreview(null)}
                className="ld-btn px-2.5 py-1 text-[11px]"
              >
                Cancel
              </button>
            </div>
          </div>
        )}
        {bundleResult && (
          <div className="mb-2 rounded border border-emerald-400/30 bg-emerald-500/10 p-2 text-[11px] text-emerald-800 dark:text-emerald-200">
            Saved support bundle ({bundleResult.size_bytes} bytes):{" "}
            <code className="font-mono">{stripVerbatimPath(bundleResult.zip_path)}</code>
          </div>
        )}
        <dl className="grid grid-cols-[120px_1fr] gap-y-1 text-[11px]">
          <dt className="text-slate-500">Data Root</dt>
          <dd className="font-mono">{stripVerbatimPath(doctor.data_root)}</dd>
          {showTechnicalDetails && (
            <>
              <dt className="text-slate-500">App Metadata</dt>
              <dd className="font-mono">{stripVerbatimPath(doctor.metadata_dir)}</dd>
              <dt className="text-slate-500">App Logs</dt>
              <dd className="font-mono">{stripVerbatimPath(doctor.app_logs_dir)}</dd>
            </>
          )}
        </dl>
        {(doctor.path_warnings.has_spaces ||
          doctor.path_warnings.in_program_files ||
          doctor.path_warnings.exceeds_recommended_length) && (
          <p className="mt-2 text-[11px] text-amber-700 dark:text-amber-300">
            Warning: Data root contains spaces, exceeds 64 chars, or is under Program Files. Prefer a short path like C:\LocalDev.
          </p>
        )}
      </section>
    </div>
  );
}
