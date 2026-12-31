import { useEffect, useState } from "react";
import { Check, Copy, Mail, Play, Square, Trash2 } from "lucide-react";
import { hasTauriBridge } from "../../api/client";
import {
  clearCapturedEmails,
  getMailCatcherStatus,
  listCapturedEmails,
  startMailCatcher,
  stopMailCatcher,
  type CapturedEmail,
  type MailCatcherStatus,
} from "../../api/tools";
import { formatError } from "../../utils/format";

function formatMailError(err: unknown, port: number): string {
  const formatted = formatError(err);
  if (/addrinuse|address already in use|10048|only one usage of each socket address/i.test(formatted)) {
    if (/already in use/i.test(formatted)) return formatted;
    return `Port ${port} is in use by another app (for example, Mailpit). Stop that app or point your project to its existing SMTP port.`;
  }
  return formatted;
}

const DEFAULT_ENV_SNIPPET =
  "MAIL_MAILER=smtp\nMAIL_HOST=127.0.0.1\nMAIL_PORT=1025\nMAIL_USERNAME=null\nMAIL_PASSWORD=null\nMAIL_ENCRYPTION=null";

export function MailCatcherPanel() {
  const bridge = hasTauriBridge();
  const [status, setStatus] = useState<MailCatcherStatus | null>(null);
  const [messages, setMessages] = useState<CapturedEmail[]>([]);
  const [selected, setSelected] = useState<CapturedEmail | null>(null);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function refresh() {
    if (!bridge) return;
    try {
      const [st, list] = await Promise.all([getMailCatcherStatus(), listCapturedEmails()]);
      setStatus(st);
      setMessages(list);
      if (selected && !list.some((m) => m.id === selected.id)) setSelected(null);
    } catch (e) {
      setError(formatMailError(e, status?.port ?? 1025));
    }
  }

  useEffect(() => {
    void refresh();
    if (!bridge) return;
    const t = window.setInterval(() => void refresh(), 4000);
    return () => window.clearInterval(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bridge]);

  const running = status?.running ?? false;
  const snippet = status?.env_snippet ?? DEFAULT_ENV_SNIPPET;

  return (
    <section className="ld-card space-y-3 p-4 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ld-border)] pb-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <Mail className="h-4 w-4 text-sky-500" />
          <span className="font-semibold text-[13px]">
            Local Mail Catcher (SMTP 127.0.0.1:{status?.port ?? 1025})
          </span>
          {status?.auto_shifted_from && status.auto_shifted_from !== status.port && (
            <span
              className="text-[11px] font-normal text-[var(--ld-text-secondary)]"
              title={`Port ${status.auto_shifted_from} is used by another app, so LocalDev Studio chose ${status.port} automatically.`}
            >
              (auto)
            </span>
          )}
          <span className={running ? "ld-pill-ready" : "ld-pill-muted"}>
            {running ? "Listening" : "Stopped"}
          </span>
        </div>
        <div className="flex items-center gap-1.5">
          {running ? (
            <button
              type="button"
              disabled={!bridge || busy}
              onClick={() => {
                setBusy(true);
                void stopMailCatcher()
                  .then((st) => {
                    setStatus(st);
                    return refresh();
                  })
                  .catch((e) => setError(formatMailError(e, status?.port ?? 1025)))
                  .finally(() => setBusy(false));
              }}
              className="ld-btn"
            >
              <Square className="h-3 w-3" /> Stop
            </button>
          ) : (
            <button
              type="button"
              disabled={!bridge || busy}
              onClick={() => {
                setBusy(true);
                setError(null);
                void startMailCatcher(1025)
                  .then((st) => {
                    setStatus(st);
                    return refresh();
                  })
                  .catch((e) => setError(formatMailError(e, 1025)))
                  .finally(() => setBusy(false));
              }}
              className="ld-btn-primary"
            >
              <Play className="h-3 w-3" /> Start
            </button>
          )}
          <button
            type="button"
            disabled={!bridge || messages.length === 0}
            onClick={() => {
              void clearCapturedEmails()
                .then((st) => {
                  setStatus(st);
                  setMessages([]);
                  setSelected(null);
                })
                .catch((e) => setError(formatMailError(e, status?.port ?? 1025)));
            }}
            className="ld-btn"
          >
            <Trash2 className="h-3 w-3" /> Clear
          </button>
        </div>
      </div>

      {error && (
        <div className="rounded border border-rose-400/30 bg-rose-500/10 p-2 text-[11px] text-rose-700 dark:text-rose-200">
          {error}
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2 rounded border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] p-2.5">
        <pre className="font-mono text-[10.5px] leading-snug">{snippet}</pre>
        <button
          type="button"
          onClick={() => {
            void navigator.clipboard?.writeText(snippet);
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1800);
          }}
          className="ld-btn shrink-0"
        >
          {copied ? <Check className="h-3 w-3 text-emerald-500" /> : <Copy className="h-3 w-3" />}
          {copied ? "Copied" : "Copy .env snippet"}
        </button>
      </div>

      <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
        <div className="max-h-56 divide-y divide-[var(--ld-border)] overflow-y-auto rounded border border-[var(--ld-border)]">
          {messages.length === 0 ? (
            <p className="px-3 py-6 text-center text-[11px] text-[var(--ld-text-muted)]">
              No captured emails yet (bounded to last {status?.max_messages ?? 100} messages on loopback only).
            </p>
          ) : (
            messages.map((m) => (
              <button
                key={m.id}
                type="button"
                onClick={() => setSelected(m)}
                className={`w-full px-3 py-2 text-left hover:bg-[var(--ld-bg-hover)] cursor-pointer ${
                  selected?.id === m.id ? "bg-[var(--ld-bg-selected-row)]" : ""
                }`}
              >
                <div className="truncate font-semibold">{m.subject}</div>
                <div className="truncate text-[10.5px] text-[var(--ld-text-muted)]">
                  From: {m.from} → {m.to.join(", ")}
                </div>
              </button>
            ))
          )}
        </div>
        <div className="max-h-56 overflow-y-auto rounded border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] p-2.5">
          {selected ? (
            <div className="space-y-1.5 text-[11px]">
              <div className="font-semibold">{selected.subject}</div>
              <div className="text-[10.5px] text-[var(--ld-text-muted)]">
                {selected.from} → {selected.to.join(", ")} ({selected.size_bytes} B)
              </div>
              <pre className="whitespace-pre-wrap font-mono text-[10.5px]">
                {selected.body_preview}
              </pre>
            </div>
          ) : (
            <p className="py-6 text-center text-[11px] text-[var(--ld-text-muted)]">
              Select an email to preview its redacted body.
            </p>
          )}
        </div>
      </div>
    </section>
  );
}
