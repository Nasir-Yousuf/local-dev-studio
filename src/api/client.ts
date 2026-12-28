import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  DoctorSnapshot,
  LogTailResult,
  PortConflictReport,
  ProcessDiagnostics,
  ProcessSummary,
} from "../types/ipc";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function hasTauriBridge(): boolean {
  return isTauriRuntime();
}

export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("settings_get");
}

export async function updateSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>("settings_update", { settings });
}

export async function getDoctorSnapshot(): Promise<DoctorSnapshot> {
  return invoke<DoctorSnapshot>("system_get_doctor");
}

export async function getPortConflicts(): Promise<PortConflictReport[]> {
  return invoke<PortConflictReport[]>("system_get_port_conflicts");
}

export async function readAppLogTail(maxLines = 200): Promise<LogTailResult> {
  return invoke<LogTailResult>("logs_read_app_tail", { maxLines });
}

export async function openApprovedExternalUrl(url: string): Promise<void> {
  return invoke<void>("system_open_official_url", { url });
}

export async function listProcesses(): Promise<ProcessSummary[]> {
  return invoke<ProcessSummary[]>("process_list");
}

export async function getProcessDiagnostics(
  processId: string,
): Promise<ProcessDiagnostics> {
  return invoke<ProcessDiagnostics>("process_get_diagnostics", { processId });
}

export async function startProcess(processId: string): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("process_start", { processId });
}

export async function stopProcess(processId: string): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("process_stop", { processId });
}

export async function restartProcess(processId: string): Promise<ProcessSummary> {
  return invoke<ProcessSummary>("process_restart", { processId });
}

export async function clearProcessOutput(processId: string): Promise<void> {
  return invoke<void>("process_clear_output", { processId });
}
