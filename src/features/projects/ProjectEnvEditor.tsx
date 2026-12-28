import { useState } from "react";
import { Eye, EyeOff, Lock, Save } from "lucide-react";
import type { EnvApplyResult, EnvDiffPreview, EnvEdit, EnvView } from "../../types/projects";

interface ProjectEnvEditorProps {
  envView: EnvView | null;
  preview: EnvDiffPreview | null;
  lastApply: EnvApplyResult | null;
  busy: boolean;
  onReload: (revealKeys: string[]) => void;
  onPreview: (edits: EnvEdit[]) => void;
  onApply: (expectedSha256: string, edits: EnvEdit[], confirmed: boolean) => void;
  onClearPreview: () => void;
}

export function ProjectEnvEditor({
  envView,
  preview,
  lastApply,
  busy,
  onReload,
  onPreview,
  onApply,
  onClearPreview,
}: ProjectEnvEditorProps) {
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [newKey, setNewKey] = useState("");
  const [newVal, setNewVal] = useState("");
  const [revealed, setRevealed] = useState<string[]>([]);
  const [confirmChecked, setConfirmChecked] = useState(false);

  if (!envView) {
    return (
      <div className="rounded border border-slate-200 bg-slate-50 p-3 text-xs text-slate-500 dark:border-slate-800 dark:bg-slate-950">
        No <code>.env</code> loaded yet. Click &ldquo;Load .env&rdquo; to inspect masked values.
      </div>
    );
  }

  function toggleReveal(key: string) {
    const next = revealed.includes(key) ? revealed.filter((k) => k !== key) : [...revealed, key];
    setRevealed(next);
    onReload(next);
  }

  function collectEdits(): EnvEdit[] {
    const edits: EnvEdit[] = [];
    for (const [k, v] of Object.entries(drafts)) {
      edits.push({ key: k, value: v, remove: false });
    }
    if (newKey.trim()) {
      edits.push({ key: newKey.trim(), value: newVal, remove: false });
    }
    return edits;
  }

  const pendingEdits = collectEdits();

  return (
    <div className="space-y-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-slate-500">
        <span className="inline-flex items-center gap-1">
          <Lock className="h-3 w-3" /> Secrets masked by default · {envView.line_ending} preserved ·
          backup created before every write
        </span>
        <button
          type="button"
          disabled={busy || pendingEdits.length === 0}
          onClick={() => {
            setConfirmChecked(false);
            onPreview(pendingEdits);
          }}
          className="inline-flex items-center gap-1 rounded bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600"
        >
          <Save className="h-3 w-3" /> Preview Changes…
        </button>
      </div>

      {lastApply && (
        <div className="rounded border border-emerald-200 bg-emerald-50 px-3 py-2 text-[11px] text-emerald-800 dark:border-emerald-900 dark:bg-emerald-950/50 dark:text-emerald-300">
          Updated {lastApply.applied_changes} entr{lastApply.applied_changes === 1 ? "y" : "ies"}.
          {lastApply.backup_path && (
            <div className="mt-0.5 font-mono text-[10px]">Backup: {lastApply.backup_path}</div>
          )}
        </div>
      )}

      <div className="divide-y divide-slate-200 rounded border border-slate-200 dark:divide-slate-800 dark:border-slate-800">
        {envView.entries.map((entry) => {
          const isRevealed = revealed.includes(entry.key);
          const currentVal = entry.key in drafts ? drafts[entry.key] : entry.value;
          return (
            <div
              key={`${entry.key}-${entry.line_number}`}
              className="flex flex-wrap items-center gap-2 px-2.5 py-1.5"
            >
              <code className="w-44 shrink-0 truncate font-semibold text-slate-700 dark:text-slate-200">
                {entry.key}
              </code>
              <input
                aria-label={`Value for ${entry.key}`}
                type={entry.masked && !(entry.key in drafts) ? "password" : "text"}
                value={currentVal}
                placeholder={entry.masked ? "[MASKED]" : ""}
                onChange={(e) =>
                  setDrafts((prev) => ({
                    ...prev,
                    [entry.key]: e.target.value,
                  }))
                }
                className="min-w-0 flex-1 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
              />
              {entry.is_secret && (
                <button
                  type="button"
                  aria-label={isRevealed ? `Mask ${entry.key}` : `Reveal ${entry.key}`}
                  onClick={() => toggleReveal(entry.key)}
                  className="inline-flex items-center gap-1 rounded border border-slate-300 px-1.5 py-0.5 text-[10px] hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
                >
                  {isRevealed ? <EyeOff className="h-3 w-3" /> : <Eye className="h-3 w-3" />}
                  {isRevealed ? "Mask" : "Reveal"}
                </button>
              )}
            </div>
          );
        })}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <input
          type="text"
          placeholder="NEW_KEY"
          value={newKey}
          onChange={(e) => setNewKey(e.target.value)}
          className="w-40 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
        />
        <input
          type="text"
          placeholder="value"
          value={newVal}
          onChange={(e) => setNewVal(e.target.value)}
          className="min-w-0 flex-1 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-950"
        />
      </div>

      {preview && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Confirm .env changes"
          className="space-y-2 rounded border border-amber-300 bg-amber-50 p-3 dark:border-amber-800 dark:bg-amber-950/40"
        >
          <div className="font-semibold text-amber-900 dark:text-amber-200">
            Review .env Diff (secrets remain redacted)
          </div>
          {!preview.has_changes ? (
            <p className="text-[11px] text-slate-600 dark:text-slate-300">No effective changes.</p>
          ) : (
            <div className="space-y-1 font-mono text-[10px]">
              {preview.changes.map((c) => (
                <div key={`${c.kind}-${c.key}`} className="rounded bg-white px-2 py-1 dark:bg-slate-900">
                  <strong>{c.kind.toUpperCase()}</strong> {c.key}:{" "}
                  <span className="text-red-600">{c.before ?? "(none)"}</span> →{" "}
                  <span className="text-emerald-700">{c.after ?? "(removed)"}</span>
                </div>
              ))}
            </div>
          )}
          <label className="flex cursor-pointer items-center gap-1.5 text-[11px]">
            <input
              type="checkbox"
              checked={confirmChecked}
              onChange={(e) => setConfirmChecked(e.target.checked)}
            />
            I reviewed these changes and approve creating a backup and updating <code>.env</code>.
          </label>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => {
                setConfirmChecked(false);
                onClearPreview();
              }}
              className="rounded border border-slate-300 px-2.5 py-1 text-[11px] dark:border-slate-600"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={busy || !preview.has_changes || !confirmChecked}
              onClick={() => {
                onApply(preview.current_sha256, pendingEdits, true);
                setDrafts({});
                setNewKey("");
                setNewVal("");
                setConfirmChecked(false);
              }}
              className="rounded bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white disabled:opacity-50 dark:bg-sky-600"
            >
              Apply .env Changes
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
