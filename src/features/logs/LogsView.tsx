import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Copy, Search } from "lucide-react";
import { ErrorExplainerButton } from "../../components/ErrorExplainerButton";
import { AiTroubleshooterCard } from "./AiTroubleshooterCard";
import type { ApacheLogResult, LogTailResult, MysqlLogResult } from "../../types/ipc";

type LogSource = "all" | "app" | "apache" | "mysql" | "laravel";
type LogSeverity = "all" | "error" | "warn" | "info";

interface UnifiedEntry {
  id: string;
  source: Exclude<LogSource, "all">;
  severity: Exclude<LogSeverity, "all">;
  text: string;
}

function classifySeverity(line: string): Exclude<LogSeverity, "all"> {
  if (/error|exception|fatal|crit|failed|denied/i.test(line)) return "error";
  if (/warn|timeout|refused|mismatch|deprecated/i.test(line)) return "warn";
  return "info";
}

interface LogsViewProps {
  logs: LogTailResult | null;
  apacheLogs?: ApacheLogResult | null;
  mysqlLogs?: MysqlLogResult | null;
  laravelLogLines?: string[];
  onNavigate?: (section: string) => void;
}

export function LogsView({
  logs,
  apacheLogs,
  mysqlLogs,
  laravelLogLines = [],
  onNavigate,
}: LogsViewProps) {
  const [source, setSource] = useState<LogSource>("all");
  const [severity, setSeverity] = useState<LogSeverity>("all");
  const [search, setSearch] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);
  const scrollBoxRef = useRef<HTMLDivElement | null>(null);
  const stickToBottomRef = useRef(true);

  const entries = useMemo<UnifiedEntry[]>(() => {
    const out: UnifiedEntry[] = [];
    (logs?.lines ?? []).forEach((text, i) =>
      out.push({ id: `app-${i}`, source: "app", severity: classifySeverity(text), text }),
    );
    (apacheLogs?.lines ?? []).forEach((text, i) =>
      out.push({ id: `ap-${i}`, source: "apache", severity: classifySeverity(text), text }),
    );
    (mysqlLogs?.lines ?? []).forEach((text, i) =>
      out.push({ id: `my-${i}`, source: "mysql", severity: classifySeverity(text), text }),
    );
    laravelLogLines.forEach((text, i) =>
      out.push({ id: `lv-${i}`, source: "laravel", severity: classifySeverity(text), text }),
    );
    return out;
  }, [logs, apacheLogs, mysqlLogs, laravelLogLines]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return entries.filter((e) => {
      if (source !== "all" && e.source !== source) return false;
      if (severity !== "all" && e.severity !== severity) return false;
      if (q && !e.text.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [entries, source, severity, search]);

  useEffect(() => {
    if (!autoScroll || !stickToBottomRef.current) return;
    const box = scrollBoxRef.current;
    if (!box) return;
    box.scrollTop = box.scrollHeight;
  }, [filtered.length, autoScroll]);

  const firstError = filtered.find((f) => f.severity === "error");

  return (
    <div className="space-y-4">
    <section className="ld-card overflow-hidden">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ld-border)] px-3.5 py-2.5 text-xs">
        <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Log source filters">
          {(["all", "app", "apache", "mysql", "laravel"] as const).map((src) => (
            <button
              key={src}
              type="button"
              aria-pressed={source === src}
              onClick={() => setSource(src)}
              className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium capitalize cursor-pointer ${
                source === src
                  ? "nav-pill-active"
                  : "border border-[var(--ld-border)] text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)]"
              }`}
            >
              {src}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="flex items-center gap-1" role="group" aria-label="Log severity filters">
            {(["all", "error", "warn", "info"] as const).map((sev) => (
              <button
                key={sev}
                type="button"
                aria-pressed={severity === sev}
                onClick={() => setSeverity(sev)}
                className={`rounded px-2 py-0.5 text-[10.5px] font-medium capitalize cursor-pointer ${
                  severity === sev
                    ? "bg-slate-900 text-white dark:bg-sky-600"
                    : "border border-[var(--ld-border)] text-[var(--ld-text-muted)]"
                }`}
              >
                {sev}
              </button>
            ))}
          </div>

          <div className="relative">
            <Search className="pointer-events-none absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-slate-400" />
            <input
              type="text"
              aria-label="Filter log lines"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search logs..."
              className="w-40 rounded border border-[var(--ld-border-strong)] py-1 pl-6 pr-2 text-[11px]"
            />
          </div>

          <label className="inline-flex cursor-pointer items-center gap-1 text-[11px] text-[var(--ld-text-secondary)]">
            <input
              type="checkbox"
              checked={autoScroll}
              onChange={(e) => {
                if (e.target.checked) stickToBottomRef.current = true;
                setAutoScroll(e.target.checked);
              }}
            />
            Auto-scroll
          </label>

          <button
            type="button"
            disabled={filtered.length === 0}
            onClick={() => {
              const snippet = filtered
                .slice(-100)
                .map((f) => `[${f.source}:${f.severity}] ${f.text}`)
                .join("\n");
              void navigator.clipboard?.writeText(snippet);
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1800);
            }}
            className="ld-btn px-2 py-1 text-[11px]"
          >
            {copied ? <Check className="h-3 w-3 text-emerald-500" /> : <Copy className="h-3 w-3" />}
            Copy Redacted Snippet
          </button>
        </div>
      </div>

      {firstError && (
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ld-border)] bg-rose-500/8 px-3.5 py-1.5 text-[11px] text-rose-800 dark:text-rose-200">
          <span className="truncate font-mono">{firstError.text}</span>
          <ErrorExplainerButton errorText={firstError.text} onNavigate={onNavigate} />
        </div>
      )}

      <div
        ref={scrollBoxRef}
        onScroll={(e) => {
          const box = e.currentTarget;
          stickToBottomRef.current = box.scrollHeight - box.scrollTop - box.clientHeight <= 40;
        }}
        className="max-h-[65vh] overflow-auto bg-[#111113] p-3 font-mono text-[11px] leading-relaxed text-zinc-200"
      >
        {filtered.length === 0 ? (
          <div className="text-zinc-500">No log lines match the active filters.</div>
        ) : (
          filtered.map((entry) => (
            <div
              key={entry.id}
              className={
                entry.severity === "error"
                  ? "text-rose-400"
                  : entry.severity === "warn"
                    ? "text-amber-300"
                    : "text-zinc-200"
              }
            >
              <span className="mr-2 text-zinc-500">[{entry.source}]</span>
              {entry.text}
            </div>
          ))
        )}
      </div>
    </section>
    <AiTroubleshooterCard sampleLog={firstError?.text ?? ""} />
    </div>
  );
}
