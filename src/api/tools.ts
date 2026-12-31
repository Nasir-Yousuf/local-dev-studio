import { tauriInvoke } from "./client";

export interface CapturedEmail {
  id: string;
  from: string;
  to: string[];
  subject: string;
  received_at: string;
  size_bytes: number;
  body_preview: string;
  raw_redacted: string;
}

export interface MailCatcherStatus {
  running: boolean;
  bind_address: string;
  port: number;
  auto_shifted_from?: number | null;
  message_count: number;
  max_messages: number;
  env_snippet: string;
}

export interface SupportBundlePreview {
  included_files: string[];
  guarantees: string[];
}

export interface SupportBundleResult {
  zip_path: string;
  size_bytes: number;
  included_files: string[];
}

export interface LocalHttpsStatus {
  openssl_available: boolean;
  openssl_path: string | null;
  ca_cert_exists: boolean;
  ca_cert_path: string;
  ca_subject: string;
  ca_sha256_fingerprint: string | null;
  certs_dir: string;
}

export interface HttpsTrustPreview {
  domain: string;
  ca_cert_path: string;
  ca_cert_exists: boolean;
  ca_subject: string;
  ca_sha256_fingerprint: string | null;
  leaf_cert_path: string;
  leaf_key_path: string;
  trust_store_impact: string;
  manual_trust_command: string;
  manual_remove_command: string;
}

export interface ShellIntegrationResult {
  script_path: string;
  vscode_profile_snippet: string;
}

export interface RuntimeUpdateItem {
  kind: string;
  installed_version: string | null;
  latest_version: string | null;
  update_available: boolean;
  detail: string;
}

export interface RuntimeUpdateReport {
  checked_at: string;
  items: RuntimeUpdateItem[];
}

export async function getMailCatcherStatus(): Promise<MailCatcherStatus> {
  return tauriInvoke<MailCatcherStatus>("mail_catcher_status");
}
export async function startMailCatcher(port?: number): Promise<MailCatcherStatus> {
  return tauriInvoke<MailCatcherStatus>("mail_catcher_start", { port: port ?? null });
}
export async function stopMailCatcher(): Promise<MailCatcherStatus> {
  return tauriInvoke<MailCatcherStatus>("mail_catcher_stop");
}
export async function listCapturedEmails(): Promise<CapturedEmail[]> {
  return tauriInvoke<CapturedEmail[]>("mail_catcher_list");
}
export async function clearCapturedEmails(): Promise<MailCatcherStatus> {
  return tauriInvoke<MailCatcherStatus>("mail_catcher_clear");
}
export async function previewSupportBundle(): Promise<SupportBundlePreview> {
  return tauriInvoke<SupportBundlePreview>("support_bundle_preview");
}
export async function exportSupportBundle(destPath?: string): Promise<SupportBundleResult> {
  return tauriInvoke<SupportBundleResult>("support_bundle_export", {
    destPath: destPath ?? null,
  });
}
export async function getLocalHttpsStatus(): Promise<LocalHttpsStatus> {
  return tauriInvoke<LocalHttpsStatus>("local_https_status");
}
export async function previewLocalHttpsCert(domain: string): Promise<HttpsTrustPreview> {
  return tauriInvoke<HttpsTrustPreview>("local_https_preview_cert", { domain });
}
export async function generateLocalHttpsCert(domain: string): Promise<HttpsTrustPreview> {
  return tauriInvoke<HttpsTrustPreview>("local_https_generate_cert", { domain });
}
export async function manageLocalHttpsTrust(
  trust: boolean,
  confirmed: boolean,
): Promise<string> {
  return tauriInvoke<string>("local_https_manage_trust", { trust, confirmed });
}
export async function generateProjectShellScript(
  projectId: string,
): Promise<ShellIntegrationResult> {
  return tauriInvoke<ShellIntegrationResult>("project_generate_shell_script", { projectId });
}
export async function checkRuntimeUpdates(): Promise<RuntimeUpdateReport> {
  return tauriInvoke<RuntimeUpdateReport>("runtime_check_updates");
}
export interface TeamEnvManifest {
  schema: number;
  php_version: string;
  required_extensions: string[];
  database: "sqlite" | "mysql";
  domain_suffix: string;
}

export interface DetectedManifest {
  path: string;
  manifest: TeamEnvManifest | null;
  error: string | null;
}

export interface ManifestApplyReport {
  applied_items: string[];
  warnings: string[];
  assigned_php_runtime_id: string | null;
}

export interface AiTroubleshootAnswer {
  endpoint_url: string;
  model: string;
  answer: string;
}

export async function importMysqlSqlFile(
  instanceId: string,
  databaseName: string,
  sqlFilePath: string,
): Promise<string> {
  return tauriInvoke<string>("mysql_import_sql_file", {
    instanceId,
    databaseName,
    sqlFilePath,
  });
}

export async function detectProjectManifest(projectId: string): Promise<DetectedManifest | null> {
  return tauriInvoke<DetectedManifest | null>("project_detect_manifest", { projectId });
}

export async function importProjectManifestFile(path: string): Promise<TeamEnvManifest> {
  return tauriInvoke<TeamEnvManifest>("project_import_manifest", { path });
}

export async function parseProjectManifestText(raw: string): Promise<TeamEnvManifest> {
  return tauriInvoke<TeamEnvManifest>("project_parse_manifest_text", { raw });
}

export async function applyProjectManifest(
  projectId: string,
  manifest: TeamEnvManifest,
  confirmed: boolean,
): Promise<ManifestApplyReport> {
  return tauriInvoke<ManifestApplyReport>("project_apply_manifest", {
    projectId,
    manifest,
    confirmed,
  });
}

export async function askAiTroubleshooter(
  rawContext: string,
  userQuestion: string,
  confirmed: boolean,
): Promise<AiTroubleshootAnswer> {
  return tauriInvoke<AiTroubleshootAnswer>("ai_troubleshooter_ask", {
    rawContext,
    userQuestion,
    confirmed,
  });
}
