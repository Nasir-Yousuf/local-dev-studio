import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { hasTauriBridge } from "../../api/client";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FolderOpen,
  Lock,
  Package,
  Play,
  Settings2,
  ShieldCheck,
  XCircle,
} from "lucide-react";
import type {
  ComposerAction,
  ComposerConfigSettings,
  ComposerExecutionResult,
  ComposerInstallation,
  ComposerOverview,
  InstallComposerRequest,
} from "../../types/ipc";
import { stripVerbatimPath } from "../../utils/format";

interface ComposerManagerSectionProps {
  overview: ComposerOverview | null;
  config: ComposerConfigSettings | null;
  lastResult: ComposerExecutionResult | null;
  busy: boolean;
  onOpenOfficialUrl: (label: string, url: string) => void;
  onInstallPhar: (request: InstallComposerRequest) => void;
  onSetActive: (composerId: string | null) => void;
  onRunAction: (action: ComposerAction, workingDir: string | null) => void;
  onRequestProjectAction: (
    title: string,
    description: string,
    confirmLabel: string,
    action: ComposerAction,
    workingDir: string,
  ) => void;
  onSaveConfig: (config: ComposerConfigSettings) => void;
}

function ComposerCard({
  item,
  isActive,
  busy,
  onSetActive,
}: {
  item: ComposerInstallation;
  isActive: boolean;
  busy: boolean;
  onSetActive: (id: string | null) => void;
}) {
  return (
    <div className="px-3 py-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="font-medium">
            Composer {item.version ?? "(unprobed)"}
          </span>
          <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
            {item.id}
          </code>
          <span
            className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
              item.state === "Installed"
                ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                : item.state === "Failed"
                  ? "bg-red-50 text-red-700 dark:bg-red-950/60 dark:text-red-300"
                  : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300"
            }`}
          >
            {item.state}
          </span>
          {!item.is_managed && (
            <span className="inline-flex items-center gap-1 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
              <Lock className="h-2.5 w-2.5" /> Read-only ({item.source_label})
            </span>
          )}
          {item.verification_status === "verified" ? (
            <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
              <ShieldCheck className="h-3 w-3" /> Verified
            </span>
          ) : (
            <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
              <AlertTriangle className="h-3 w-3" />{" "}
              {item.verification_status.replace(/_/g, " ")}
            </span>
          )}
          {isActive && (
            <span className="inline-flex items-center gap-1 rounded bg-sky-50 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 dark:bg-sky-950/60 dark:text-sky-300">
              <CheckCircle2 className="h-3 w-3" /> Active
            </span>
          )}
        </div>

        {item.is_managed && (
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
        <div>phar: {stripVerbatimPath(item.phar_path)}</div>
        {item.verified_with_php && <div>php: {stripVerbatimPath(item.verified_with_php)}</div>}
        {item.signature && (
          <div>signature: {item.signature.verified ? "OpenSSL verified" : item.signature.note}</div>
        )}
      </div>

      {item.warnings.map((w) => (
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

export function ComposerManagerSection({
  overview,
  config,
  lastResult,
  busy,
  onOpenOfficialUrl,
  onInstallPhar,
  onSetActive,
  onRunAction,
  onRequestProjectAction,
  onSaveConfig,
}: ComposerManagerSectionProps) {
  const [showInstall, setShowInstall] = useState(false);
  const [showConfig, setShowConfig] = useState(false);

  // Install local PHAR state
  const [id, setId] = useState("");
  const [pharPath, setPharPath] = useState("");
  const [sha384, setSha384] = useState("");
  const [sigPath, setSigPath] = useState("");
  const [pubkeyPath, setPubkeyPath] = useState("");
  const [allowUnverified, setAllowUnverified] = useState(false);

  // Project execution state
  const [projectDir, setProjectDir] = useState("");
  const [packageSpec, setPackageSpec] = useState("");
  const [devDep, setDevDep] = useState(false);

  // Create-project state
  const [cpPackage, setCpPackage] = useState("laravel/laravel");
  const [cpTargetDir, setCpTargetDir] = useState("");
  const [cpVersion, setCpVersion] = useState("");
  const [cpStability, setCpStability] = useState("stable");

  // Config draft state
  const [draftConfig, setDraftConfig] = useState<ComposerConfigSettings | null>(null);

  const activeId = overview?.active_composer_id ?? null;
  const activePhp = overview?.active_php ?? null;
  const canExecute = Boolean(activePhp && activeId) && !busy;

  async function pickFile(target: "phar" | "sig" | "pub") {
    if (!hasTauriBridge()) return;
    const filterMap = {
      phar: { name: "Composer PHAR", extensions: ["phar"] },
      sig: { name: "Signature File", extensions: ["sig"] },
      pub: { name: "PEM Public Key", extensions: ["pub", "pem"] },
    };
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [filterMap[target]],
    });
    if (typeof selected !== "string") return;
    if (target === "phar") setPharPath(selected);
    if (target === "sig") setSigPath(selected);
    if (target === "pub") setPubkeyPath(selected);
  }

  async function pickProjectDir() {
    if (!hasTauriBridge()) return;
    const selected = await open({ multiple: false, directory: true });
    if (typeof selected === "string") setProjectDir(selected);
  }

  function handleInstallSubmit(e: React.FormEvent) {
    e.preventDefault();
    onInstallPhar({
      id: id.trim(),
      phar_path: pharPath.trim(),
      expected_sha384: sha384.trim() || null,
      signature_path: sigPath.trim() || null,
      public_key_path: pubkeyPath.trim() || null,
      allow_unverified: allowUnverified,
      notes: null,
    });
  }

  function triggerModifying(label: string, detail: string, action: ComposerAction) {
    if (!projectDir.trim()) return;
    onRequestProjectAction(
      `Run Composer '${label}'?`,
      `${detail}\n\nTarget project directory:\n${projectDir.trim()}`,
      `Run ${label}`,
      action,
      projectDir.trim(),
    );
  }

  return (
    <section className="rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
        <span className="inline-flex items-center gap-1.5 font-semibold">
          <Package className="h-3.5 w-3.5" /> Composer Manager
        </span>
        <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-500">
          <span>
            PHP:{" "}
            {activePhp ? `PHP ${activePhp.version}` : "None selected"}
          </span>
          <span>·</span>
          <span>Active: {activeId ?? "None"}</span>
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
          <button
            type="button"
            onClick={() => setShowInstall(!showInstall)}
            className="rounded border border-slate-300 px-2 py-0.5 text-[10px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            {showInstall ? "Hide Import" : "Import PHAR"}
          </button>
          <button
            type="button"
            onClick={() => {
              if (!showConfig && config) {
                setDraftConfig({ ...config });
              }
              setShowConfig(!showConfig);
            }}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[10px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <Settings2 className="h-3 w-3" /> Config
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50 px-3 py-1.5 text-[10px] text-slate-600 dark:border-slate-800 dark:bg-slate-950 dark:text-slate-400">
        <span>
          Uses explicit selected PHP (Windows PATH untouched). No automatic downloads or updates.
          External Composer installs are strictly read-only.
        </span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() =>
              onOpenOfficialUrl("Composer Downloads", "https://getcomposer.org/download/")
            }
            className="inline-flex items-center gap-1 text-sky-700 hover:underline dark:text-sky-400"
          >
            <ExternalLink className="h-2.5 w-2.5" /> Official Download
          </button>
          <button
            type="button"
            onClick={() =>
              onOpenOfficialUrl(
                "Composer Public Keys",
                "https://composer.github.io/pubkeys.html",
              )
            }
            className="inline-flex items-center gap-1 text-sky-700 hover:underline dark:text-sky-400"
          >
            <ExternalLink className="h-2.5 w-2.5" /> Public Keys
          </button>
        </div>
      </div>

      {/* Collapsible Import Local PHAR Form */}
      {showInstall && (
        <form
          onSubmit={handleInstallSubmit}
          className="space-y-2 border-b border-slate-200 bg-slate-50 p-3 dark:border-slate-800 dark:bg-slate-950"
        >
          <div className="text-[11px] font-semibold">
            Import Local Official composer.phar (Isolated)
          </div>
          {!activePhp && (
            <div className="flex items-center gap-1 text-[11px] text-amber-700 dark:text-amber-300">
              <AlertTriangle className="h-3 w-3 shrink-0" /> Select a managed PHP version above
              before importing Composer.
            </div>
          )}
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <input
              type="text"
              required
              placeholder="Runtime ID (e.g. composer-2.10.3)"
              value={id}
              onChange={(e) => setId(e.target.value)}
              className="rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
            />
            <div className="flex gap-1">
              <input
                type="text"
                required
                placeholder="Path to composer.phar"
                value={pharPath}
                onChange={(e) => setPharPath(e.target.value)}
                className="flex-1 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
              <button
                type="button"
                onClick={() => void pickFile("phar")}
                className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-800"
              >
                Browse
              </button>
            </div>
          </div>
          <input
            type="text"
            placeholder="Expected SHA-384 hex digest (96 chars, strongly recommended)"
            value={sha384}
            onChange={(e) => setSha384(e.target.value)}
            className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
          />
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <div className="flex gap-1">
              <input
                type="text"
                placeholder="Optional detached .sig file"
                value={sigPath}
                onChange={(e) => setSigPath(e.target.value)}
                className="flex-1 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
              <button
                type="button"
                onClick={() => void pickFile("sig")}
                className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-800"
              >
                .sig
              </button>
            </div>
            <div className="flex gap-1">
              <input
                type="text"
                placeholder="Optional official PEM public key"
                value={pubkeyPath}
                onChange={(e) => setPubkeyPath(e.target.value)}
                className="flex-1 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
              <button
                type="button"
                onClick={() => void pickFile("pub")}
                className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-800"
              >
                .pub
              </button>
            </div>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-600 dark:text-slate-300">
              <input
                type="checkbox"
                checked={allowUnverified}
                onChange={(e) => setAllowUnverified(e.target.checked)}
              />
              Allow unverified local PHAR (only if no SHA-384 provided; mismatch is always blocked)
            </label>
            <button
              type="submit"
              disabled={busy || !activePhp}
              className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600"
            >
              Verify &amp; Import
            </button>
          </div>
        </form>
      )}

      {/* Collapsible Managed Config Editor */}
      {showConfig && draftConfig && (
        <div className="space-y-2 border-b border-slate-200 bg-slate-50 p-3 dark:border-slate-800 dark:bg-slate-950">
          <div className="flex items-center justify-between">
            <span className="text-[11px] font-semibold">
              Isolated Managed Config (backed up on save)
            </span>
            {overview?.config_path && (
              <code className="text-[10px] text-slate-500">
                {stripVerbatimPath(overview.config_path)}
              </code>
            )}
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">Timeout (10–1800s)</span>
              <input
                type="number"
                min={10}
                max={1800}
                value={draftConfig.process_timeout_secs}
                onChange={(e) =>
                  setDraftConfig({
                    ...draftConfig,
                    process_timeout_secs: Number(e.target.value),
                  })
                }
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">Preferred Install</span>
              <select
                value={draftConfig.preferred_install}
                onChange={(e) =>
                  setDraftConfig({ ...draftConfig, preferred_install: e.target.value })
                }
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-900"
              >
                <option value="dist">dist</option>
                <option value="source">source</option>
                <option value="auto">auto</option>
              </select>
            </label>
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">HTTP Proxy (no creds)</span>
              <input
                type="text"
                value={draftConfig.http_proxy ?? ""}
                onChange={(e) =>
                  setDraftConfig({
                    ...draftConfig,
                    http_proxy: e.target.value.trim() || null,
                  })
                }
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
            <label className="space-y-1">
              <span className="block text-[10px] text-slate-500">HTTPS Proxy (no creds)</span>
              <input
                type="text"
                value={draftConfig.https_proxy ?? ""}
                onChange={(e) =>
                  setDraftConfig({
                    ...draftConfig,
                    https_proxy: e.target.value.trim() || null,
                  })
                }
                className="w-full rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
              />
            </label>
          </div>
          <div className="flex justify-end">
            <button
              type="button"
              disabled={busy}
              onClick={() => onSaveConfig(draftConfig)}
              className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600"
            >
              Save Config
            </button>
          </div>
        </div>
      )}

      {/* Managed Installations */}
      {overview && overview.managed.length > 0 && (
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {overview.managed.map((item) => (
            <ComposerCard
              key={item.id}
              item={item}
              isActive={item.id === activeId}
              busy={busy}
              onSetActive={onSetActive}
            />
          ))}
        </div>
      )}

      {/* Global & Project Execution Controls */}
      <div className="space-y-2 border-t border-slate-200 p-3 dark:border-slate-800">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="mr-1 text-[10px] font-semibold uppercase tracking-wide text-slate-500">
            Global Checks:
          </span>
          <button
            type="button"
            disabled={!canExecute}
            onClick={() => onRunAction({ action: "version" }, null)}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <Play className="h-2.5 w-2.5" /> Verify (--version)
          </button>
          <button
            type="button"
            disabled={!canExecute}
            onClick={() => onRunAction({ action: "diagnose" }, null)}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <Play className="h-2.5 w-2.5" /> Diagnose
          </button>
          <button
            type="button"
            disabled={!canExecute}
            onClick={() => onRunAction({ action: "clear_cache" }, null)}
            className="rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            Clear Cache
          </button>
        </div>

        <div className="space-y-1.5 rounded bg-slate-50 p-2 dark:bg-slate-950">
          <div className="flex flex-wrap items-center gap-1.5">
            <input
              type="text"
              placeholder="Select explicit project directory (must contain composer.json)"
              value={projectDir}
              onChange={(e) => setProjectDir(e.target.value)}
              className="flex-1 min-w-[200px] rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
            />
            <button
              type="button"
              onClick={() => void pickProjectDir()}
              className="inline-flex items-center gap-1 rounded border border-slate-300 bg-white px-2 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-800"
            >
              <FolderOpen className="h-3 w-3" /> Project Folder
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              disabled={!canExecute || !projectDir.trim()}
              onClick={() => onRunAction({ action: "validate" }, projectDir.trim())}
              className="rounded border border-slate-300 bg-white px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-800"
            >
              validate
            </button>
            <button
              type="button"
              disabled={!canExecute || !projectDir.trim()}
              onClick={() =>
                onRunAction({ action: "update", dry_run: true }, projectDir.trim())
              }
              className="rounded border border-slate-300 bg-white px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-800"
            >
              update --dry-run
            </button>
            <button
              type="button"
              disabled={!canExecute || !projectDir.trim()}
              onClick={() =>
                triggerModifying(
                  "install",
                  "Installs dependencies and may create/modify vendor/.",
                  { action: "install", no_dev: false, prefer_dist: true },
                )
              }
              className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-[11px] text-amber-800 hover:bg-amber-100 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
            >
              install…
            </button>
            <button
              type="button"
              disabled={!canExecute || !projectDir.trim()}
              onClick={() =>
                triggerModifying(
                  "update",
                  "Updates dependencies and modifies composer.lock and vendor/.",
                  { action: "update", dry_run: false },
                )
              }
              className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-[11px] text-amber-800 hover:bg-amber-100 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
            >
              update…
            </button>
            <button
              type="button"
              disabled={!canExecute || !projectDir.trim()}
              onClick={() =>
                triggerModifying(
                  "dump-autoload",
                  "Regenerates vendor/autoload.php.",
                  { action: "dump_autoload", optimize: true },
                )
              }
              className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-[11px] text-amber-800 hover:bg-amber-100 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
            >
              dump-autoload…
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <input
              type="text"
              placeholder="vendor/package[:^1.0]"
              value={packageSpec}
              onChange={(e) => setPackageSpec(e.target.value)}
              className="w-52 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
            />
            <label className="inline-flex items-center gap-1 text-[10px] text-slate-600 dark:text-slate-400">
              <input
                type="checkbox"
                checked={devDep}
                onChange={(e) => setDevDep(e.target.checked)}
              />
              --dev
            </label>
            <button
              type="button"
              disabled={!canExecute || !projectDir.trim() || !packageSpec.trim()}
              onClick={() =>
                triggerModifying(
                  `require ${packageSpec.trim()}`,
                  `Modifies composer.json, composer.lock, and vendor/ by adding '${packageSpec.trim()}'.`,
                  { action: "require", package: packageSpec.trim(), dev: devDep },
                )
              }
              className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-[11px] text-amber-800 hover:bg-amber-100 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
            >
              require…
            </button>
            <button
              type="button"
              disabled={!canExecute || !projectDir.trim() || !packageSpec.trim()}
              onClick={() =>
                triggerModifying(
                  `remove ${packageSpec.trim()}`,
                  `Modifies composer.json, composer.lock, and vendor/ by removing '${packageSpec.trim()}'.`,
                  { action: "remove", package: packageSpec.trim(), dev: devDep },
                )
              }
              className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-[11px] text-amber-800 hover:bg-amber-100 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
            >
              remove…
            </button>
          </div>
          <div className="mt-2 flex flex-wrap items-center gap-1.5 border-t border-slate-200 pt-2 dark:border-slate-800">
            <span className="text-[10px] font-semibold uppercase tracking-wide text-slate-500">
              Create Project:
            </span>
            <input
              type="text"
              placeholder="laravel/laravel"
              value={cpPackage}
              onChange={(e) => setCpPackage(e.target.value)}
              className="w-36 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
            />
            <input
              type="text"
              placeholder="Empty target dir (outside DataRoot)"
              value={cpTargetDir}
              onChange={(e) => setCpTargetDir(e.target.value)}
              className="min-w-44 flex-1 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
            />
            <input
              type="text"
              placeholder="version (^12.0)"
              value={cpVersion}
              onChange={(e) => setCpVersion(e.target.value)}
              className="w-24 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
            />
            <select
              value={cpStability}
              onChange={(e) => setCpStability(e.target.value)}
              className="rounded border border-slate-300 bg-white px-1.5 py-0.5 text-[10px] dark:border-slate-700 dark:bg-slate-900"
            >
              <option value="stable">stable</option>
              <option value="RC">RC</option>
              <option value="beta">beta</option>
              <option value="alpha">alpha</option>
              <option value="dev">dev</option>
            </select>
            <button
              type="button"
              disabled={!canExecute || !cpPackage.trim() || !cpTargetDir.trim()}
              onClick={() =>
                onRequestProjectAction(
                  `Create Composer project '${cpPackage.trim()}'?`,
                  `Executes guarded 'composer create-project ${cpPackage.trim()}' inside:\n${cpTargetDir.trim()}\n\nNon-empty directories and LocalDev Studio's Data Root are always refused.`,
                  "Create Project",
                  {
                    action: "create_project",
                    package: cpPackage.trim(),
                    target_dir: cpTargetDir.trim(),
                    version: cpVersion.trim() || null,
                    stability: cpStability,
                    prefer_dist: true,
                  },
                  cpTargetDir.trim(),
                )
              }
              className="rounded border border-sky-300 bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-800 hover:bg-sky-100 disabled:opacity-50 dark:border-sky-800 dark:bg-sky-950/60 dark:text-sky-300"
            >
              create-project…
            </button>
          </div>
        </div>
      </div>

      {/* Last Execution Output */}
      {lastResult && (
        <div className="border-t border-slate-200 p-3 dark:border-slate-800">
          <div className="mb-1 flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <span className="inline-flex items-center gap-1.5 font-medium">
              {lastResult.succeeded ? (
                <CheckCircle2 className="h-3.5 w-3.5 text-emerald-600" />
              ) : (
                <XCircle className="h-3.5 w-3.5 text-red-600" />
              )}
              Last: <code>composer {lastResult.action}</code> (exit {lastResult.exit_code ?? "?"},{" "}
              {lastResult.duration_ms} ms, PHP {lastResult.php_version})
            </span>
            {lastResult.modified_project && (
              <span className="rounded bg-amber-50 px-1.5 py-0.5 text-[10px] text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
                Project modified
              </span>
            )}
          </div>
          <pre className="max-h-48 overflow-auto rounded bg-slate-950 p-2 font-mono text-[10px] leading-relaxed text-slate-200">
            {[...lastResult.stdout_lines, ...lastResult.stderr_lines].join("\n") ||
              "(no output)"}
          </pre>
        </div>
      )}

      {/* Read-Only External Composer Installations */}
      {overview && overview.external.length > 0 && (
        <div className="border-t border-slate-200 dark:border-slate-800">
          <div className="bg-slate-50 px-3 py-1 text-[10px] font-semibold uppercase tracking-wide text-slate-500 dark:bg-slate-950">
            Detected External Composer (Read-Only)
          </div>
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {overview.external.map((item) => (
              <ComposerCard
                key={item.phar_path}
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
        <p className="border-t border-slate-200 px-3 py-3 text-[11px] text-slate-500 dark:border-slate-800 dark:text-slate-400">
          No Composer installations detected yet. Select a PHP version and import an official{" "}
          <code>composer.phar</code>.
        </p>
      )}
    </section>
  );
}
