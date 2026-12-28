import { Play, RotateCw, Square, Trash2 } from "lucide-react";
import type { ProcessDiagnostics, ProcessState, ProcessSummary } from "../../types/ipc";

interface ProcessDiagnosticsPanelProps {
  processes: ProcessSummary[];
  selected: ProcessDiagnostics | null;
  onSelect: (id: string) => void;
  onStart: (id: string) => void;
  onStop: (id: string) => void;
  onRestart: (id: string) => void;
  onClearOutput: (id: string) => void;
}

const STATE_STYLES: Record<ProcessState, string> = {
  NotStarted: "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300",
  Starting: "bg-sky-50 text-sky-700 dark:bg-sky-950/60 dark:text-sky-300",
  Running: "bg-blue-50 text-blue-700 dark:bg-blue-950/60 dark:text-blue-300",
  Healthy: "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300",
  Degraded: "bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300",
  Stopping: "bg-orange-50 text-orange-700 dark:bg-orange-950/60 dark:text-orange-300",
  Stopped: "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300",
  Crashed: "bg-red-50 text-red-700 dark:bg-red-950/60 dark:text-red-300",
  Failed: "bg-red-50 text-red-700 dark:bg-red-950/60 dark:text-red-300",
};

function isActive(state: ProcessState): boolean {
  return (
    state === "Starting" ||
    state === "Running" ||
    state === "Healthy" ||
    state === "Degraded" ||
    state === "Stopping"
  );
}

export function ProcessStateBadge({ state }: { state: ProcessState }) {
  return (
    <span
      className={`inline-flex items-center rounded px-1.5 py-0.5 text-[11px] font-medium ${STATE_STYLES[state]}`}
    >
      {state}
    </span>
  );
}

export function ProcessDiagnosticsPanel({
  processes,
  selected,
  onSelect,
  onStart,
  onStop,
  onRestart,
  onClearOutput,
}: ProcessDiagnosticsPanelProps) {
  if (processes.length === 0) {
    return (
      <section className="rounded border border-slate-200 bg-white p-4 text-xs dark:border-slate-800 dark:bg-slate-900">
        <div className="font-semibold text-slate-900 dark:text-slate-100">
          Process Supervisor Ready
        </div>
        <p className="mt-1 text-[11px] leading-relaxed text-slate-600 dark:text-slate-400">
          No supervised processes are registered yet. The Windows Job Object engine, PID identity
          guards, graceful shutdown controls, and health monitors are active and ready for PHP,
          Apache, MySQL, and Composer managers in Phase 3.
        </p>
      </section>
    );
  }

  return (
    <div className="space-y-4">
      <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div className="border-b border-slate-200 px-3 py-2 text-xs font-semibold dark:border-slate-800">
          Managed Processes ({processes.length})
        </div>
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {processes.map((proc) => {
            const active = isActive(proc.state);
            const isSelected = selected?.summary.id === proc.id;
            return (
              <div
                key={proc.id}
                className={`flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs ${
                  isSelected ? "bg-slate-50 dark:bg-slate-800/50" : ""
                }`}
              >
                <button
                  type="button"
                  onClick={() => onSelect(proc.id)}
                  className="flex items-center gap-2 text-left"
                >
                  <span className="font-medium">{proc.display_name}</span>
                  <ProcessStateBadge state={proc.state} />
                  {proc.identity && (
                    <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      PID {proc.identity.pid}
                    </code>
                  )}
                  {proc.expected_port && (
                    <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      :{proc.expected_port}
                    </code>
                  )}
                </button>
                <div className="flex items-center gap-1">
                  {!active ? (
                    <button
                      type="button"
                      onClick={() => onStart(proc.id)}
                      className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                    >
                      <Play className="h-3 w-3" /> Start
                    </button>
                  ) : (
                    <>
                      <button
                        type="button"
                        onClick={() => onRestart(proc.id)}
                        className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                      >
                        <RotateCw className="h-3 w-3" /> Restart
                      </button>
                      <button
                        type="button"
                        onClick={() => onStop(proc.id)}
                        className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-1 text-[11px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                      >
                        <Square className="h-3 w-3" /> Stop
                      </button>
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {selected && (
        <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center justify-between border-b border-slate-200 px-3 py-2 text-xs dark:border-slate-800">
            <span className="font-semibold">Diagnostics: {selected.summary.display_name}</span>
            <button
              type="button"
              onClick={() => onClearOutput(selected.summary.id)}
              className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              <Trash2 className="h-3 w-3" /> Clear Output
            </button>
          </div>
          <div className="space-y-3 p-3 text-[11px]">
            <dl className="grid grid-cols-2 gap-x-4 gap-y-1 sm:grid-cols-4">
              <div>
                <dt className="text-slate-500">Exit Code</dt>
                <dd className="font-mono">{selected.summary.exit_code ?? "—"}</dd>
              </div>
              <div>
                <dt className="text-slate-500">Restarts</dt>
                <dd className="font-mono">{selected.summary.restart_count}</dd>
              </div>
              <div>
                <dt className="text-slate-500">Startup / Shutdown</dt>
                <dd className="font-mono">
                  {selected.summary.startup_duration_ms ?? "—"} ms /{" "}
                  {selected.summary.shutdown_duration_ms ?? "—"} ms
                </dd>
              </div>
              <div>
                <dt className="text-slate-500">Job Processes</dt>
                <dd className="font-mono">
                  {selected.summary.job_active_processes ?? "—"} (kill-on-close:{" "}
                  {selected.summary.kill_on_job_close ? "yes" : "no"})
                </dd>
              </div>
            </dl>

            {selected.summary.last_failure_reason && (
              <div className="rounded border border-red-200 bg-red-50 px-2 py-1.5 text-red-800 dark:border-red-900 dark:bg-red-950/40 dark:text-red-300">
                {selected.summary.last_failure_reason}
              </div>
            )}

            {selected.summary.last_health && (
              <div className="rounded border border-slate-200 bg-slate-50 px-2 py-1.5 dark:border-slate-700 dark:bg-slate-800/50">
                Health: {selected.summary.last_health.ok ? "OK" : "FAIL"} (
                {selected.summary.last_health.latency_ms} ms) —{" "}
                {selected.summary.last_health.message}
              </div>
            )}

            <div>
              <div className="mb-1 font-medium text-slate-700 dark:text-slate-300">
                Captured Output (Redacted)
              </div>
              <pre className="max-h-48 overflow-auto rounded bg-slate-950 p-2 font-mono text-[10px] text-slate-200">
                {[...selected.stdout_lines, ...selected.stderr_lines.map((l) => `[stderr] ${l}`)]
                  .join("\n") || "No output captured."}
              </pre>
            </div>

            {selected.transitions.length > 0 && (
              <div>
                <div className="mb-1 font-medium text-slate-700 dark:text-slate-300">
                  State Transitions
                </div>
                <div className="max-h-36 space-y-0.5 overflow-auto font-mono text-[10px] text-slate-600 dark:text-slate-400">
                  {selected.transitions.map((t, i) => (
                    <div key={`${t.timestamp}-${i}`}>
                      {t.timestamp} · {t.from} → {t.to} · {t.reason}
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </section>
      )}
    </div>
  );
}
