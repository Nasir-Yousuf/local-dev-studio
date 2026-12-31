import { useEffect, useRef, useState } from "react";
import { CornerDownLeft, ExternalLink, Terminal, Trash2 } from "lucide-react";
import {
  getProjectServerLogs,
  runProjectPhpInfo,
  runProjectTerminalArtisan,
  runProjectTerminalComposer,
} from "../../api/projects";
import { hasTauriBridge } from "../../api/client";
import type { ArtisanAction } from "../../types/projects";

export interface TerminalEntry {
  id: string;
  text: string;
  tone: "cmd" | "info" | "ok" | "warn" | "error" | "muted";
}

interface ProjectTerminalPanelProps {
  projectId: string;
  projectName: string;
  serverRunning?: boolean;
  onRunArtisan: (projectId: string, action: ArtisanAction) => Promise<void> | void;
  onOpenExternalPowerShell: (projectId: string) => void;
  onClearExternal?: () => void;
  compact?: boolean;
}

const QUICK_COMMANDS = [
  "php artisan about",
  "php artisan route:list",
  "php artisan migrate:status",
  "php artisan schedule:run",
  "php artisan optimize:clear",
  "php -v",
];

const SAFE_ARTISAN_MAP: Record<string, ArtisanAction> = {
  about: { action: "about" },
  "route:list": { action: "route_list", json: false },
  "migrate:status": { action: "migrate_status" },
  "config:clear": { action: "config_clear" },
  "cache:clear": { action: "cache_clear" },
  "route:clear": { action: "route_clear" },
  "view:clear": { action: "view_clear" },
  "optimize:clear": { action: "optimize_clear" },
  "schedule:run": { action: "schedule_run" },
};

const MUTATING_ARTISAN_MAP: Record<string, { label: string; action: ArtisanAction }> = {
  migrate: { label: "migrate", action: { action: "migrate", confirmed: true } },
  "key:generate": { label: "key:generate", action: { action: "key_generate", confirmed: true } },
  "db:seed": { label: "db:seed", action: { action: "db_seed", confirmed: true } },
};

function classifyLineTone(line: string): TerminalEntry["tone"] {
  if (/200 OK|201 Created|SUCCESS|Ready/i.test(line)) return "ok";
  if (/302 Found|304 Not Modified|WARN/i.test(line)) return "warn";
  if (/404|500|ERROR|FAILED|Exception/i.test(line)) return "error";
  if (line.startsWith("$ ")) return "cmd";
  return "info";
}

export function ProjectTerminalPanel({
  projectId,
  projectName,
  serverRunning = false,
  onRunArtisan,
  onOpenExternalPowerShell,
  compact = false,
}: ProjectTerminalPanelProps) {
  const bridgeAvailable = hasTauriBridge();
  const [input, setInput] = useState("");
  const [history, setHistory] = useState<string[]>([]);
  const [histIdx, setHistIdx] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [pendingConfirm, setPendingConfirm] = useState<{
    raw: string;
    label: string;
    action: ArtisanAction;
  } | null>(null);
  const [entries, setEntries] = useState<TerminalEntry[]>(() =>
    bridgeAvailable
      ? [
          {
            id: "init-1",
            text: `LocalDev Terminal ready for ${projectName}. Type "help" for allow-listed commands or open PowerShell for full shell access.`,
            tone: "muted",
          },
        ]
      : [
          { id: "p-1", text: "$ php artisan serve --port=8000", tone: "cmd" },
          { id: "p-2", text: "[2026-12-30 18:50:21] INFO  Server started on http://starter-blog.test", tone: "info" },
          { id: "p-3", text: "[2026-12-30 18:50:22] INFO  PHP 8.4.29 Development Server running...", tone: "info" },
          { id: "p-4", text: "[2026-12-30 18:51:04] GET   / ........................... 200 OK", tone: "ok" },
          { id: "p-5", text: "[2026-12-30 18:51:08] GET   /api/user ................... 200 OK", tone: "ok" },
          { id: "p-6", text: "[2026-12-30 18:51:12] POST  /login ...................... 302 Found", tone: "warn" },
          { id: "p-7", text: "[2026-12-30 18:51:13] GET   /dashboard .................. 200 OK", tone: "ok" },
          { id: "p-8", text: "$ php artisan schedule:run", tone: "cmd" },
          { id: "p-9", text: "No scheduled commands are ready to run.", tone: "muted" },
        ],
  );
  const scrollBoxRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const stickToBottomRef = useRef(true);
  const lastSeqRef = useRef<number>(0);

  function append(lines: TerminalEntry[]) {
    setEntries((prev) => [...prev.slice(-250), ...lines]);
  }

  useEffect(() => {
    lastSeqRef.current = 0;
    stickToBottomRef.current = true;
  }, [projectId]);

  // Poll live redacted `artisan serve` stdout/stderr using monotonic sequence cursors so
  // repeated identical HTTP requests or warnings are never dropped.
  useEffect(() => {
    if (!bridgeAvailable || !serverRunning) return;
    let cancelled = false;
    const poll = async () => {
      try {
        const res = await getProjectServerLogs(projectId);
        if (cancelled) return;
        const incoming =
          res.entries && res.entries.length > 0
            ? res.entries
            : res.lines.map((text, idx) => ({
                seq: idx + 1,
                stream: "stdout",
                text,
              }));
        const freshEntries = incoming.filter((entry) => entry.seq > lastSeqRef.current);
        if (freshEntries.length === 0) return;
        lastSeqRef.current = freshEntries[freshEntries.length - 1].seq;
        const mapped: TerminalEntry[] = freshEntries.map((entry) => ({
          id: `srv-${projectId}-${entry.seq}`,
          text: entry.text,
          tone: entry.stream === "stderr" ? "error" : classifyLineTone(entry.text),
        }));
        setEntries((prev) => [...prev.slice(-250), ...mapped]);
      } catch {
        /* ignore transient polling failures */
      }
    };
    void poll();
    const timer = window.setInterval(() => void poll(), 2500);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [bridgeAvailable, projectId, serverRunning]);

  useEffect(() => {
    if (!stickToBottomRef.current) return;
    const box = scrollBoxRef.current;
    if (!box) return;
    box.scrollTop = box.scrollHeight;
  }, [entries.length]);

  async function executeCommand(rawCmd: string) {
    const cmd = rawCmd.trim();
    if (!cmd) return;
    stickToBottomRef.current = true;
    setHistory((prev) => [cmd, ...prev.filter((h) => h !== cmd)].slice(0, 30));
    setHistIdx(null);
    setInput("");
    setPendingConfirm(null);

    if (cmd === "clear" || cmd === "cls") {
      setEntries([]);
      return;
    }

    append([{ id: `c-${Date.now()}`, text: `$ ${cmd}`, tone: "cmd" }]);

    if (cmd === "help") {
      append([
        {
          id: `h-${Date.now()}-1`,
          text: "Supported fast commands (typed, shell-free per SECURITY.md):",
          tone: "muted",
        },
        {
          id: `h-${Date.now()}-2`,
          text: "  php artisan <subcommand> [args] | composer <subcommand> [args]",
          tone: "info",
        },
        {
          id: `h-${Date.now()}-3`,
          text: "  php -v | php -m | clear | help",
          tone: "info",
        },
        {
          id: `h-${Date.now()}-4`,
          text: "Need git, npm, or interactive prompts? Click 'External PowerShell' on the right.",
          tone: "muted",
        },
      ]);
      return;
    }

    const lower = cmd.toLowerCase();

    if (lower === "php -v" || lower === "php -m") {
      if (!bridgeAvailable) {
        append([
          {
            id: `pv-${Date.now()}`,
            text:
              lower === "php -v"
                ? "PHP 8.4.29 (cli) (preview mode — run inside desktop shell for live output)"
                : "[PHP Modules] curl, fileinfo, mbstring, mysqli, openssl, pdo_mysql, pdo_sqlite, zip",
            tone: "ok",
          },
        ]);
        return;
      }
      setBusy(true);
      try {
        const res = await runProjectPhpInfo(
          projectId,
          lower === "php -v" ? "version" : "modules",
        );
        append([
          ...res.stdout_lines.map((l, i) => ({
            id: `po-${Date.now()}-${i}`,
            text: l,
            tone: "info" as const,
          })),
          ...res.stderr_lines.map((l, i) => ({
            id: `pe-${Date.now()}-${i}`,
            text: l,
            tone: "error" as const,
          })),
        ]);
      } catch (e) {
        append([{ id: `perr-${Date.now()}`, text: String(e), tone: "error" }]);
      } finally {
        setBusy(false);
      }
      return;
    }

    if (lower.startsWith("php artisan ")) {
      const restArgs = cmd.slice("php artisan ".length).trim().split(/\s+/).filter(Boolean);
      const sub = restArgs.join(" ").toLowerCase();
      const safe = SAFE_ARTISAN_MAP[sub];
      if (safe) {
        if (!bridgeAvailable) {
          append([
            {
              id: `pa-${Date.now()}`,
              text: `[preview] Dispatched php artisan ${sub} (launch desktop app for live execution).`,
              tone: "ok",
            },
          ]);
          return;
        }
        setBusy(true);
        try {
          await onRunArtisan(projectId, safe);
          append([
            {
              id: `pa-ok-${Date.now()}`,
              text: `Completed php artisan ${sub}. View full output above or in Logs & Runtime.`,
              tone: "ok",
            },
          ]);
        } catch (e) {
          append([{ id: `pa-e-${Date.now()}`, text: String(e), tone: "error" }]);
        } finally {
          setBusy(false);
        }
        return;
      }

      const mutating = MUTATING_ARTISAN_MAP[sub];
      if (mutating) {
        setPendingConfirm({ raw: cmd, label: mutating.label, action: mutating.action });
        append([
          {
            id: `pm-${Date.now()}`,
            text: `Confirmation required: '${cmd}' mutates your database or .env. Click Confirm below to run.`,
            tone: "warn",
          },
        ]);
        return;
      }

      if (restArgs.length > 0) {
        if (!bridgeAvailable) {
          append([
            {
              id: `pa-prev-${Date.now()}`,
              text: `[preview] Dispatched php artisan ${restArgs.join(" ")} (desktop app required for live execution).`,
              tone: "ok",
            },
          ]);
          return;
        }
        setBusy(true);
        try {
          const res = await runProjectTerminalArtisan(projectId, restArgs);
          append([
            ...res.stdout_lines.map((l, i) => ({
              id: `tao-${Date.now()}-${i}`,
              text: l,
              tone: "info" as const,
            })),
            ...res.stderr_lines.map((l, i) => ({
              id: `tae-${Date.now()}-${i}`,
              text: l,
              tone: "error" as const,
            })),
          ]);
          if (res.stdout_lines.length === 0 && res.stderr_lines.length === 0) {
            append([
              {
                id: `ta-done-${Date.now()}`,
                text: `Exited with code ${res.exit_code ?? "?"} (${res.duration_ms}ms).`,
                tone: res.succeeded ? "ok" : "error",
              },
            ]);
          }
        } catch (e) {
          const msg =
            typeof e === "object" && e !== null && "message" in e
              ? String((e as { message: unknown }).message)
              : String(e);
          append([{ id: `ta-err-${Date.now()}`, text: msg, tone: "error" }]);
        } finally {
          setBusy(false);
        }
        return;
      }
    }

    if (lower.startsWith("composer ")) {
      const restArgs = cmd.slice("composer ".length).trim().split(/\s+/).filter(Boolean);
      if (restArgs.length > 0) {
        if (!bridgeAvailable) {
          append([
            {
              id: `cmp-prev-${Date.now()}`,
              text: `[preview] Dispatched composer ${restArgs.join(" ")} (desktop app required for live execution).`,
              tone: "ok",
            },
          ]);
          return;
        }
        setBusy(true);
        try {
          const res = await runProjectTerminalComposer(projectId, restArgs);
          append([
            ...res.stdout_lines.map((l, i) => ({
              id: `tco-${Date.now()}-${i}`,
              text: l,
              tone: "info" as const,
            })),
            ...res.stderr_lines.map((l, i) => ({
              id: `tce-${Date.now()}-${i}`,
              text: l,
              tone: "error" as const,
            })),
          ]);
          if (res.stdout_lines.length === 0 && res.stderr_lines.length === 0) {
            append([
              {
                id: `tc-done-${Date.now()}`,
                text: `Exited with code ${res.exit_code ?? "?"} (${res.duration_ms}ms).`,
                tone: res.succeeded ? "ok" : "error",
              },
            ]);
          }
        } catch (e) {
          const msg =
            typeof e === "object" && e !== null && "message" in e
              ? String((e as { message: unknown }).message)
              : String(e);
          append([{ id: `tc-err-${Date.now()}`, text: msg, tone: "error" }]);
        } finally {
          setBusy(false);
        }
        return;
      }
    }

    append([
      {
        id: `u-${Date.now()}`,
        text: `Command not in safe allow-list. Type "help" for built-in commands or click "External PowerShell" to run unrestricted commands.`,
        tone: "warn",
      },
    ]);
  }

  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="inline-flex items-center gap-1.5 text-[10.5px] font-semibold uppercase tracking-wider text-slate-500 dark:text-zinc-400">
          <Terminal className="h-3 w-3" />
          Terminal &amp; Artisan Log
        </span>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setEntries([])}
            className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] text-slate-500 hover:bg-[var(--ld-bg-hover)] hover:text-slate-800 dark:text-zinc-400 dark:hover:text-zinc-100 cursor-pointer"
          >
            <Trash2 className="h-2.5 w-2.5" /> Clear
          </button>
          <button
            type="button"
            onClick={() => onOpenExternalPowerShell(projectId)}
            className="ld-btn px-2 py-0.5 text-[10.5px]"
          >
            <ExternalLink className="h-2.5 w-2.5" /> External PowerShell
          </button>
        </div>
      </div>

      {/* Dark Console Surface — clicking anywhere inside focuses the command input */}
      <div
        className="ld-terminal cursor-text overflow-hidden"
        onClick={(e) => {
          const target = e.target as HTMLElement;
          if (target.closest("button, a, input, label, select, textarea")) return;
          if (window.getSelection()?.toString()) return;
          inputRef.current?.focus();
        }}
      >
        <div
          ref={scrollBoxRef}
          onScroll={(e) => {
            const box = e.currentTarget;
            stickToBottomRef.current = box.scrollHeight - box.scrollTop - box.clientHeight <= 40;
          }}
          className={`${compact ? "max-h-44 min-h-[140px]" : "max-h-60 min-h-[180px]"} overflow-y-auto p-3 text-[11.5px] leading-[1.6]`}
        >
          {entries.length === 0 ? (
            <div className="text-zinc-500">Console cleared.</div>
          ) : (
            entries.map((entry) => (
              <div
                key={entry.id}
                className={
                  entry.tone === "cmd"
                    ? "font-medium text-zinc-100"
                    : entry.tone === "ok"
                      ? "text-emerald-400"
                      : entry.tone === "warn"
                        ? "text-amber-300"
                        : entry.tone === "error"
                          ? "text-rose-400"
                          : entry.tone === "muted"
                            ? "text-zinc-400"
                            : "text-zinc-300"
                }
              >
                {entry.text}
              </div>
            ))
          )}
        </div>

        {/* Inline confirmation banner for mutating commands */}
        {pendingConfirm && (
          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-white/10 bg-amber-950/50 px-3 py-1.5 text-[11px] text-amber-200">
            <span>
              Confirm running <code>{pendingConfirm.raw}</code>?
            </span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setPendingConfirm(null)}
                className="rounded border border-white/20 px-2 py-0.5 text-[10.5px] text-zinc-200 hover:bg-white/10 cursor-pointer"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => {
                  const target = pendingConfirm;
                  setPendingConfirm(null);
                  setBusy(true);
                  void Promise.resolve(onRunArtisan(projectId, target.action))
                    .then(() =>
                      append([
                        {
                          id: `ok-${Date.now()}`,
                          text: `Confirmed & finished php artisan ${target.label}.`,
                          tone: "ok",
                        },
                      ]),
                    )
                    .catch((e) =>
                      append([{ id: `er-${Date.now()}`, text: String(e), tone: "error" }]),
                    )
                    .finally(() => setBusy(false));
                }}
                className="rounded bg-amber-500 px-2.5 py-0.5 text-[10.5px] font-semibold text-zinc-950 hover:bg-amber-400 cursor-pointer"
              >
                Confirm &amp; Run
              </button>
            </div>
          </div>
        )}

        {/* Interactive command input */}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void executeCommand(input);
          }}
          className="flex items-center gap-2 border-t border-white/10 bg-[#0c0c0e] px-3 py-2"
        >
          <span className="select-none text-zinc-500">$</span>
          <input
            ref={inputRef}
            type="text"
            aria-label="Terminal command input"
            disabled={busy}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowUp" && history.length > 0) {
                e.preventDefault();
                const next = histIdx === null ? 0 : Math.min(history.length - 1, histIdx + 1);
                setHistIdx(next);
                setInput(history[next]);
              } else if (e.key === "ArrowDown" && histIdx !== null) {
                e.preventDefault();
                const next = histIdx - 1;
                if (next < 0) {
                  setHistIdx(null);
                  setInput("");
                } else {
                  setHistIdx(next);
                  setInput(history[next]);
                }
              }
            }}
            placeholder="php artisan about  |  composer show  (or help)"
            className="min-w-0 flex-1 border-0 bg-transparent font-mono text-[11.5px] text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:ring-0"
          />
          <button
            type="submit"
            disabled={busy || !input.trim()}
            className="inline-flex items-center gap-1 rounded bg-white/10 px-2 py-0.5 text-[10.5px] text-zinc-200 hover:bg-white/20 disabled:opacity-40 cursor-pointer"
          >
            Run <CornerDownLeft className="h-2.5 w-2.5" />
          </button>
        </form>
      </div>

      {/* Quick command chips */}
      <div className="flex flex-wrap gap-1.5">
        {QUICK_COMMANDS.map((cmd) => (
          <button
            key={cmd}
            type="button"
            disabled={busy}
            onClick={() => void executeCommand(cmd)}
            className="rounded border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-2 py-0.5 font-mono text-[10px] text-slate-600 transition hover:border-slate-400 hover:text-slate-900 disabled:opacity-50 dark:text-zinc-400 dark:hover:border-zinc-500 dark:hover:text-zinc-100 cursor-pointer"
          >
            {cmd}
          </button>
        ))}
      </div>
    </div>
  );
}
