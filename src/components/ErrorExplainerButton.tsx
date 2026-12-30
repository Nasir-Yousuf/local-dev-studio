import { useState } from "react";
import { HelpCircle, X } from "lucide-react";
import { hasTauriBridge } from "../api/client";
import { explainErrorText } from "../api/projects";
import type { ErrorExplanation } from "../types/projects";

/** Small deterministic offline fallback so preview mode and unit tests also render cleanly. */
function localExplainFallback(raw: string): ErrorExplanation {
  const lower = raw.toLowerCase();
  if (lower.includes("1045") || lower.includes("access denied for user")) {
    return {
      matched: true,
      rule_id: "mysql_1045_access_denied",
      title: "MySQL rejected the username or password",
      explanation: "MySQL denied authentication for the configured user.",
      likely_cause: "DB_PASSWORD or DB_USERNAME in .env does not match Windows Credential Manager.",
      remediation: "Use Sync DB → .env in the project Database tab.",
      target_section: "projects",
      remediation_label: "Open Projects",
    };
  }
  if (lower.includes("curl error 60") || lower.includes("ssl certificate")) {
    return {
      matched: true,
      rule_id: "curl_error_60_ca",
      title: "HTTPS certificate bundle (cacert.pem) missing or unwired",
      explanation: "PHP curl/OpenSSL could not verify a TLS certificate.",
      likely_cause: "curl.cainfo or openssl.cafile is not set in php.ini.",
      remediation: "Open Runtimes → PHP and wire cacert.pem into php.ini.",
      target_section: "runtimes",
      remediation_label: "Open PHP Runtimes",
    };
  }
  if (lower.includes("2002") || lower.includes("connection refused")) {
    return {
      matched: true,
      rule_id: "mysql_2002_refused",
      title: "Cannot connect to local MySQL server",
      explanation: "No service accepted TCP connections on the configured database port.",
      likely_cause: "MySQL is stopped or DB_PORT mismatches your instance.",
      remediation: "Start MySQL from Databases and verify DB_PORT.",
      target_section: "databases",
      remediation_label: "Open Databases",
    };
  }
  return {
    matched: false,
    rule_id: null,
    title: "No exact rule matched",
    explanation: "The offline troubleshooter didn't recognize a specific signature in this message.",
    likely_cause: "May be an application-specific exception or less common Windows error.",
    remediation: "Check Unified Logs or System Doctor for additional context.",
    target_section: "logs",
    remediation_label: "Open Logs",
  };
}

interface ErrorExplainerButtonProps {
  errorText: string;
  label?: string;
  onNavigate?: (section: string) => void;
}

export function ErrorExplainerButton({
  errorText,
  label = "Explain Error",
  onNavigate,
}: ErrorExplainerButtonProps) {
  const [open, setOpen] = useState(false);
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<ErrorExplanation | null>(null);

  async function handleExplain() {
    if (open && result) {
      setOpen(false);
      return;
    }
    setOpen(true);
    setLoading(true);
    try {
      const exp = hasTauriBridge()
        ? await explainErrorText(errorText)
        : localExplainFallback(errorText);
      setResult(exp);
    } catch {
      setResult(localExplainFallback(errorText));
    } finally {
      setLoading(false);
    }
  }

  return (
    <span className="inline-flex flex-col items-start">
      <button
        type="button"
        onClick={() => void handleExplain()}
        className="inline-flex items-center gap-1 rounded border border-current/25 px-1.5 py-0.5 text-[10.5px] font-medium hover:bg-black/5 dark:hover:bg-white/10 cursor-pointer"
      >
        <HelpCircle className="h-3 w-3" />
        {label}
      </button>
      {open && (
        <div
          role="region"
          aria-label="Error explanation"
          className="mt-1.5 w-full max-w-md rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] p-3 text-left text-[11.5px] text-[var(--ld-text)] shadow-lg"
        >
          <div className="mb-1 flex items-start justify-between gap-2">
            <span className="font-semibold">
              {loading ? "Analyzing error offline…" : result?.title}
            </span>
            <button
              type="button"
              aria-label="Close explanation"
              onClick={() => setOpen(false)}
              className="rounded p-0.5 text-slate-400 hover:bg-[var(--ld-bg-hover)] hover:text-slate-700 cursor-pointer"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
          {!loading && result && (
            <div className="space-y-1.5 text-[11px] text-[var(--ld-text-secondary)]">
              <p>{result.explanation}</p>
              <p>
                <strong className="text-[var(--ld-text)]">Likely cause:</strong> {result.likely_cause}
              </p>
              <p>
                <strong className="text-[var(--ld-text)]">Recommended fix:</strong> {result.remediation}
              </p>
              {result.target_section && onNavigate && (
                <button
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    onNavigate(result.target_section!);
                  }}
                  className="ld-btn mt-1 px-2 py-0.5 text-[10.5px]"
                >
                  {result.remediation_label ?? `Open ${result.target_section}`}
                </button>
              )}
            </div>
          )}
        </div>
      )}
    </span>
  );
}
