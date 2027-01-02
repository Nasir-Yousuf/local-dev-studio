import { useEffect, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  Circle,
  Code2,
  Download,
  ExternalLink,
  Loader2,
  X,
  XCircle,
} from "lucide-react";
import type { CreateLaravelProjectRequest } from "../../types/projects";

export interface WizardSubmitPayload {
  request: CreateLaravelProjectRequest;
  domain: string | null;
  configureVhost: boolean;
  provisionDb: boolean;
  mysqlInstanceId: string | null;
  dbName: string;
  dbUser: string;
}

export type CreationPhase = "form" | "creating" | "ready" | "error";

export interface CreationStepItem {
  step: number;
  label: string;
  status: "pending" | "running" | "done" | "failed";
  detail?: string | null;
}

export interface CreatedProjectSummary {
  id: string;
  name: string;
  domain: string | null;
  url: string | null;
}

interface ProjectCreateWizardProps {
  open: boolean;
  dataRoot: string;
  apachePort: number;
  phpRuntimes: { id: string; version: string; isNts: boolean }[];
  composerRuntimeIds: string[];
  mysqlInstanceIds: string[];
  busy: boolean;
  phase?: CreationPhase;
  creatingName?: string;
  progressSteps?: CreationStepItem[];
  createError?: string | null;
  createdProject?: CreatedProjectSummary | null;
  onGoToRuntimes?: () => void;
  onInstallCoreBundle?: () => Promise<void>;
  onOpenCreatedBrowser?: (url: string) => void;
  onOpenCreatedEditor?: (projectId: string) => void;
  onRetryCreate?: () => void;
  onSubmit: (payload: WizardSubmitPayload) => void;
  onClose: () => void;
}

function slugify(raw: string): string {
  return raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40);
}

function dbSlug(raw: string): string {
  return raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_+|_+$/g, "");
}

function formatElapsed(seconds: number): string {
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function defaultCreationSteps(
  phpVersion: string,
  useMysql: boolean,
): CreationStepItem[] {
  return [
    {
      step: 1,
      label: `Prepared PHP ${phpVersion} & Composer`,
      status: "running",
    },
    {
      step: 2,
      label: "Installing Laravel via Composer (30–60s)",
      status: "pending",
    },
    {
      step: 3,
      label: useMysql
        ? "Configuring MySQL database & .env"
        : "Configuring SQLite & migrations",
      status: "pending",
    },
    {
      step: 4,
      label: "Starting local server & Nginx site",
      status: "pending",
    },
  ];
}

export function ProjectCreateWizard({
  open,
  dataRoot,
  phpRuntimes,
  composerRuntimeIds,
  mysqlInstanceIds,
  busy,
  phase = "form",
  creatingName,
  progressSteps,
  createError = null,
  createdProject = null,
  onGoToRuntimes,
  onInstallCoreBundle,
  onOpenCreatedBrowser,
  onOpenCreatedEditor,
  onRetryCreate,
  onSubmit,
  onClose,
}: ProjectCreateWizardProps) {
  const [name, setName] = useState("");
  const [laravelVersion, setLaravelVersion] = useState("^12.0");
  const [dbMode, setDbMode] = useState<"sqlite" | "mysql">("sqlite");
  const [phpId, setPhpId] = useState(phpRuntimes[0]?.id ?? "");
  const [compId, setCompId] = useState(composerRuntimeIds[0] ?? "");
  const [mysqlInstId, setMysqlInstId] = useState(mysqlInstanceIds[0] ?? "");
  const [installConfirmOpen, setInstallConfirmOpen] = useState(false);
  const [installingBundle, setInstallingBundle] = useState(false);
  const [elapsedSecs, setElapsedSecs] = useState(0);

  useEffect(() => {
    if (!phpId && phpRuntimes.length > 0) {
      setPhpId(phpRuntimes[0].id);
    }
  }, [phpId, phpRuntimes]);
  useEffect(() => {
    if (!compId && composerRuntimeIds.length > 0) {
      setCompId(composerRuntimeIds[0]);
    }
  }, [compId, composerRuntimeIds]);
  useEffect(() => {
    if (!mysqlInstId && mysqlInstanceIds.length > 0) {
      setMysqlInstId(mysqlInstanceIds[0]);
    }
  }, [mysqlInstId, mysqlInstanceIds]);

  useEffect(() => {
    if (!open || phase !== "creating") {
      setElapsedSecs(0);
      return;
    }
    const timer = window.setInterval(() => {
      setElapsedSecs((s) => s + 1);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [open, phase]);

  if (!open) return null;

  const effectiveFolder = slugify(name);
  const effectiveDomain = effectiveFolder ? `${effectiveFolder}.test` : "my-app.test";
  const baseDbSlug = dbSlug(effectiveFolder || "app");
  const effectiveDbName = `laravel_${baseDbSlug}`.slice(0, 64);
  const effectiveDbUser = `${baseDbSlug.slice(0, 28)}_usr`;
  const targetPath = `${dataRoot.replace(/[\\/]$/, "")}\\projects\\${effectiveFolder || "my-app"}`;
  const selectedPhp = phpRuntimes.find((r) => r.id === phpId) ?? phpRuntimes[0];
  const provisionDb = dbMode === "mysql";
  const mysqlReady = mysqlInstanceIds.length > 0 && mysqlInstId.length > 0;
  const folderValid =
    effectiveFolder.length > 0 &&
    !effectiveFolder.includes("..") &&
    !/[\\/:]/.test(effectiveFolder) &&
    !/[ .]$/.test(effectiveFolder);
  const canSubmit =
    !busy &&
    name.trim().length > 0 &&
    folderValid &&
    Boolean(phpId || phpRuntimes[0]?.id) &&
    (!provisionDb || mysqlReady);

  const steps =
    progressSteps && progressSteps.length > 0
      ? progressSteps
      : defaultCreationSteps(selectedPhp?.version ?? "8.4", provisionDb);
  const completedCount = steps.filter((s) => s.status === "done").length;
  const progressPct =
    phase === "ready"
      ? 100
      : Math.max(8, Math.round(((completedCount + 0.4) / steps.length) * 100));

  function handleFormSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!canSubmit) return;
    onSubmit({
      request: {
        name: name.trim(),
        folder_name: effectiveFolder,
        laravel_version: laravelVersion,
        stability: "stable",
        php_runtime_id: phpId || phpRuntimes[0].id,
        composer_runtime_id: compId || null,
      },
      domain: effectiveDomain,
      configureVhost: true,
      provisionDb,
      mysqlInstanceId: provisionDb ? mysqlInstId : null,
      dbName: effectiveDbName,
      dbUser: effectiveDbUser,
    });
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/25 p-4 backdrop-blur-[2px] dark:bg-black/55"
      role="dialog"
      aria-modal="true"
      aria-label="Create Laravel Project"
    >
      <div className="w-full max-w-[500px] overflow-hidden rounded-2xl border border-[var(--ld-border)] bg-[var(--ld-bg-card)] shadow-[0_20px_50px_-12px_rgba(15,23,42,0.18)]">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-[var(--ld-border)] px-6 py-4">
          <div className="min-w-0">
            <h2 className="text-[15.5px] font-semibold tracking-tight text-[var(--ld-text)]">
              {phase === "creating"
                ? `Creating ${creatingName || name.trim() || "project"}…`
                : phase === "ready"
                  ? "Project Ready!"
                  : phase === "error"
                    ? "Creation Failed"
                    : "Create Laravel Project"}
            </h2>
            {phase === "creating" && (
              <p className="mt-0.5 text-[12px] text-[var(--ld-text-secondary)]">
                Setting up your isolated workspace — keep this window open
              </p>
            )}
          </div>
          {phase === "creating" ? (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-2.5 py-1 font-mono text-[11px] tabular-nums text-[var(--ld-text-secondary)]">
              <Loader2 className="h-3 w-3 animate-spin text-blue-600" />
              {formatElapsed(elapsedSecs)}
            </span>
          ) : (
            <button
              type="button"
              aria-label="Close modal"
              onClick={onClose}
              className="rounded-lg p-1 text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)] hover:text-[var(--ld-text)] cursor-pointer"
            >
              <X className="h-4 w-4" />
            </button>
          )}
        </div>

        {/* Form Phase */}
        {phase === "form" && (
          <form onSubmit={handleFormSubmit} className="space-y-4 px-6 py-5 text-[12.5px]">
            {phpRuntimes.length === 0 && (
              <div className="space-y-2 rounded-xl border border-amber-200 bg-amber-50/70 p-3 text-[12px] text-amber-900 dark:border-amber-800/60 dark:bg-amber-950/40 dark:text-amber-200">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span>PHP &amp; Composer are not ready yet.</span>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {onInstallCoreBundle && !installConfirmOpen && (
                      <button
                        type="button"
                        disabled={busy || installingBundle}
                        onClick={() => setInstallConfirmOpen(true)}
                        className="inline-flex items-center gap-1 rounded-lg bg-[#1e3a8a] px-2.5 py-1 text-[11.5px] font-medium text-white hover:bg-[#1e3373] disabled:opacity-50 cursor-pointer"
                      >
                        <Download className="h-3 w-3" /> Install Stack
                      </button>
                    )}
                    {onGoToRuntimes && (
                      <button
                        type="button"
                        onClick={() => {
                          onClose();
                          onGoToRuntimes();
                        }}
                        className="ld-btn px-2 py-1 text-[11.5px]"
                      >
                        Open Runtimes
                      </button>
                    )}
                  </div>
                </div>
                {onInstallCoreBundle && installConfirmOpen && (
                  <div className="flex items-center justify-end gap-2 pt-1">
                    <button
                      type="button"
                      disabled={installingBundle}
                      onClick={() => setInstallConfirmOpen(false)}
                      className="ld-btn px-2 py-1 text-[11px]"
                    >
                      Cancel
                    </button>
                    <button
                      type="button"
                      disabled={installingBundle}
                      onClick={() => {
                        setInstallingBundle(true);
                        void onInstallCoreBundle().finally(() => {
                          setInstallingBundle(false);
                          setInstallConfirmOpen(false);
                        });
                      }}
                      className="rounded-lg bg-emerald-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-700 disabled:opacity-50 cursor-pointer"
                    >
                      {installingBundle ? "Installing…" : "Confirm Install"}
                    </button>
                  </div>
                )}
              </div>
            )}

            {/* Project Name */}
            <div className="space-y-1.5">
              <label
                htmlFor="create-project-name"
                className="block text-[12px] font-medium text-[var(--ld-text)]"
              >
                Project Name
              </label>
              <input
                id="create-project-name"
                type="text"
                autoFocus
                placeholder="Shop App"
                value={name}
                onChange={(e) => setName(e.target.value)}
                className="w-full rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-3 py-2 text-[13px] text-[var(--ld-text)] outline-none transition focus:border-blue-500 focus:ring-2 focus:ring-blue-500/15"
              />
              <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--ld-text-secondary)]">
                <span className="truncate font-mono">{targetPath}</span>
                <span className="shrink-0 rounded-full bg-blue-50 px-2 py-0.5 font-mono text-[10.5px] font-medium text-blue-700 dark:bg-blue-500/15 dark:text-blue-300">
                  {effectiveDomain}
                </span>
              </div>
            </div>

            {/* Laravel Version + PHP badge/select */}
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-[1fr_auto]">
              <label className="block space-y-1.5">
                <span className="block text-[12px] font-medium text-[var(--ld-text)]">
                  Laravel Version
                </span>
                <select
                  value={laravelVersion}
                  onChange={(e) => setLaravelVersion(e.target.value)}
                  className="w-full rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-3 py-2 text-[12.5px] text-[var(--ld-text)] outline-none focus:border-blue-500"
                >
                  <option value="^12.0">Laravel 12 (Recommended)</option>
                  <option value="^11.0">Laravel 11</option>
                  <option value="^13.0">Laravel 13</option>
                </select>
              </label>

              {phpRuntimes.length > 1 ? (
                <label className="block space-y-1.5">
                  <span className="block text-[12px] font-medium text-[var(--ld-text)]">
                    PHP Version
                  </span>
                  <select
                    value={phpId}
                    onChange={(e) => setPhpId(e.target.value)}
                    className="w-full rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-3 py-2 text-[12.5px] text-[var(--ld-text)] outline-none focus:border-blue-500"
                  >
                    {phpRuntimes.map((r) => (
                      <option key={r.id} value={r.id}>
                        PHP {r.version}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
                selectedPhp && (
                  <div className="flex flex-col justify-end pb-1">
                    <span className="mb-1.5 text-[11px] font-medium text-[var(--ld-text-secondary)]">
                      PHP
                    </span>
                    <span className="ld-pill-muted px-2.5 py-1.5 text-[11.5px]">
                      PHP {selectedPhp.version}
                    </span>
                  </div>
                )
              )}
            </div>

            {/* Database Segmented Toggle */}
            <div className="space-y-1.5">
              <span className="block text-[12px] font-medium text-[var(--ld-text)]">
                Database
              </span>
              <div
                role="radiogroup"
                aria-label="Database engine"
                className="grid grid-cols-2 gap-1 rounded-xl border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] p-1"
              >
                <button
                  type="button"
                  role="radio"
                  aria-checked={dbMode === "sqlite"}
                  onClick={() => setDbMode("sqlite")}
                  className={`rounded-lg px-3 py-1.5 text-[12px] font-medium transition cursor-pointer ${
                    dbMode === "sqlite"
                      ? "bg-[var(--ld-bg-card)] text-[var(--ld-text)] shadow-sm ring-1 ring-[var(--ld-border)]"
                      : "text-[var(--ld-text-secondary)] hover:text-[var(--ld-text)]"
                  }`}
                >
                  SQLite (Instant)
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={dbMode === "mysql"}
                  onClick={() => setDbMode("mysql")}
                  className={`rounded-lg px-3 py-1.5 text-[12px] font-medium transition cursor-pointer ${
                    dbMode === "mysql"
                      ? "bg-[var(--ld-bg-card)] text-[var(--ld-text)] shadow-sm ring-1 ring-[var(--ld-border)]"
                      : "text-[var(--ld-text-secondary)] hover:text-[var(--ld-text)]"
                  }`}
                >
                  MySQL 8.4
                </button>
              </div>
              {dbMode === "mysql" && !mysqlReady && (
                <p className="text-[11px] text-amber-700 dark:text-amber-300">
                  Initialize MySQL 8.4 under Databases first, or switch to SQLite (Instant).
                </p>
              )}
              {dbMode === "mysql" && mysqlReady && (
                <p className="text-[11px] text-[var(--ld-text-secondary)]">
                  Creates <code className="font-mono">{effectiveDbName}</code> with a scoped local user on <code className="font-mono">{mysqlInstId}</code>.
                </p>
              )}
            </div>

            <div className="flex items-center justify-end gap-2.5 border-t border-[var(--ld-border)] pt-4">
              <button
                type="button"
                onClick={onClose}
                className="ld-btn px-3.5 py-2 text-[12.5px]"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={!canSubmit}
                className="inline-flex items-center gap-1.5 rounded-lg bg-[#1e3a8a] px-4 py-2 text-[12.5px] font-medium text-white shadow-sm transition hover:bg-[#1e3373] disabled:cursor-not-allowed disabled:opacity-45 cursor-pointer"
              >
                Create Project
              </button>
            </div>
          </form>
        )}

        {/* Live Progress Phase */}
        {phase === "creating" && (
          <div className="space-y-4 px-6 py-5" aria-live="polite">
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-[var(--ld-bg-subtle)]">
              <div
                className="h-full rounded-full bg-[#1e3a8a] transition-all duration-500 ease-out dark:bg-blue-500"
                style={{ width: `${progressPct}%` }}
              />
            </div>

            <div className="divide-y divide-[var(--ld-border)] rounded-xl border border-[var(--ld-border)]">
              {steps.map((item) => (
                <div
                  key={item.step}
                  className="flex items-start gap-3 px-4 py-3 text-[12.5px]"
                >
                  <div className="mt-0.5 shrink-0">
                    {item.status === "done" ? (
                      <CheckCircle2 className="h-4 w-4 text-emerald-500" />
                    ) : item.status === "running" ? (
                      <Loader2 className="h-4 w-4 animate-spin text-blue-600 dark:text-blue-400" />
                    ) : item.status === "failed" ? (
                      <XCircle className="h-4 w-4 text-rose-500" />
                    ) : (
                      <Circle className="h-4 w-4 text-slate-300 dark:text-zinc-600" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div
                      className={`font-medium ${
                        item.status === "pending"
                          ? "text-[var(--ld-text-secondary)]"
                          : "text-[var(--ld-text)]"
                      }`}
                    >
                      {item.label}
                    </div>
                    {item.detail && (
                      <div className="mt-0.5 text-[11px] text-[var(--ld-text-secondary)]">
                        {item.detail}
                      </div>
                    )}
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Ready Phase */}
        {phase === "ready" && (
          <div className="space-y-5 px-6 py-6 text-center">
            <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-full bg-emerald-50 text-emerald-600 dark:bg-emerald-500/15 dark:text-emerald-400">
              <CheckCircle2 className="h-6 w-6" />
            </div>
            <div className="space-y-1">
              <div className="text-[15px] font-semibold text-[var(--ld-text)]">
                {createdProject?.name ?? creatingName ?? "Project"} is live
              </div>
              {createdProject?.url && (
                <p className="font-mono text-[12px] text-[var(--ld-text-secondary)]">
                  {createdProject.url}
                </p>
              )}
            </div>
            <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
              {createdProject?.url && onOpenCreatedBrowser && (
                <button
                  type="button"
                  onClick={() => onOpenCreatedBrowser(createdProject.url!)}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-[#1e3a8a] px-4 py-2 text-[12.5px] font-medium text-white shadow-sm hover:bg-[#1e3373] cursor-pointer"
                >
                  <ExternalLink className="h-3.5 w-3.5" /> Open in Browser
                </button>
              )}
              {createdProject?.id && onOpenCreatedEditor && (
                <button
                  type="button"
                  onClick={() => onOpenCreatedEditor(createdProject.id)}
                  className="ld-btn px-3.5 py-2 text-[12.5px]"
                >
                  <Code2 className="h-3.5 w-3.5" /> Open in VS Code
                </button>
              )}
              <button
                type="button"
                onClick={onClose}
                className="ld-btn px-3.5 py-2 text-[12.5px]"
              >
                Done
              </button>
            </div>
          </div>
        )}

        {/* Error Phase */}
        {phase === "error" && (
          <div className="space-y-4 px-6 py-5">
            <div
              role="alert"
              className="flex items-start gap-2.5 rounded-xl border border-rose-200 bg-rose-50/70 p-3.5 text-[12px] text-rose-800 dark:border-rose-900/60 dark:bg-rose-950/40 dark:text-rose-200"
            >
              <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
              <div className="min-w-0 flex-1 break-words">
                {createError || "Something went wrong while creating the project."}
              </div>
            </div>
            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={onClose}
                className="ld-btn px-3.5 py-2 text-[12.5px]"
              >
                Close
              </button>
              {onRetryCreate && (
                <button
                  type="button"
                  onClick={onRetryCreate}
                  className="rounded-lg bg-[#1e3a8a] px-4 py-2 text-[12.5px] font-medium text-white hover:bg-[#1e3373] cursor-pointer"
                >
                  Try Again
                </button>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
