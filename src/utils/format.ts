import type { ApiError } from "../types/ipc";

/**
 * Strips Windows extended-length verbatim path prefixes (`\\?\` / `\\?\UNC\`)
 * so users always see clean paths like `C:\LocalDev\...` instead of `\\?\C:\LocalDev\...`.
 */
export function stripVerbatimPath(raw: string | null | undefined): string {
  if (!raw) return "";
  if (raw.startsWith("\\\\?\\UNC\\")) {
    return `\\\\${raw.slice("\\\\?\\UNC\\".length)}`;
  }
  if (raw.startsWith("\\\\?\\")) {
    return raw.slice("\\\\?\\".length);
  }
  return raw;
}

/**
 * Formats Tauri `ApiError` objects and standard errors into a clear, readable message.
 * Never yields `[object Object]`.
 */
export function formatError(err: unknown): string {
  if (typeof err === "object" && err !== null && "message" in err) {
    const apiErr = err as Partial<ApiError>;
    const message = stripVerbatimPath(String(apiErr.message ?? ""));
    const remediation = apiErr.remediation ? stripVerbatimPath(String(apiErr.remediation)) : "";
    return remediation ? `${message} ${remediation}` : message;
  }
  return stripVerbatimPath(String(err));
}
