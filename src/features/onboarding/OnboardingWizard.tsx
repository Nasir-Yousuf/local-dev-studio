import { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Circle,
  ExternalLink,
  FolderOpen,
  Loader2,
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
  initialStep?: 1 | 2;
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
      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-3 w-3" /> Ready ({status.detected_version})
      </span>
    );
  }
  if (status.state === "incompatible_version") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-3 w-3" /> Version mismatch
      </span>
    );
  }
  if (status.state === "invalid_binary") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-red-50 px-2 py-0.5 text-[11px] font-medium text-red-700 dark:bg-red-950/60 dark:text-red-300">
        <ShieldAlert className="h-3 w-3" /> Invalid binary
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
      <XCircle className="h-3 w-3" /> Missing
    </span>
  );
}

export function RuntimeReadinessBadge({ state }: { state: RuntimeReadinessState }) {
  if (state === "ready") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-3 w-3" /> Ready
      </span>
    );
  }
  if (state === "incomplete") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-red-50 px-2 py-0.5 text-[11px] font-medium text-red-700 dark:bg-red-950/60 dark:text-red-300">
        <AlertTriangle className="h-3 w-3" /> Incomplete
      </span>
    );
  }
  if (state === "warning") {
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-3 w-3" /> Attention
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
      Optional
    </span>
  );
}

const BUNDLED_CHECKLIST: { id: string; label: string; match: RegExp }[] = [
  { id: "php", label: "PHP 8.4", match: /php(?!myadmin)/i },
  { id: "composer", label: "Composer", match: /composer/i },
  { id: "nginx", label: "Nginx", match: /nginx/i },
  { id: "mysql", label: "MySQL 8.4", match: /mysql/i },
  { id: "phpmyadmin", label: "phpMyAdmin", match: /phpmyadmin/i },
  { id: "ca", label: "SSL Certs", match: /ca\s*bundle|cacert|ssl|cert/i },
];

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
  const corePrereqs = status.prerequisites.filter((p) => p.id !== "msvc_build_tools");
  const hasPrereqIssue =
    status.helper.state !== "ready" ||
    corePrereqs.some((p) => p.state !== "ready");

  const [step, setStep] = useState<1 | 2>(initialStep);
  const [rootInput, setRootInput] = useState(status.data_root);
  const [inspection, setInspection] = useState<DataRootInspection>(status.data_root_inspection);
  const [useExisting, setUseExisting] = useState(status.existing_root_detected);
  const [inspecting, setInspecting] = useState(false);
  const [checksOpen, setChecksOpen] = useState(hasPrereqIssue);
  const [setupDone, setSetupDone] = useState(false);

  useEffect(() => {
    if (!open) return;
    setStep(initialStep);
    setRootInput(status.data_root);
    setInspection(status.data_root_inspection);
    setUseExisting(status.existing_root_detected);
    setChecksOpen(hasPrereqIssue);
    setSetupDone(false);
  }, [
    open,
    initialStep,
    status.data_root,
    status.data_root_inspection,
    status.existing_root_detected,
    hasPrereqIssue,
  ]);

  if (!open) return null;

  const existingFound = inspection.has_marker || inspection.has_existing_layout;
  const writablePrereq = status.prerequisites.find((p) => p.id === "data_root_writable");
  const isWritable =
    inspection.valid &&
    !inspection.marker_error &&
    (writablePrereq ? writablePrereq.state === "ready" : true);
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

  async function handleSetUpWorkspace() {
    setStep(2);
    setSetupDone(false);
    try {
      await onComplete(rootInput.trim(), useExisting);
      setSetupDone(true);
    } catch {
      // Error surfaced via `error` prop
    }
  }

  const checklistRows = BUNDLED_CHECKLIST.map((item) => {
    const match = bundledProgress.find((p) => item.match.test(p.label));
    if (match) {
      const state: "done" | "running" | "error" | "pending" =
        match.status === "done" || match.status === "skipped"
          ? "done"
          : match.status === "error"
            ? "error"
            : match.status === "running"
              ? "running"
              : "pending";
      return { ...item, state, detail: match.detail };
    }
    if (setupDone && !bundledError) {
      return { ...item, state: "done" as const, detail: "Ready" };
    }
    return {
      ...item,
      state: busy ? ("running" as const) : ("pending" as const),
      detail: busy ? "Preparing…" : "Waiting",
    };
  });

  const doneCount = checklistRows.filter((r) => r.state === "done").length;
  const pct =
    setupDone && !bundledError && bundledProgress.length === 0
      ? 100
      : Math.round((doneCount / checklistRows.length) * 100);
  const allComplete =
    (setupDone ||
      (bundledProgress.length > 0 &&
        bundledProgress.every((p) => p.status === "done" || p.status === "skipped"))) &&
    !busy &&
    !bundledError;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-white/55 p-4 backdrop-blur-[4px] dark:bg-black/60"
      role="dialog"
      aria-modal="true"
      aria-labelledby="onboarding-title"
    >
      <div className="w-full max-w-[540px] rounded-2xl border border-[var(--ld-border)] bg-[var(--ld-bg-card)] px-7 py-6 shadow-[0_24px_64px_-16px_rgba(15,23,42,0.16)]">
        {/* Step pills matching mockup */}
        <div className="mb-5 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 text-[12px]">
            <span
              className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 font-medium ${
                step === 1
                  ? "bg-blue-50 text-blue-700 dark:bg-blue-500/15 dark:text-blue-300"
                  : "text-[var(--ld-text-secondary)]"
              }`}
            >
              <span
                className={`h-2 w-2 rounded-full ${
                  step === 1 ? "bg-blue-600" : "bg-emerald-500"
                }`}
              />
              1. Workspace
            </span>
            <span className="h-px w-6 bg-[var(--ld-border)]" aria-hidden="true" />
            <span
              className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 font-medium ${
                step === 2
                  ? "bg-blue-50 text-blue-700 dark:bg-blue-500/15 dark:text-blue-300"
                  : "text-[var(--ld-text-secondary)]"
              }`}
            >
              <span
                className={`h-2 w-2 rounded-full ${
                  step === 2 ? "bg-blue-600" : "bg-slate-300 dark:bg-zinc-600"
                }`}
              />
              2. Bundled Stack
            </span>
          </div>
          {canClose && !busy && (
            <button
              type="button"
              onClick={onClose}
              className="rounded-md px-2 py-1 text-[11.5px] text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)] hover:text-[var(--ld-text)] cursor-pointer"
            >
              Close
            </button>
          )}
        </div>

        {error && (
          <div
            role="alert"
            className="mb-4 rounded-xl border border-red-200 bg-red-50/80 px-3.5 py-2.5 text-[12px] text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200"
          >
            {error}
          </div>
        )}

        {step === 1 && (
          <div className="space-y-5">
            <div className="space-y-1.5">
              <h2
                id="onboarding-title"
                className="text-[21px] font-semibold tracking-tight text-[var(--ld-text)]"
              >
                Welcome to LocalDev Studio
              </h2>
              <p className="text-[13px] text-[var(--ld-text-secondary)]">
                Isolated PHP 8.4, Composer, Nginx, MySQL 8.4, and phpMyAdmin — zero global PATH changes.
              </p>
            </div>

            {/* Workspace Directory */}
            <div className="space-y-1.5">
              <label
                htmlFor="onboarding-data-root"
                className="block text-[12px] font-medium text-[var(--ld-text-secondary)]"
              >
                Workspace Directory
              </label>
              <div className="flex items-center gap-2.5">
                <div className="flex min-w-0 flex-1 items-center gap-2 rounded-xl border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-3 py-2 focus-within:border-blue-500 focus-within:ring-2 focus-within:ring-blue-500/15">
                  <FolderOpen className="h-4 w-4 shrink-0 text-[var(--ld-text-secondary)]" />
                  <input
                    id="onboarding-data-root"
                    type="text"
                    value={rootInput}
                    onChange={(e) => setRootInput(e.target.value)}
                    onBlur={() => {
                      if (rootInput.trim() && rootInput.trim() !== inspection.path) {
                        void handleInspect(rootInput.trim());
                      }
                    }}
                    placeholder="C:\LocalDev"
                    className="min-w-0 flex-1 bg-transparent font-mono text-[13px] text-[var(--ld-text)] outline-none"
                  />
                  {isWritable ? (
                    <span className="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-emerald-50 px-2.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300">
                      <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                      Writable
                    </span>
                  ) : (
                    <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-amber-50 px-2.5 py-0.5 text-[11px] font-medium text-amber-700 dark:bg-amber-500/15 dark:text-amber-300">
                      Check path
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  disabled={busy || inspecting}
                  onClick={() => void handleBrowse()}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-3.5 py-2 text-[12.5px] font-medium text-[var(--ld-text)] transition hover:bg-[var(--ld-bg-hover)] disabled:opacity-50 cursor-pointer"
                >
                  <FolderOpen className="h-4 w-4 text-[var(--ld-text-secondary)]" />
                  Browse
                </button>
              </div>
            </div>

            {!inspection.valid && inspection.validation_error && (
              <div className="rounded-xl border border-red-200 bg-red-50/80 px-3.5 py-2.5 text-[12px] text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200">
                {inspection.validation_error}
              </div>
            )}

            {inspection.marker_error && (
              <div className="rounded-xl border border-red-200 bg-red-50/80 px-3.5 py-2.5 text-[12px] text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200">
                <strong>Marker error:</strong> {inspection.marker_error}
              </div>
            )}

            {inspection.valid && !inspection.marker_error && existingFound && (
              <div className="rounded-xl border border-blue-200 bg-blue-50/60 px-3.5 py-2.5 text-[12px] text-blue-900 dark:border-blue-800/60 dark:bg-blue-950/40 dark:text-blue-200">
                <label className="flex cursor-pointer items-center gap-2 font-medium">
                  <input
                    type="checkbox"
                    checked={useExisting}
                    onChange={(e) => setUseExisting(e.target.checked)}
                  />
                  Existing workspace detected — reuse it and preserve all projects
                </label>
              </div>
            )}

            {/* Collapsible System Checks */}
            <div className="rounded-xl border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)]/50">
              <button
                type="button"
                aria-expanded={checksOpen}
                onClick={() => setChecksOpen((v) => !v)}
                className="flex w-full items-center justify-between gap-2 px-3.5 py-2.5 text-left text-[12.5px] cursor-pointer"
              >
                <span className="inline-flex items-center gap-2 font-medium text-[var(--ld-text)]">
                  {hasPrereqIssue ? (
                    <AlertTriangle className="h-4 w-4 text-amber-500" />
                  ) : (
                    <CheckCircle2 className="h-4 w-4 text-emerald-500" />
                  )}
                  {hasPrereqIssue
                    ? "System checks need attention"
                    : "System checks (All Ready)"}
                </span>
                {checksOpen ? (
                  <ChevronDown className="h-4 w-4 text-[var(--ld-text-secondary)]" />
                ) : (
                  <ChevronRight className="h-4 w-4 text-[var(--ld-text-secondary)]" />
                )}
              </button>

              {checksOpen && (
                <div className="space-y-2 border-t border-[var(--ld-border)] px-3.5 py-3 text-[11.5px]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[var(--ld-text)]">Elevated Helper</span>
                    <HelperStatusBadge status={status.helper} />
                  </div>
                  {corePrereqs.map((p) => (
                    <div key={p.id} className="space-y-0.5">
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[var(--ld-text)]">{p.label}</span>
                        <span
                          className={
                            p.state === "ready"
                              ? "font-medium text-emerald-600 dark:text-emerald-400"
                              : p.state === "warning"
                                ? "font-medium text-amber-600 dark:text-amber-400"
                                : "font-medium text-rose-600 dark:text-rose-400"
                          }
                        >
                          {p.state === "ready"
                            ? p.detected_version ?? "Ready"
                            : p.state === "warning"
                              ? "Warning"
                              : "Missing"}
                        </span>
                      </div>
                      {p.official_url && p.state !== "ready" && (
                        <button
                          type="button"
                          onClick={() => onOpenOfficialUrl(p.label, p.official_url!)}
                          className="inline-flex items-center gap-1 text-[11px] text-blue-600 hover:underline dark:text-blue-400 cursor-pointer"
                        >
                          <ExternalLink className="h-3 w-3" /> Official download
                        </button>
                      )}
                    </div>
                  ))}
                  {status.port_conflicts.length > 0 && (
                    <div className="flex flex-wrap gap-x-4 gap-y-1 border-t border-[var(--ld-border)] pt-2 text-[11px] text-[var(--ld-text-secondary)]">
                      {status.port_conflicts.map((c) => (
                        <span key={c.service}>
                          <span className="capitalize">{c.service === "web" ? "Web" : c.service}</span>{" "}
                          :{c.configured_port}{" "}
                          {c.in_use ? `(in use — auto :${c.suggested_port})` : "✓"}
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </div>

            <div className="flex justify-end pt-1">
              <button
                type="button"
                disabled={busy || pathBlocked}
                onClick={() => void handleSetUpWorkspace()}
                className="inline-flex items-center gap-1.5 rounded-xl bg-[#1e3a8a] px-5 py-2.5 text-[13px] font-medium text-white shadow-sm transition hover:bg-[#1e3373] disabled:cursor-not-allowed disabled:opacity-45 cursor-pointer"
              >
                Set Up Workspace
                <ChevronRight className="h-4 w-4" />
              </button>
            </div>
          </div>
        )}

        {step === 2 && (
          <div className="space-y-4">
            <div className="space-y-1">
              <h2
                id="onboarding-title"
                className="text-[19px] font-semibold tracking-tight text-[var(--ld-text)]"
              >
                {allComplete
                  ? "Your workspace is ready"
                  : "Setting up bundled stack…"}
              </h2>
              <p className="text-[12.5px] text-[var(--ld-text-secondary)]">
                {allComplete
                  ? `All core runtimes are configured inside ${rootInput}.`
                  : `Unpacking isolated runtimes into ${rootInput}.`}
              </p>
            </div>

            <div className="h-1.5 w-full overflow-hidden rounded-full bg-[var(--ld-bg-subtle)]">
              <div
                className="h-full rounded-full bg-[#1e3a8a] transition-all duration-500 ease-out dark:bg-blue-500"
                style={{ width: `${Math.max(allComplete ? 100 : 12, pct)}%` }}
              />
            </div>

            <div
              className="grid grid-cols-1 divide-y divide-[var(--ld-border)] rounded-xl border border-[var(--ld-border)]"
              aria-live="polite"
            >
              {checklistRows.map((row) => (
                <div
                  key={row.id}
                  className="flex items-center justify-between gap-3 px-4 py-2.5 text-[12.5px]"
                >
                  <div className="flex items-center gap-2.5">
                    {row.state === "done" ? (
                      <CheckCircle2 className="h-4 w-4 text-emerald-500" />
                    ) : row.state === "running" ? (
                      <Loader2 className="h-4 w-4 animate-spin text-blue-600 dark:text-blue-400" />
                    ) : row.state === "error" ? (
                      <XCircle className="h-4 w-4 text-rose-500" />
                    ) : (
                      <Circle className="h-4 w-4 text-slate-300 dark:text-zinc-600" />
                    )}
                    <span className="font-medium text-[var(--ld-text)]">{row.label}</span>
                  </div>
                  <span
                    className={`truncate text-[11.5px] ${
                      row.state === "done"
                        ? "text-emerald-600 dark:text-emerald-400"
                        : row.state === "error"
                          ? "text-rose-600 dark:text-rose-400"
                          : "text-[var(--ld-text-secondary)]"
                    }`}
                  >
                    {row.detail}
                  </span>
                </div>
              ))}
            </div>

            {bundledError && (
              <div
                role="alert"
                className="rounded-xl border border-red-200 bg-red-50/80 p-3 text-[12px] text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200"
              >
                <div className="font-semibold">Setup hit an issue</div>
                <ul className="mt-1 list-disc pl-4 text-[11.5px]">
                  {bundledError.errors.map((e, i) => (
                    <li key={`${i}-${e.slice(0, 12)}`}>{e}</li>
                  ))}
                </ul>
                {onRetryBundled && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={onRetryBundled}
                    className="mt-2 rounded-lg bg-red-700 px-3 py-1 text-[11.5px] font-medium text-white hover:bg-red-800 disabled:opacity-50 cursor-pointer"
                  >
                    Retry Setup
                  </button>
                )}
              </div>
            )}

            <div className="flex items-center justify-between gap-2 pt-1">
              {onCreateFirstSqliteProject && allComplete ? (
                <button
                  type="button"
                  onClick={onCreateFirstSqliteProject}
                  className="text-[12px] font-medium text-blue-600 hover:underline dark:text-blue-400 cursor-pointer"
                >
                  Create First Laravel Project →
                </button>
              ) : (
                <span />
              )}
              <button
                type="button"
                disabled={busy && !setupDone}
                onClick={onClose}
                className="inline-flex items-center gap-1.5 rounded-xl bg-[#1e3a8a] px-5 py-2.5 text-[13px] font-medium text-white shadow-sm transition hover:bg-[#1e3373] disabled:cursor-not-allowed disabled:opacity-50 cursor-pointer"
              >
                Open Dashboard
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
