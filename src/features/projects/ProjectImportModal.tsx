import { useState } from "react";
import { AlertTriangle, CheckCircle2, FolderOpen, XCircle } from "lucide-react";
import type { ProjectDiscoveryReport, ProjectRegisterRequest } from "../../types/projects";

interface ProjectImportModalProps {
  open: boolean;
  phpRuntimeIds: string[];
  composerRuntimeIds: string[];
  discovery: ProjectDiscoveryReport | null;
  busy: boolean;
  onPickFolder: () => Promise<string | null>;
  onInspect: (path: string) => void;
  onRegister: (request: ProjectRegisterRequest) => void;
  onClose: () => void;
}

export function ProjectImportModal({
  open,
  phpRuntimeIds,
  composerRuntimeIds,
  discovery,
  busy,
  onPickFolder,
  onInspect,
  onRegister,
  onClose,
}: ProjectImportModalProps) {
  const [pathInput, setPathInput] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [phpId, setPhpId] = useState(phpRuntimeIds[0] ?? "");
  const [compId, setCompId] = useState(composerRuntimeIds[0] ?? "");

  if (!open) return null;

  const effectiveName = displayName.trim() || discovery?.suggested_name || "";

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4"
      role="dialog"
      aria-modal="true"
      aria-label="Import Existing Laravel Project"
    >
      <div className="w-full max-w-lg space-y-3 rounded border border-slate-300 bg-white p-4 text-xs shadow-lg dark:border-slate-700 dark:bg-slate-900">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">Import Existing Laravel Project</h2>
          <span className="text-[10px] text-slate-500">Read-only scan · zero file changes</span>
        </div>

        <div className="flex gap-2">
          <input
            aria-label="Project directory path"
            type="text"
            placeholder="C:\LocalDev\projects\my-app"
            value={pathInput}
            onChange={(e) => setPathInput(e.target.value)}
            className="min-w-0 flex-1 rounded border border-slate-300 bg-white px-2 py-1.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
          />
          <button
            type="button"
            disabled={busy}
            onClick={() => {
              void onPickFolder().then((picked) => {
                if (picked) {
                  setPathInput(picked);
                  onInspect(picked);
                }
              });
            }}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2.5 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
          >
            <FolderOpen className="h-3.5 w-3.5" /> Browse
          </button>
          <button
            type="button"
            disabled={busy || !pathInput.trim()}
            onClick={() => onInspect(pathInput.trim())}
            className="rounded border border-slate-300 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800"
          >
            Inspect
          </button>
        </div>

        {discovery && (
          <div className="space-y-2 rounded border border-slate-200 bg-slate-50 p-3 dark:border-slate-800 dark:bg-slate-950">
            <div className="flex items-center gap-1.5 font-medium">
              {discovery.is_laravel_project ? (
                <CheckCircle2 className="h-3.5 w-3.5 text-emerald-600" />
              ) : (
                <XCircle className="h-3.5 w-3.5 text-red-600" />
              )}
              <span>
                {discovery.is_laravel_project
                  ? `Valid Laravel Project (${discovery.laravel_installed_version ?? discovery.laravel_requirement ?? "detected"})`
                  : "Not a valid Laravel project"}
              </span>
            </div>
            <div className="grid grid-cols-2 gap-1 text-[10px] text-slate-600 dark:text-slate-400">
              <span>PHP requirement: {discovery.php_requirement ?? "unspecified"}</span>
              <span>public/index.php: {discovery.has_public_index ? "Yes" : "No"}</span>
              <span>vendor/autoload.php: {discovery.has_vendor_autoload ? "Yes" : "Missing"}</span>
              <span>.env: {discovery.has_env_file ? "Present (secrets hidden)" : "Missing"}</span>
            </div>
            {discovery.warnings.map((w) => (
              <div key={w} className="flex items-center gap-1 text-[10px] text-amber-700 dark:text-amber-300">
                <AlertTriangle className="h-3 w-3 shrink-0" /> {w}
              </div>
            ))}
            {discovery.issues.map((i) => (
              <div key={i} className="flex items-center gap-1 text-[10px] text-red-700 dark:text-red-300">
                <XCircle className="h-3 w-3 shrink-0" /> {i}
              </div>
            ))}
          </div>
        )}

        <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
          <label className="space-y-1">
            <span className="text-[10px] font-medium">Display Name</span>
            <input
              type="text"
              value={displayName}
              placeholder={discovery?.suggested_name ?? "My App"}
              onChange={(e) => setDisplayName(e.target.value)}
              className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
            />
          </label>
          <label className="space-y-1">
            <span className="text-[10px] font-medium">PHP Runtime</span>
            <select
              value={phpId}
              onChange={(e) => setPhpId(e.target.value)}
              className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="">(Assign later)</option>
              {phpRuntimeIds.map((id) => (
                <option key={id} value={id}>
                  {id}
                </option>
              ))}
            </select>
          </label>
          <label className="space-y-1">
            <span className="text-[10px] font-medium">Composer Runtime</span>
            <select
              value={compId}
              onChange={(e) => setCompId(e.target.value)}
              className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="">(Default)</option>
              {composerRuntimeIds.map((id) => (
                <option key={id} value={id}>
                  {id}
                </option>
              ))}
            </select>
          </label>
        </div>

        <div className="flex justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onClose}
            className="rounded border border-slate-300 px-3 py-1 text-[11px] dark:border-slate-600"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={busy || !discovery?.is_laravel_project || !effectiveName}
            onClick={() =>
              discovery &&
              onRegister({
                name: effectiveName,
                root_path: discovery.root_path,
                php_runtime_id: phpId || null,
                composer_runtime_id: compId || null,
              })
            }
            className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white disabled:opacity-50 dark:bg-sky-600"
          >
            Register Project (Read-only)
          </button>
        </div>
      </div>
    </div>
  );
}
