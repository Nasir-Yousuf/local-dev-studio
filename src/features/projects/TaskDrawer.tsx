import { AlertTriangle, CheckCircle2, Loader2, RefreshCw, XCircle } from "lucide-react";
import type { TaskSnapshot } from "../../types/ipc";

interface TaskDrawerProps {
  tasks: TaskSnapshot[];
  busy: boolean;
  onRefresh: () => void;
  onCancel: (taskId: string) => void;
}

function TaskStatusPill({ status }: { status: TaskSnapshot["status"] }) {
  if (status === "running") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-sky-50 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 dark:bg-sky-950/60 dark:text-sky-300">
        <Loader2 className="h-2.5 w-2.5 animate-spin" /> Running
      </span>
    );
  }
  if (status === "succeeded") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-2.5 w-2.5" /> Succeeded
      </span>
    );
  }
  if (status === "cancelled") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-2.5 w-2.5" /> Cancelled
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded bg-red-50 px-1.5 py-0.5 text-[10px] font-medium text-red-700 dark:bg-red-950/60 dark:text-red-300">
      <XCircle className="h-2.5 w-2.5" /> Failed
    </span>
  );
}

export function TaskDrawer({ tasks, busy, onRefresh, onCancel }: TaskDrawerProps) {
  const activeCount = tasks.filter((t) => t.status === "running").length;

  return (
    <section
      aria-label="Task activity"
      className="rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900"
    >
      <div className="flex items-center justify-between border-b border-slate-200 px-3 py-2 dark:border-slate-800">
        <div className="font-semibold">
          Tasks{" "}
          <span className="font-normal text-slate-500">
            ({activeCount} active · {tasks.length} recent)
          </span>
        </div>
        <button
          type="button"
          disabled={busy}
          onClick={onRefresh}
          className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[10px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800"
        >
          <RefreshCw className="h-2.5 w-2.5" /> Refresh
        </button>
      </div>

      {tasks.length === 0 ? (
        <p className="px-3 py-3 text-[11px] text-slate-500">No active or recent tasks.</p>
      ) : (
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {tasks.map((t) => (
            <div key={t.id} className="space-y-1 px-3 py-2 text-[11px]">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-1.5">
                  <TaskStatusPill status={t.status} />
                  <span className="font-medium">{t.summary}</span>
                  <code className="text-[10px] text-slate-400">{t.id}</code>
                </div>
                {t.status === "running" && t.cancellable && (
                  <button
                    type="button"
                    onClick={() => onCancel(t.id)}
                    className="rounded border border-red-300 bg-red-50 px-2 py-0.5 text-[10px] font-medium text-red-700 hover:bg-red-100 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300"
                  >
                    Cancel Task
                  </button>
                )}
              </div>
              {t.progress !== null && t.status === "running" && (
                <div className="h-1.5 w-full overflow-hidden rounded bg-slate-200 dark:bg-slate-800">
                  <div
                    className="h-full bg-sky-600 transition-all"
                    style={{ width: `${Math.min(100, Math.max(0, t.progress))}%` }}
                  />
                </div>
              )}
              {t.progress_message && (
                <div className="text-[10px] text-slate-500">{t.progress_message}</div>
              )}
              {t.error_message && (
                <div className="rounded bg-red-50 px-2 py-1 font-mono text-[10px] text-red-700 dark:bg-red-950/40 dark:text-red-300">
                  {t.error_message}
                </div>
              )}
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
