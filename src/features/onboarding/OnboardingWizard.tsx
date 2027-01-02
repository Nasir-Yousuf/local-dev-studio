import { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FolderOpen,
  FolderSearch,
  ShieldAlert,
  XCircle,
} from "lucide-react";
import type {
  DataRootInspection,
  HelperStatus,
  OnboardingStatus,
  RuntimeReadinessState,
} from "../../types/ipc";

export interface BundledStepProgress {
  step: number;
  total: number;
  label: string;
  status: string;
  detail: string;
}

interface OnboardingWizardProps {
  open: boolean;
  initialStep?: 1 | 2 | 3 | 4;
  status: OnboardingStatus;
  busy: boolean;
  error: string | null;
  canClose: boolean;
  bundledProgress?: BundledStepProgress[];
  bundledError?: { errors: string[]; remediation: string } | null;
  onRetryBundled?: () => void;
  onCreateFirstSqliteProject?: () => void;
  onInspectPath: (path: string) => Promise<DataRootInspection>;
  onPickFolder: () => Promise<string | null>;
  onOpenOfficialUrl: (label: string, url: string) => void;
  onComplete: (dataRoot: string, useExisting: boolean) => Promise<void>;
  onClose: () => void;
}

export function HelperStatusBadge({ status }: { status: HelperStatus }) {
  if (status.state === "ready") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-3 w-3" /> Ready ({status.detected_version})
      </span>
    );
  }
  if (status.state === "incompatible_version") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-3 w-3" /> Version mismatch
      </span>
    );
  }
  if (status.state === "invalid_binary") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-red-50 px-1.5 py-0.5 text-[11px] font-medium text-red-700 dark:bg-red-950/60 dark:text-red-300">
        <ShieldAlert className="h-3 w-3" /> Invalid binary
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
      <XCircle className="h-3 w-3" /> Missing
    </span>
  );
}

export function RuntimeReadinessBadge({ state }: { state: RuntimeReadinessState }) {
  if (state === "ready") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-3 w-3" /> Ready
      </span>
    );
  }
  if (state === "incomplete") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-red-50 px-1.5 py-0.5 text-[11px] font-medium text-red-700 dark:bg-red-950/60 dark:text-red-300">
        <AlertTriangle className="h-3 w-3" /> Incomplete
      </span>
    );
  }
  if (state === "warning") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-3 w-3" /> Attention
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
      Not installed
    </span>
  );
}

const STEP_LABELS: Record<1 | 2 | 3 | 4, string> = {
  1: "1. System Check",
  2: "2. Data Root",
  3: "3. Runtimes",
  4: "4. Finish",
};

export function OnboardingWizard({
  open,
  initialStep = 1,
  status,
  busy,
  error,
  canClose,
  bundledProgress = [],
  bundledError = null,
  onRetryBundled,
  onCreateFirstSqliteProject,
  onInspectPath,
  onPickFolder,
  onOpenOfficialUrl,
  onComplete,
  onClose,
}: OnboardingWizardProps) {
  const [step, setStep] = useState<1 | 2 | 3 | 4>(initialStep);
  const [rootInput, setRootInput] = useState(status.data_root);
  const [inspection, setInspection] = useState<DataRootInspection>(status.data_root_inspection);
  const [useExisting, setUseExisting] = useState(status.existing_root_detected);
  const [inspecting, setInspecting] = useState(false);

  useEffect(() => {
    if (!open) return;
    setStep(initialStep);
    setRootInput(status.data_root);
    setInspection(status.data_root_inspection);
    setUseExisting(status.existing_root_detected);
  }, [open, initialStep, status.data_root, status.data_root_inspection, status.existing_root_detected]);

  if (!open) return null;

  const existingFound = inspection.has_marker || inspection.has_existing_layout;
  const pathBlocked =
    !inspection.valid ||
    Boolean(inspection.marker_error) ||
    (useExisting && !inspection.is_directory);

  async function handleInspect(targetPath: string) {
    setInspecting(true);
    try {
      const res = await onInspectPath(targetPath);
      setInspection(res);
      setUseExisting(res.has_marker || res.has_existing_layout);
    } finally {
      setInspecting(false);
    }
  }

  async function handleBrowse() {
    const picked = await onPickFolder();
    if (!picked) return;
    setRootInput(picked);
    await handleInspect(picked);
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/65 p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="onboarding-title"
    >
      <div className="glass-card flex max-h-[90vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-[var(--ld-border)] text-xs text-[var(--ld-text)] shadow-2xl">
        {/* Header */}
        <div className="border-b border-[var(--ld-border)] bg-[var(--ld-bg-sidebar)] px-5 py-4">
          <div className="flex items-center justify-between gap-2">
            <div>
              <h2 id="onboarding-title" className="text-sm font-semibold text-[var(--ld-text)]">
                Welcome to LocalDev Studio Setup
              </h2>
              <p className="mt-0.5 text-[11px] text-[var(--ld-text-secondary)]">
                v{status.app_version} · Core runtimes (PHP, Composer, MySQL 8.4 LTS, phpMyAdmin) are pre-bundled offline · Windows PATH is never modified
              </p>
            </div>
            {canClose && (
              <button
                type="button"
                onClick={onClose}
                disabled={busy}
                className="rounded border border-slate-300 px-2 py-1 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                Close
              </button>
            )}
          </div>

          <div className="mt-3 grid grid-cols-4 gap-1.5">
            {([1, 2, 3, 4] as const).map((s) => (
              <button
                key={s}
                type="button"
                onClick={() => setStep(s)}
                disabled={busy}
                className={`rounded-xl border px-2 py-1.5 text-center text-[11px] font-medium transition cursor-pointer ${
                  step === s
                    ? "nav-pill-active border-blue-200 dark:border-blue-500/40"
                    : "border-[var(--ld-border)] bg-[var(--ld-bg-card)] text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)] hover:text-[var(--ld-text)]"
                }`}
              >
                {STEP_LABELS[s]}
              </button>
            ))}
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 space-y-3 overflow-y-auto p-4">
          {error && (
            <div className="rounded border border-red-300 bg-red-50 p-2.5 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
              {error}
            </div>
          )}

          {step === 1 && (
            <div className="space-y-3">
              <p className="text-slate-600 dark:text-slate-300">
                Review your Windows environment before choosing your persistent Data Root. You can continue using LocalDev Studio even when optional runtimes are missing.
              </p>

              {/* Elevated Helper Verification */}
              <div className="rounded border border-slate-200 p-3 dark:border-slate-700">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-semibold">Elevated Helper (localdev-helper.exe)</span>
                  <HelperStatusBadge status={status.helper} />
                </div>
                <p className="mt-1 text-[11px] text-slate-600 dark:text-slate-300">
                  {status.helper.message}
                </p>
                {status.helper.remediation && (
                  <p className="mt-1 text-[11px] text-amber-700 dark:text-amber-300">
                    {status.helper.remediation}
                  </p>
                )}
              </div>

              {/* Prerequisites */}
              <div className="rounded border border-slate-200 dark:border-slate-700">
                <div className="border-b border-slate-200 px-3 py-2 font-semibold dark:border-slate-700">
                  System Prerequisites
                </div>
                <div className="divide-y divide-slate-200 dark:divide-slate-800">
                  {status.prerequisites
                    .filter((p) => p.id !== "msvc_build_tools")
                    .map((p) => (
                      <div key={p.id} className="px-3 py-2">
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex items-center gap-2">
                            <span className="font-medium">{p.label}</span>
                            {p.detected_version && (
                              <code className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] dark:bg-slate-800">
                                {p.detected_version}
                              </code>
                            )}
                          </div>
                          {p.state === "ready" ? (
                            <span className="text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
                              Ready
                            </span>
                          ) : p.state === "warning" ? (
                            <span className="text-[11px] font-medium text-amber-700 dark:text-amber-300">
                              Warning
                            </span>
                          ) : (
                            <span className="text-[11px] font-medium text-red-700 dark:text-red-300">
                              Missing
                            </span>
                          )}
                        </div>
                        <p className="mt-0.5 text-[11px] text-slate-600 dark:text-slate-400">
                          {p.detail}
                        </p>
                        {p.official_url && (
                          <button
                            type="button"
                            onClick={() => onOpenOfficialUrl(p.label, p.official_url!)}
                            className="mt-1 inline-flex items-center gap-1 text-[11px] font-medium text-sky-700 hover:underline dark:text-sky-400"
                          >
                            <ExternalLink className="h-3 w-3" /> Official Microsoft download page
                          </button>
                        )}
                      </div>
                    ))}
                </div>
              </div>

              {/* Ports summary */}
              <div className="rounded border border-slate-200 px-3 py-2 dark:border-slate-700">
                <div className="font-semibold">Default Service Ports</div>
                <div className="mt-1 flex flex-wrap gap-3 text-[11px]">
                  {status.port_conflicts.map((c) => (
                    <span key={c.service}>
                      <span className="capitalize font-medium">{c.service}</span> :{c.configured_port}{" "}
                      {c.in_use ? (
                        <span className="text-amber-700 dark:text-amber-300">
                          (in use externally — you can switch to :{c.suggested_port} in System Doctor)
                        </span>
                      ) : (
                        <span className="text-emerald-700 dark:text-emerald-300">(available)</span>
                      )}
                    </span>
                  ))}
                </div>
              </div>
            </div>
          )}

          {step === 2 && (
            <div className="space-y-3">
              <p className="text-slate-600 dark:text-slate-300">
                Your <strong>Data Root</strong> stores projects, MySQL databases, imported runtimes, configs, and backups. It lives separately from the application installer and metadata, and is <strong>never deleted on uninstall</strong>.
              </p>

              <div className="space-y-1.5">
                <label htmlFor="onboarding-data-root" className="block font-medium">
                  Data Root Directory
                </label>
                <div className="flex gap-2">
                  <input
                    id="onboarding-data-root"
                    type="text"
                    value={rootInput}
                    onChange={(e) => setRootInput(e.target.value)}
                    placeholder="C:\LocalDev"
                    className="min-w-0 flex-1 rounded border border-slate-300 bg-white px-2 py-1.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
                  />
                  <button
                    type="button"
                    disabled={busy || inspecting}
                    onClick={() => void handleBrowse()}
                    className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1.5 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
                  >
                    <FolderOpen className="h-3.5 w-3.5" /> Browse…
                  </button>
                  <button
                    type="button"
                    disabled={busy || inspecting || !rootInput.trim()}
                    onClick={() => void handleInspect(rootInput)}
                    className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1.5 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
                  >
                    <FolderSearch className="h-3.5 w-3.5" /> Inspect
                  </button>
                </div>
              </div>

              {/* Validation Error */}
              {!inspection.valid && inspection.validation_error && (
                <div className="rounded border border-red-300 bg-red-50 p-2.5 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
                  <strong>Invalid Data Root:</strong> {inspection.validation_error}
                </div>
              )}

              {/* Corrupt Marker Error */}
              {inspection.marker_error && (
                <div className="rounded border border-red-300 bg-red-50 p-2.5 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
                  <strong>Marker error:</strong> {inspection.marker_error} LocalDev Studio will never overwrite a corrupt <code>.localdev-root.json</code>.
                </div>
              )}

              {/* Existing Data Root Banner */}
              {inspection.valid && !inspection.marker_error && existingFound && (
                <div className="rounded border border-sky-300 bg-sky-50 p-3 text-[11px] text-sky-900 dark:border-sky-800 dark:bg-sky-950/40 dark:text-sky-200">
                  <div className="font-semibold">Existing LocalDev Data Root Detected</div>
                  <p className="mt-1">
                    {inspection.marker
                      ? `Found .localdev-root.json (Root ID: ${inspection.marker.root_id.slice(0, 8)}…, created by v${inspection.marker.app_version}).`
                      : `Found existing LocalDev folders: ${inspection.detected_subdirs.join(", ")}.`}
                  </p>
                  <label className="mt-2 flex items-center gap-2 font-medium">
                    <input
                      type="checkbox"
                      checked={useExisting}
                      onChange={(e) => setUseExisting(e.target.checked)}
                    />
                    Use existing Data Root and rescan runtimes (preserves all files & projects)
                  </label>
                </div>
              )}

              {/* Missing folder warning if user picked Use Existing */}
              {inspection.valid && !inspection.marker_error && !existingFound && !inspection.is_directory && (
                <div className="rounded border border-slate-200 bg-slate-50 p-2.5 text-[11px] text-slate-700 dark:border-slate-700 dark:bg-slate-950 dark:text-slate-300">
                  Folder does not exist yet. Completing setup will create the standard LocalDev directory layout and <code>.localdev-root.json</code> marker here.
                </div>
              )}

              {/* Path Warnings */}
              {(inspection.warnings.has_spaces ||
                inspection.warnings.exceeds_recommended_length ||
                inspection.warnings.in_program_files) && (
                <div className="rounded border border-amber-300 bg-amber-50 p-2.5 text-[11px] text-amber-800 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200">
                  <strong>Path recommendation:</strong>{" "}
                  {[
                    inspection.warnings.has_spaces && "contains spaces",
                    inspection.warnings.exceeds_recommended_length && "exceeds 64 characters",
                    inspection.warnings.in_program_files && "inside Program Files",
                  ]
                    .filter(Boolean)
                    .join(", ")}
                  . Short space-free paths like <code>C:\LocalDev</code> work most reliably with Apache, PHP, and MySQL.
                </div>
              )}

              <div className="rounded border border-slate-200 p-2.5 text-[11px] text-slate-600 dark:border-slate-700 dark:text-slate-400">
                <div><strong>App Metadata:</strong> <code className="font-mono">{status.metadata_dir}</code> (replaceable SQLite index)</div>
                <div className="mt-1"><strong>User Data Root:</strong> <code className="font-mono">{rootInput || status.data_root}</code> (projects, databases, runtimes, backups)</div>
              </div>
            </div>
          )}

          {step === 3 && (
            <div className="space-y-3">
              <p className="text-slate-600 dark:text-slate-300">
                LocalDev Studio pre-bundles standalone verified archives for <strong>PHP 8.4 LTS</strong>,{" "}
                <strong>Composer</strong>, <strong>Mozilla CA Bundle</strong>,{" "}
                <strong>MySQL 8.4 LTS (GPLv2)</strong>, and <strong>phpMyAdmin (GPLv2)</strong> so
                you can start immediately with zero downloads. <strong>Apache 2.4 + mod_fcgid</strong>{" "}
                remains optional via guided official import in <strong>Runtimes</strong>.
              </p>

              <div className="divide-y divide-slate-200 rounded border border-slate-200 dark:divide-slate-800 dark:border-slate-700">
                {status.runtimes.map((rt) => (
                  <div key={rt.kind} className="px-3 py-2.5">
                    <div className="flex items-center justify-between gap-2">
                      <div>
                        <span className="font-medium">{rt.label}</span>
                        <span className="ml-2 text-[10px] text-slate-500">{rt.required_for}</span>
                      </div>
                      <RuntimeReadinessBadge state={rt.state} />
                    </div>
                    <p className="mt-0.5 text-[11px] text-slate-600 dark:text-slate-400">
                      {rt.active_label ? `${rt.active_label} · ` : ""}
                      {rt.detail}
                    </p>
                    {rt.remediation && (
                      <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                        Next step: {rt.remediation}
                      </p>
                    )}
                  </div>
                ))}
                <div className="px-3 py-2.5">
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <span className="font-medium">CA Certificate Bundle (cacert.pem)</span>
                      <span className="ml-2 text-[10px] text-slate-500">HTTPS verification for Composer/curl</span>
                    </div>
                    <RuntimeReadinessBadge state={status.ca_bundle.state} />
                  </div>
                  <p className="mt-0.5 text-[11px] text-slate-600 dark:text-slate-400">
                    {status.ca_bundle.detail}
                  </p>
                </div>
              </div>

              {status.detected_archives_count > 0 && (
                <div className="rounded border border-emerald-300 bg-emerald-50 p-2.5 text-[11px] text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200">
                  Detected {status.detected_archives_count} downloaded archive(s) inside your cache downloads folder. Open <strong>Runtimes</strong> after setup to verify and import them.
                </div>
              )}
            </div>
          )}

          {step === 4 && (
            <div className="space-y-3">
              <p className="text-slate-600 dark:text-slate-300">
                Review your setup summary before initializing LocalDev Studio. Existing projects, databases, and runtime files are never overwritten.
              </p>

              <dl className="grid grid-cols-[140px_1fr] gap-y-1.5 rounded border border-slate-200 p-3 text-[11px] dark:border-slate-700">
                <dt className="text-slate-500">Data Root</dt>
                <dd className="font-mono break-all">{rootInput}</dd>
                <dt className="text-slate-500">Setup Mode</dt>
                <dd>
                  {useExisting
                    ? "Use existing Data Root & rescan .localdev-runtime.json markers"
                    : "Initialize layout & write .localdev-root.json if absent"}
                </dd>
                <dt className="text-slate-500">Helper Binary</dt>
                <dd><HelperStatusBadge status={status.helper} /></dd>
                <dt className="text-slate-500">Runtimes Ready</dt>
                <dd>
                  {status.runtimes.filter((r) => r.state === "ready").length} of{" "}
                  {status.runtimes.length} managed
                </dd>
              </dl>

              {status.helper.state !== "ready" && (
                <div className="rounded border border-amber-300 bg-amber-50 p-2.5 text-[11px] text-amber-800 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200">
                  <strong>Note:</strong> {status.helper.message} Elevated hosts-file updates will stay disabled until resolved. All non-privileged features remain available.
                </div>
              )}

              {bundledProgress.length > 0 && (
                <div className="space-y-1.5 rounded border border-slate-200 p-2.5 text-[11px] dark:border-slate-700" aria-live="polite">
                  <div className="font-semibold">Core Runtime Provisioning Progress</div>
                  {bundledProgress.map((p) => (
                    <div key={`${p.step}-${p.label}`} className="flex items-center justify-between gap-2">
                      <span>
                        {p.step}/{p.total} · {p.label}
                      </span>
                      <span
                        className={
                          p.status === "done" || p.status === "skipped"
                            ? "text-emerald-700 dark:text-emerald-300"
                            : p.status === "error"
                              ? "text-rose-700 dark:text-rose-300"
                              : "text-sky-700 dark:text-sky-300"
                        }
                      >
                        {p.detail}
                      </span>
                    </div>
                  ))}
                </div>
              )}

              {bundledError && (
                <div role="alert" className="rounded border border-red-300 bg-red-50 p-2.5 text-[11px] text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200">
                  <div className="font-semibold">Bundled setup reported error(s)</div>
                  <ul className="mt-1 list-disc pl-4">
                    {bundledError.errors.map((e, i) => (
                      <li key={`${i}-${e.slice(0, 12)}`}>{e}</li>
                    ))}
                  </ul>
                  {onRetryBundled && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={onRetryBundled}
                      className="mt-2 rounded bg-red-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-red-800 disabled:opacity-50 cursor-pointer"
                    >
                      Retry Setup
                    </button>
                  )}
                </div>
              )}

              {onCreateFirstSqliteProject && (
                <div className="rounded border border-emerald-300 bg-emerald-50 p-3 text-[11px] text-emerald-900 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200">
                  <div className="font-semibold">Ready to build right away?</div>
                  <p className="mt-0.5">
                    Skip MySQL/Apache for now and launch a Laravel project immediately with SQLite.
                  </p>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={onCreateFirstSqliteProject}
                    className="mt-2 rounded bg-emerald-700 px-3 py-1.5 text-[11px] font-semibold text-white hover:bg-emerald-800 disabled:opacity-50 cursor-pointer"
                  >
                    Create Your First Laravel Project (Instant SQLite)
                  </button>
                </div>
              )}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between border-t border-[var(--ld-border)] bg-[var(--ld-bg-sidebar)] px-5 py-3">
          <button
            type="button"
            disabled={busy || step === 1}
            onClick={() => setStep((prev) => (prev > 1 ? ((prev - 1) as 1 | 2 | 3 | 4) : 1))}
            className="rounded border border-slate-300 px-3 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-40 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            Back
          </button>

          <div className="flex items-center gap-2">
            {step < 4 ? (
              <button
                type="button"
                disabled={busy || (step === 2 && pathBlocked)}
                onClick={() => setStep((prev) => (prev < 4 ? ((prev + 1) as 1 | 2 | 3 | 4) : 4))}
                className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600 dark:hover:bg-sky-500"
              >
                Next
              </button>
            ) : (
              <button
                type="button"
                disabled={busy || pathBlocked}
                onClick={() => void onComplete(rootInput.trim(), useExisting)}
                className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600 dark:hover:bg-sky-500"
              >
                {busy
                  ? "Saving…"
                  : useExisting
                    ? "Use Existing Data Root & Open Studio"
                    : "Initialize & Open Studio"}
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
