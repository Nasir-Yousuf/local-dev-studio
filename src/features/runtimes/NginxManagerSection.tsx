import { useState } from "react";
import { CheckCircle2, FileText, Play, RefreshCw, ShieldCheck, Square } from "lucide-react";
import type {
  NginxInstallation,
  NginxLogResult,
  NginxValidationReport,
} from "../../types/ipc";
import { stripVerbatimPath } from "../../utils/format";

interface NginxManagerSectionProps {
  installations: NginxInstallation[];
  port: number;
  autoPortFrom?: number | null;
  running: boolean;
  pid?: number | null;
  busy: boolean;
  validationReport: NginxValidationReport | null;
  logs: NginxLogResult | null;
  onStart: () => void;
  onStop: () => void;
  onReload: () => void;
  onValidate: () => void;
  onLoadLogs: (kind: "error" | "access") => void;
}

export function NginxManagerSection({
  installations,
  port,
  autoPortFrom,
  running,
  pid,
  busy,
  validationReport,
  logs,
  onStart,
  onStop,
  onReload,
  onValidate,
  onLoadLogs,
}: NginxManagerSectionProps) {
  const [logKind, setLogKind] = useState<"error" | "access">("error");
  const active = installations.find((i) => i.is_default) ?? installations[0] ?? null;

  return (
    <div className="space-y-5">
      <div className="ld-surface p-5">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="space-y-1">
            <h3 className="text-[15px] font-semibold text-[var(--ld-text)]">
              Nginx for Windows {active ? active.version : "(Not installed)"}
            </h3>
            <p className="text-[12.5px] text-[var(--ld-text-secondary)]">
              Bundled standalone web server (BSD-2-Clause) with isolated loopback{" "}
              <code className="font-mono">php-cgi.exe</code> FastCGI pools and instant{" "}
              <code className="font-mono">.test</code> domains.
            </p>
            <div className="flex flex-wrap items-center gap-3 pt-1 text-[12px] text-[var(--ld-text-secondary)]">
              <span className="font-mono text-[var(--ld-text)]">
                127.0.0.1:{port}
                {autoPortFrom && autoPortFrom !== port ? ` (auto from ${autoPortFrom})` : ""}
              </span>
              {pid && <span className="font-mono">PID {pid}</span>}
              <span
                className={
                  running
                    ? "inline-flex items-center gap-1 font-medium text-emerald-600 dark:text-emerald-400"
                    : "text-[var(--ld-text-secondary)]"
                }
              >
                {running ? "Running" : "Stopped"}
              </span>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {!running ? (
              <button
                type="button"
                disabled={busy || !active}
                onClick={onStart}
                className="ld-btn-primary inline-flex items-center gap-1.5 px-3 py-1.5 text-[12.5px]"
              >
                <Play className="h-3.5 w-3.5" /> Start Nginx
              </button>
            ) : (
              <>
                <button
                  type="button"
                  disabled={busy}
                  onClick={onReload}
                  className="ld-btn inline-flex items-center gap-1.5 px-3 py-1.5 text-[12.5px]"
                >
                  <RefreshCw className="h-3.5 w-3.5" /> Reload
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={onStop}
                  className="ld-btn inline-flex items-center gap-1.5 px-3 py-1.5 text-[12.5px]"
                >
                  <Square className="h-3.5 w-3.5" /> Stop
                </button>
              </>
            )}
            <button
              type="button"
              disabled={busy || !active}
              onClick={onValidate}
              className="ld-btn inline-flex items-center gap-1.5 px-3 py-1.5 text-[12.5px]"
            >
              <ShieldCheck className="h-3.5 w-3.5" /> Test Config
            </button>
          </div>
        </div>

        {active && (
          <div className="mt-3 rounded-md border border-[var(--ld-border)] bg-slate-50/70 px-3 py-2 font-mono text-[11.5px] text-[var(--ld-text-secondary)] dark:bg-zinc-900/50">
            {stripVerbatimPath(active.install_dir)}
          </div>
        )}

        {validationReport && (
          <div
            className={`mt-3 rounded-md border px-3 py-2 text-[12px] ${
              validationReport.valid
                ? "border-emerald-300/70 bg-emerald-50/70 text-emerald-900 dark:border-emerald-500/30 dark:bg-emerald-950/30 dark:text-emerald-200"
                : "border-red-300/70 bg-red-50/70 text-red-900 dark:border-red-500/30 dark:bg-red-950/30 dark:text-red-200"
            }`}
          >
            <div className="flex items-center gap-1.5 font-medium">
              <CheckCircle2 className="h-3.5 w-3.5" />
              {validationReport.valid ? "nginx.conf syntax is OK" : "nginx.conf validation failed"}
            </div>
            {validationReport.output && (
              <pre className="mt-1.5 overflow-x-auto whitespace-pre-wrap font-mono text-[11px]">
                {validationReport.output}
              </pre>
            )}
          </div>
        )}
      </div>

      <div className="ld-surface p-5">
        <div className="flex flex-wrap items-center justify-between gap-2 pb-3">
          <h4 className="inline-flex items-center gap-1.5 text-[13.5px] font-semibold text-[var(--ld-text)]">
            <FileText className="h-4 w-4 text-slate-400" /> Nginx Logs
          </h4>
          <div className="flex items-center gap-2">
            {(["error", "access"] as const).map((k) => (
              <button
                key={k}
                type="button"
                onClick={() => {
                  setLogKind(k);
                  onLoadLogs(k);
                }}
                className={`rounded-full px-2.5 py-1 text-[11.5px] font-medium cursor-pointer ${
                  logKind === k
                    ? "bg-[var(--ld-accent)] text-white"
                    : "border border-[var(--ld-border)] text-[var(--ld-text-secondary)] hover:text-[var(--ld-text)]"
                }`}
              >
                {k === "error" ? "error.log" : "access.log"}
              </button>
            ))}
            <button
              type="button"
              disabled={busy}
              onClick={() => onLoadLogs(logKind)}
              className="ld-btn px-2.5 py-1 text-[11.5px]"
            >
              Refresh
            </button>
          </div>
        </div>
        <pre className="max-h-60 overflow-auto rounded-md border border-[var(--ld-border)] bg-slate-950 p-3 font-mono text-[11.5px] text-slate-200">
          {logs && logs.lines.length > 0 ? logs.lines.join("\n") : "No log lines recorded yet."}
        </pre>
      </div>
    </div>
  );
}
