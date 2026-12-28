import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  DoctorSnapshot,
  LogTailResult,
  PortConflictReport,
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
