import { useEffect, useState } from "react";
import { Send, ShieldCheck, Sparkles } from "lucide-react";
import { hasTauriBridge, tauriInvoke } from "../../api/client";
import { askAiTroubleshooter, type AiTroubleshootAnswer } from "../../api/tools";

interface AiConfig {
  enabled: boolean;
  endpoint_url: string;
  model: string;
  has_api_key: boolean;
}

interface AiPreview {
  endpoint_url: string;
  model: string;
  redacted_context: string;
}

/**
 * Strictly opt-in Local / BYOK AI Troubleshooter (`F-20`).
 * Disabled by default; zero network calls when off; API key stays in Windows Credential Manager.
 * Always displays the exact `SecretRedactor`-scrubbed excerpt before Send is enabled.
 */
export function AiTroubleshooterCard({ sampleLog }: { sampleLog: string }) {
  const bridge = hasTauriBridge();
  const [cfg, setCfg] = useState<AiConfig>({
    enabled: false,
    endpoint_url: "http://127.0.0.1:11434/api/generate",
    model: "llama3.2",
    has_api_key: false,
  });
  const [savedEnabled, setSavedEnabled] = useState(false);
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [contextDraft, setContextDraft] = useState(sampleLog);
  const [question, setQuestion] = useState("Explain this error and suggest safe fixes.");
  const [preview, setPreview] = useState<AiPreview | null>(null);
  const [answer, setAnswer] = useState<AiTroubleshootAnswer | null>(null);
  const [sending, setSending] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    setContextDraft((prev) => (prev.trim() ? prev : sampleLog));
  }, [sampleLog]);

  useEffect(() => {
    if (!bridge) return;
    void tauriInvoke<AiConfig>("ai_troubleshooter_status")
      .then((loaded) => {
        setCfg(loaded);
        setSavedEnabled(loaded.enabled);
      })
      .catch(() => {});
  }, [bridge]);

  function resetPreviewAndAnswer() {
    setPreview(null);
    setAnswer(null);
    setErr(null);
  }

  function extractErr(e: unknown): string {
    if (e && typeof e === "object" && "message" in e) {
      return String((e as { message: unknown }).message);
    }
    return String(e);
  }

  return (
    <section className="ld-card space-y-3 p-4 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 font-semibold text-[13px]">
          <Sparkles className="h-4 w-4 text-violet-500" />
          Optional Local / BYOK AI Troubleshooter
          <span className={cfg.enabled ? "ld-pill-core" : "ld-pill-muted"}>
            {cfg.enabled ? "Enabled (Opt-In)" : "Off (Zero Network)"}
          </span>
        </div>
        <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11px]">
          <input
            type="checkbox"
            checked={cfg.enabled}
            onChange={(e) => {
              resetPreviewAndAnswer();
              setCfg({ ...cfg, enabled: e.target.checked });
            }}
          />
          Enable opt-in assistant
        </label>
      </div>
      <p className="flex items-center gap-1.5 text-[11px] text-[var(--ld-text-muted)]">
        <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
        Disabled by default. Zero data leaves your PC unless you preview and explicitly confirm the
        redacted excerpt below. API keys are stored only in Windows Credential Manager (never SQLite
        or localStorage).
      </p>

      {cfg.enabled && (
        <div className="space-y-2.5 border-t border-[var(--ld-border)] pt-2.5">
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
            <input
              type="text"
              aria-label="AI endpoint URL"
              value={cfg.endpoint_url}
              onChange={(e) => {
                resetPreviewAndAnswer();
                setCfg({ ...cfg, endpoint_url: e.target.value });
              }}
              placeholder="http://127.0.0.1:11434/api/generate"
              className="rounded border px-2 py-1 font-mono text-[11px]"
            />
            <input
              type="text"
              aria-label="AI model name"
              value={cfg.model}
              onChange={(e) => {
                resetPreviewAndAnswer();
                setCfg({ ...cfg, model: e.target.value });
              }}
              placeholder="llama3.2"
              className="rounded border px-2 py-1 font-mono text-[11px]"
            />
            <input
              type="password"
              aria-label="Optional BYOK API key"
              value={apiKeyDraft}
              onChange={(e) => setApiKeyDraft(e.target.value)}
              placeholder={
                cfg.has_api_key
                  ? "Key stored in Credential Manager"
                  : "Optional API key (Credential Manager)"
              }
              autoComplete="off"
              className="rounded border px-2 py-1 font-mono text-[11px]"
            />
          </div>

          <div className="grid grid-cols-1 gap-2">
            <input
              type="text"
              aria-label="Question for AI assistant"
              value={question}
              onChange={(e) => {
                resetPreviewAndAnswer();
                setQuestion(e.target.value);
              }}
              placeholder="Explain this error and suggest safe fixes."
              className="rounded border px-2 py-1 text-[11px]"
            />
            <textarea
              aria-label="Raw log excerpt to redact"
              rows={3}
              value={contextDraft}
              onChange={(e) => {
                resetPreviewAndAnswer();
                setContextDraft(e.target.value);
              }}
              placeholder="Paste or select an error log excerpt to scrub with SecretRedactor..."
              className="rounded border px-2 py-1 font-mono text-[10.5px]"
            />
          </div>

          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={!bridge || sending}
              onClick={() => {
                setMsg(null);
                setErr(null);
                void tauriInvoke<AiConfig>("ai_troubleshooter_save_config", {
                  enabled: cfg.enabled,
                  endpointUrl: cfg.endpoint_url,
                  model: cfg.model,
                  apiKey: apiKeyDraft.trim() || null,
                })
                  .then((saved) => {
                    setCfg(saved);
                    setSavedEnabled(saved.enabled);
                    setApiKeyDraft("");
                    setMsg(
                      "Saved AI settings (key stored in Windows Credential Manager if supplied).",
                    );
                  })
                  .catch((e) => setErr(extractErr(e)));
              }}
              className="ld-btn-primary"
            >
              Save Config
            </button>
            <button
              type="button"
              disabled={!bridge || sending}
              onClick={() => {
                setErr(null);
                setAnswer(null);
                void tauriInvoke<AiPreview>("ai_troubleshooter_preview_context", {
                  rawContext: contextDraft || sampleLog || "No error log excerpt selected.",
                })
                  .then(setPreview)
                  .catch((e) => setErr(extractErr(e)));
              }}
              className="ld-btn"
            >
              Preview Redacted Context
            </button>
            <button
              type="button"
              disabled={!bridge || sending || !preview || !savedEnabled}
              title={
                !savedEnabled
                  ? "Click Save Config first"
                  : !preview
                    ? "Preview the redacted excerpt before sending"
                    : "Send redacted excerpt to configured endpoint"
              }
              onClick={() => {
                setSending(true);
                setErr(null);
                setAnswer(null);
                void askAiTroubleshooter(
                  contextDraft || sampleLog || "No error log excerpt selected.",
                  question,
                  true,
                )
                  .then(setAnswer)
                  .catch((e) => setErr(extractErr(e)))
                  .finally(() => setSending(false));
              }}
              className="ld-btn inline-flex items-center gap-1 bg-violet-700 text-white hover:bg-violet-800 disabled:opacity-50"
            >
              <Send className="h-3 w-3" />
              {sending ? "Sending…" : "Send"}
            </button>
            {cfg.has_api_key && (
              <button
                type="button"
                disabled={!bridge || sending}
                onClick={() => {
                  setErr(null);
                  void tauriInvoke("ai_troubleshooter_delete_key")
                    .then(() => {
                      setCfg({ ...cfg, has_api_key: false });
                      setMsg("Removed API key from Windows Credential Manager.");
                    })
                    .catch((e) => setErr(extractErr(e)));
                }}
                className="ld-btn"
              >
                Delete Stored Key
              </button>
            )}
          </div>

          {!savedEnabled && (
            <div className="text-[10.5px] text-amber-700 dark:text-amber-300">
              Click <strong>Save Config</strong> before sending so your opt-in endpoint is persisted.
            </div>
          )}
          {msg && <div className="text-[11px] text-emerald-700 dark:text-emerald-300">{msg}</div>}
          {err && (
            <div
              role="alert"
              className="rounded border border-rose-300 bg-rose-50 p-2 text-[11px] text-rose-800 dark:border-rose-800 dark:bg-rose-950/40 dark:text-rose-200"
            >
              {err}
            </div>
          )}
          {preview && (
            <div className="rounded border border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] p-2.5">
              <div className="mb-1 text-[10.5px] font-semibold">
                Exact redacted excerpt that will be sent to {preview.endpoint_url} ({preview.model}
                ):
              </div>
              <pre className="max-h-36 overflow-auto font-mono text-[10.5px]">
                {preview.redacted_context}
              </pre>
            </div>
          )}
          {answer && (
            <div className="rounded border border-violet-300 bg-violet-50/70 p-2.5 dark:border-violet-800 dark:bg-violet-950/30">
              <div className="mb-1 text-[10.5px] font-semibold text-violet-900 dark:text-violet-200">
                Response from {answer.model}
              </div>
              <pre className="max-h-60 whitespace-pre-wrap overflow-auto font-sans text-[11.5px] leading-relaxed">
                {answer.answer}
              </pre>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
