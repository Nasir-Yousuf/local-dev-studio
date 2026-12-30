import { useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, ChevronLeft, ChevronRight, Download } from "lucide-react";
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

interface ProjectCreateWizardProps {
  open: boolean;
  dataRoot: string;
  apachePort: number;
  phpRuntimes: { id: string; version: string; isNts: boolean }[];
  composerRuntimeIds: string[];
  mysqlInstanceIds: string[];
  busy: boolean;
  onGoToRuntimes?: () => void;
  onInstallCoreBundle?: () => Promise<void>;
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

export function ProjectCreateWizard({
  open,
  dataRoot,
  apachePort,
  phpRuntimes,
  composerRuntimeIds,
  mysqlInstanceIds,
  busy,
  onGoToRuntimes,
  onInstallCoreBundle,
  onSubmit,
  onClose,
}: ProjectCreateWizardProps) {
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [name, setName] = useState("");
  const [folderName, setFolderName] = useState("");
  const [laravelVersion, setLaravelVersion] = useState("^12.0");
  const [phpId, setPhpId] = useState(phpRuntimes[0]?.id ?? "");
  const [compId, setCompId] = useState(composerRuntimeIds[0] ?? "");
  const [provisionDb, setProvisionDb] = useState(false);
  const [mysqlInstId, setMysqlInstId] = useState(mysqlInstanceIds[0] ?? "");
  const [dbName, setDbName] = useState("");
  const [dbUser, setDbUser] = useState("");
  const [configureVhost, setConfigureVhost] = useState(true);
  const [domain, setDomain] = useState("");
  const [confirmAck, setConfirmAck] = useState(false);
  const [installConfirmOpen, setInstallConfirmOpen] = useState(false);
  const [installingBundle, setInstallingBundle] = useState(false);

  // Auto-select newly installed PHP/Composer/MySQL right after 1-click setup!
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

  if (!open) return null;

  const effectiveFolder = folderName.trim() || slugify(name);
  const effectiveDomain = (domain.trim() || `${slugify(effectiveFolder)}.test`).toLowerCase();
  const baseDbSlug = dbSlug(effectiveFolder || "app");
  const effectiveDbName = dbName.trim() || `laravel_${baseDbSlug}`.slice(0, 64);
  const effectiveDbUser = dbUser.trim() || `${baseDbSlug.slice(0, 28)}_usr`;

  const selectedPhp = phpRuntimes.find((r) => r.id === phpId);
  const domainValid = /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.test$/.test(effectiveDomain);
  const folderValid =
    effectiveFolder.length > 0 &&
    !effectiveFolder.includes("..") &&
    !/[\\/:]/.test(effectiveFolder) &&
    !/[ .]$/.test(effectiveFolder);
  const dbValid =
    !provisionDb ||
    (mysqlInstId.length > 0 &&
      /^[A-Za-z0-9_]{1,64}$/.test(effectiveDbName) &&
      /^[A-Za-z0-9_]{1,32}$/.test(effectiveDbUser));

  const targetPath = `${dataRoot.replace(/[\\/]$/, "")}\\projects\\${effectiveFolder || "<folder>"}`;
  const effectiveUrl =
    apachePort === 80 ? `http://${effectiveDomain}/` : `http://${effectiveDomain}:${apachePort}/`;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4"
      role="dialog"
      aria-modal="true"
      aria-label="Create Laravel Project Wizard"
    >
      <div className="w-full max-w-xl space-y-4 rounded border border-slate-300 bg-white p-4 text-xs shadow-lg dark:border-slate-700 dark:bg-slate-900">
        <div className="flex items-center justify-between border-b border-slate-200 pb-2 dark:border-slate-800">
          <h2 className="text-sm font-semibold">Create Laravel Project</h2>
          <div className="flex gap-1 text-[10px]">
            {[1, 2, 3].map((n) => (
              <span
                key={n}
                className={`rounded px-2 py-0.5 font-medium ${
                  step === n
                    ? "bg-slate-900 text-white dark:bg-sky-600"
                    : "bg-slate-100 text-slate-500 dark:bg-slate-800"
                }`}
              >
                Step {n}/3
              </span>
            ))}
          </div>
        </div>

        {step === 1 && (
          <div className="space-y-3">
            <label className="block space-y-1">
              <span className="font-medium">Project Name</span>
              <input
                type="text"
                placeholder="Shop App"
                value={name}
                onChange={(e) => setName(e.target.value)}
                className="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </label>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="block space-y-1">
                <span className="font-medium">Folder Name (under DataRoot\projects)</span>
                <input
                  type="text"
                  placeholder={slugify(name) || "shop-app"}
                  value={folderName}
                  onChange={(e) => setFolderName(e.target.value)}
                  className="w-full rounded border border-slate-300 bg-white px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
                />
              </label>
              <label className="block space-y-1">
                <span className="font-medium">Laravel Version Constraint</span>
                <select
                  value={laravelVersion}
                  onChange={(e) => setLaravelVersion(e.target.value)}
                  className="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                >
                  <option value="^12.0">Laravel 12 (^12.0)</option>
                  <option value="^13.0">Laravel 13 (^13.0)</option>
                  <option value="^11.0">Laravel 11 (^11.0)</option>
                </select>
              </label>
            </div>
            <div className="rounded border border-slate-200 bg-slate-50 px-3 py-2 text-[11px] dark:border-slate-800 dark:bg-slate-950">
              Target directory: <code className="font-mono">{targetPath}</code>
              <div className="mt-1 text-[10px] text-slate-500">
                Existing non-empty directories and internal LocalDev folders are strictly refused.
              </div>
            </div>
            {!folderValid && effectiveFolder && (
              <div className="text-[11px] text-red-600">
                Invalid folder name. Use a single segment without slashes or traversal.
              </div>
            )}
          </div>
        )}

        {step === 2 && (
          <div className="space-y-3">
            {phpRuntimes.length === 0 && (
              <div className="space-y-2 rounded border border-amber-300 bg-amber-50 px-3 py-2.5 text-[11px] text-amber-900 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span>
                    PHP &amp; Composer are not installed yet. Install them right here in one click
                    (official HTTPS + SHA-256 verified).
                  </span>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {onInstallCoreBundle && !installConfirmOpen && (
                      <button
                        type="button"
                        disabled={busy || installingBundle}
                        onClick={() => setInstallConfirmOpen(true)}
                        className="inline-flex items-center gap-1 rounded bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600 dark:hover:bg-sky-500"
                      >
                        <Download className="h-3 w-3" /> Install PHP + Composer + CA Bundle
                      </button>
                    )}
                    {onGoToRuntimes && (
                      <button
                        type="button"
                        onClick={() => {
                          onClose();
                          onGoToRuntimes();
                        }}
                        className="rounded border border-amber-400 px-2 py-1 text-[11px] font-medium hover:bg-amber-100 dark:border-amber-700 dark:hover:bg-amber-900/40"
                      >
                        Open Runtimes
                      </button>
                    )}
                  </div>
                </div>
                {onInstallCoreBundle && installConfirmOpen && (
                  <div className="space-y-2 rounded border border-amber-400 bg-white/80 p-2.5 text-[11px] text-slate-800 dark:border-amber-700 dark:bg-slate-900 dark:text-slate-200">
                    <div>
                      Downloads official releases from <code>windows.php.net</code>,{" "}
                      <code>getcomposer.org</code>, and <code>curl.se</code>, verifies SHA-256
                      checksums, extracts into your Data Root, and configures HTTPS certificates.
                      Existing installs are never overwritten.
                    </div>
                    <div className="flex items-center justify-end gap-2">
                      <button
                        type="button"
                        disabled={installingBundle}
                        onClick={() => setInstallConfirmOpen(false)}
                        className="rounded border border-slate-300 px-2.5 py-1 text-[11px] dark:border-slate-600"
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        disabled={installingBundle}
                        onClick={() => {
                          setInstallingBundle(true);
                          void onInstallCoreBundle()
                            .finally(() => {
                              setInstallingBundle(false);
                              setInstallConfirmOpen(false);
                            });
                        }}
                        className="rounded bg-emerald-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
                      >
                        {installingBundle ? "Installing…" : "Confirm & Install Now"}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            )}
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="block space-y-1">
                <span className="font-medium">Managed PHP Runtime (per-project)</span>
                <select
                  value={phpId}
                  onChange={(e) => setPhpId(e.target.value)}
                  className="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                >
                  <option value="">Select PHP runtime…</option>
                  {phpRuntimes.map((r) => (
                    <option key={r.id} value={r.id}>
                      {r.id} (PHP {r.version} · {r.isNts ? "NTS" : "TS"})
                    </option>
                  ))}
                </select>
              </label>
              <label className="block space-y-1">
                <span className="font-medium">Managed Composer Runtime</span>
                <select
                  value={compId}
                  onChange={(e) => setCompId(e.target.value)}
                  className="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                >
                  <option value="">(Active default Composer)</option>
                  {composerRuntimeIds.map((id) => (
                    <option key={id} value={id}>
                      {id}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            {selectedPhp && !selectedPhp.isNts && (
              <div className="flex items-center gap-1.5 rounded border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[11px] text-amber-800 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-300">
                <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                Apache mod_fcgid requires PHP Non-Thread-Safe (NTS) x64. VirtualHost setup will
                fail closed for TS builds.
              </div>
            )}

            <div className="space-y-2 rounded border border-slate-200 p-3 dark:border-slate-800">
              {!provisionDb && (
                <div className="text-[11px] text-emerald-700 dark:text-emerald-300">
                  <strong>Database: SQLite</strong> (Laravel default — works immediately, no MySQL
                  setup required).
                </div>
              )}
              <label className="flex cursor-pointer items-center gap-2 font-medium">
                <input
                  type="checkbox"
                  checked={provisionDb}
                  onChange={(e) => setProvisionDb(e.target.checked)}
                />
                Use MySQL instead (optional — provision scoped database &amp; loopback user)
              </label>
              {provisionDb && (
                <div className="space-y-2 pt-1">
                  <label className="block space-y-1">
                    <span className="text-[10px] text-slate-500">MySQL Instance</span>
                    <select
                      value={mysqlInstId}
                      onChange={(e) => setMysqlInstId(e.target.value)}
                      className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                    >
                      <option value="">Select instance…</option>
                      {mysqlInstanceIds.map((id) => (
                        <option key={id} value={id}>
                          {id}
                        </option>
                      ))}
                    </select>
                  </label>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <label className="space-y-1">
                      <span className="text-[10px] text-slate-500">Database (max 64)</span>
                      <input
                        type="text"
                        maxLength={64}
                        value={effectiveDbName}
                        onChange={(e) => setDbName(e.target.value)}
                        className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-[10px] text-slate-500">User (max 32)</span>
                      <input
                        type="text"
                        maxLength={32}
                        value={effectiveDbUser}
                        onChange={(e) => setDbUser(e.target.value)}
                        className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
                      />
                    </label>
                  </div>
                  <p className="text-[10px] text-slate-500">
                    Grants scoped privileges on <code>`{effectiveDbName}`.*</code> to{" "}
                    <code>&apos;{effectiveDbUser}&apos;@&apos;127.0.0.1&apos;</code> only — no
                    global privileges. Password stored in Windows Credential Manager only.
                  </p>
                </div>
              )}
            </div>
          </div>
        )}

        {step === 3 && (
          <div className="space-y-3">
            <label className="flex cursor-pointer items-center gap-2 font-medium">
              <input
                type="checkbox"
                checked={configureVhost}
                onChange={(e) => setConfigureVhost(e.target.checked)}
              />
              Create managed Apache VirtualHost (<code>public/</code> docroot)
            </label>
            {configureVhost && (
              <div className="space-y-2">
                <label className="block space-y-1">
                  <span className="font-medium">Local Domain (RFC 2606 *.test only)</span>
                  <input
                    type="text"
                    value={domain}
                    placeholder={`${slugify(effectiveFolder)}.test`}
                    onChange={(e) => setDomain(e.target.value)}
                    className="w-full rounded border border-slate-300 bg-white px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </label>
                {!domainValid && (
                  <div className="text-[11px] text-red-600">
                    Domain must be a valid lowercase <code>*.test</code> hostname.
                  </div>
                )}
                <div className="rounded border border-slate-200 bg-slate-50 p-2.5 font-mono text-[10px] dark:border-slate-800 dark:bg-slate-950">
                  <div>ServerName {effectiveDomain}</div>
                  <div>DocumentRoot &quot;{targetPath}\public&quot;</div>
                  <div>URL (after optional UAC hosts sync): {effectiveUrl}</div>
                </div>
              </div>
            )}
            <div className="flex items-start gap-1.5 rounded border border-sky-200 bg-sky-50 p-2.5 text-[11px] text-sky-900 dark:border-sky-900 dark:bg-sky-950/40 dark:text-sky-200">
              <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>
                Windows <code>hosts</code> is <strong>never</strong> modified automatically. After
                creation, sync your <code>*.test</code> entry under <strong>Local Domains</strong>{" "}
                with diff preview and UAC approval.
              </span>
            </div>
            <label className="flex cursor-pointer items-center gap-1.5 text-[11px]">
              <input
                type="checkbox"
                checked={confirmAck}
                onChange={(e) => setConfirmAck(e.target.checked)}
              />
              Confirm running Composer <code>create-project</code> for{" "}
              <strong>{name.trim() || effectiveFolder}</strong>.
            </label>
          </div>
        )}

        <div className="flex items-center justify-between border-t border-slate-200 pt-3 dark:border-slate-800">
          <button
            type="button"
            onClick={onClose}
            className="rounded border border-slate-300 px-3 py-1 text-[11px] dark:border-slate-600"
          >
            Cancel
          </button>
          <div className="flex gap-2">
            {step > 1 && (
              <button
                type="button"
                onClick={() => setStep((s) => (s === 3 ? 2 : 1))}
                className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] dark:border-slate-600"
              >
                <ChevronLeft className="h-3 w-3" /> Back
              </button>
            )}
            {step < 3 ? (
              <button
                type="button"
                disabled={
                  (step === 1 && (!name.trim() || !folderValid)) ||
                  (step === 2 && (!phpId || !dbValid))
                }
                onClick={() => setStep((s) => (s === 1 ? 2 : 3))}
                className="inline-flex items-center gap-1 rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white disabled:opacity-50 dark:bg-sky-600"
              >
                Next <ChevronRight className="h-3 w-3" />
              </button>
            ) : (
              <button
                type="button"
                disabled={busy || !confirmAck || (configureVhost && !domainValid)}
                onClick={() =>
                  onSubmit({
                    request: {
                      name: name.trim(),
                      folder_name: effectiveFolder,
                      laravel_version: laravelVersion,
                      stability: "stable",
                      php_runtime_id: phpId,
                      composer_runtime_id: compId || null,
                    },
                    domain: configureVhost ? effectiveDomain : null,
                    configureVhost,
                    provisionDb,
                    mysqlInstanceId: provisionDb ? mysqlInstId : null,
                    dbName: effectiveDbName,
                    dbUser: effectiveDbUser,
                  })
                }
                className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white disabled:opacity-50 dark:bg-sky-600"
              >
                Create Project
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
