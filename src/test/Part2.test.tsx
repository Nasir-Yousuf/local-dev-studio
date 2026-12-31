import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { DomainsPanel } from "../features/domains/DomainsPanel";
import { AiTroubleshooterCard } from "../features/logs/AiTroubleshooterCard";
import { ProjectDetailView } from "../features/projects/ProjectDetailView";
import type { DomainStatusView } from "../types/ipc";
import type { ProjectDetailView as ProjectDetailType } from "../types/projects";

const mockTauriInvoke = vi.fn();
const mockGetLocalHttpsStatus = vi.fn();
const mockPreviewLocalHttpsCert = vi.fn();
const mockGenerateLocalHttpsCert = vi.fn();
const mockManageLocalHttpsTrust = vi.fn();
const mockDetectProjectManifest = vi.fn();
const mockImportProjectManifestFile = vi.fn();
const mockParseProjectManifestText = vi.fn();
const mockApplyProjectManifest = vi.fn();
const mockAskAiTroubleshooter = vi.fn();

vi.mock("../api/client", () => ({
  hasTauriBridge: () => true,
  tauriInvoke: (...args: unknown[]) => mockTauriInvoke(...args),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
}));

vi.mock("../api/projects", () => ({
  getProjectEnvDbSyncStatus: vi.fn().mockResolvedValue({
    state: "unlinked",
    mismatches: [],
    expected: null,
    actual: null,
  }),
  previewProjectEnvSync: vi.fn(),
  applyProjectEnvSync: vi.fn(),
  listInstalledEditors: vi.fn().mockResolvedValue([]),
  openProjectInEditor: vi.fn(),
}));

vi.mock("../api/tools", () => ({
  getLocalHttpsStatus: (...args: unknown[]) => mockGetLocalHttpsStatus(...args),
  previewLocalHttpsCert: (...args: unknown[]) => mockPreviewLocalHttpsCert(...args),
  generateLocalHttpsCert: (...args: unknown[]) => mockGenerateLocalHttpsCert(...args),
  manageLocalHttpsTrust: (...args: unknown[]) => mockManageLocalHttpsTrust(...args),
  generateProjectShellScript: vi.fn(),
  detectProjectManifest: (...args: unknown[]) => mockDetectProjectManifest(...args),
  importProjectManifestFile: (...args: unknown[]) => mockImportProjectManifestFile(...args),
  parseProjectManifestText: (...args: unknown[]) => mockParseProjectManifestText(...args),
  applyProjectManifest: (...args: unknown[]) => mockApplyProjectManifest(...args),
  askAiTroubleshooter: (...args: unknown[]) => mockAskAiTroubleshooter(...args),
}));

function makeDomain(): DomainStatusView {
  return {
    id: "dom-1",
    project_id: "proj-1",
    domain: "demo-shop.test",
    document_root: "C:\\LocalDev\\projects\\demo-shop\\public",
    php_runtime_id: "php-8.4.29-nts",
    vhost_enabled: true,
    config_path: "C:\\LocalDev\\config\\apache\\vhosts\\demo-shop.conf",
    include_ipv6: false,
    hosts_synced: true,
    desired_hosts_sync: true,
    effective_port: 80,
    effective_url: "http://demo-shop.test/",
    state: "Active",
    state_detail: "Active and synced",
    last_synced_at: null,
  };
}

function makeProjectDetail(): ProjectDetailType {
  return {
    summary: {
      id: "proj-1",
      name: "demo-shop",
      root_path: "C:\\LocalDev\\projects\\demo-shop",
      project_type: "laravel",
      laravel_version: "12.0.0",
      php_requirement: "^8.2",
      php_runtime_id: "php-8.4.29-nts",
      composer_runtime_id: "composer-2.11.4",
      domain: "demo-shop.test",
      effective_url: "http://demo-shop.test/",
      vhost_id: "vh-1",
      vhost_enabled: true,
      domain_state: "Active",
      domain_detail: "ok",
      mysql_instance_id: null,
      db_name: null,
      db_user: null,
      has_db_credential: false,
      health_status: "healthy",
      last_health_check_at: null,
      last_error: null,
      created_at: "2026-12-30T00:00:00Z",
      updated_at: "2026-12-30T00:00:00Z",
    },
    discovery: {
      root_path: "C:\\LocalDev\\projects\\demo-shop",
      canonical_root_key: "c:\\localdev\\projects\\demo-shop",
      suggested_name: "demo-shop",
      is_laravel_project: true,
      has_composer_json: true,
      composer_json_valid: true,
      has_composer_lock: true,
      has_artisan: true,
      artisan_signature_valid: true,
      has_vendor_autoload: true,
      has_public_dir: true,
      has_public_index: true,
      has_env_file: true,
      has_env_example: true,
      has_app_key: true,
      has_storage_logs_dir: true,
      has_bootstrap_app: true,
      has_legacy_http_kernel: false,
      laravel_requirement: "^12.0",
      laravel_installed_version: "12.0.0",
      php_requirement: "^8.2",
      php_lock_requirement: "^8.2",
      required_extensions: ["mbstring"],
      composer_runtime_requirement: null,
      apache_document_root: "C:\\LocalDev\\projects\\demo-shop\\public",
      apache_docroot_compatible: true,
      apache_docroot_note: null,
      database: {
        connection: "sqlite",
        host: null,
        port: null,
        database: "database/database.sqlite",
        username: null,
        has_password: false,
        is_mysql_like: false,
      },
      health_status: "healthy",
      warnings: [],
      issues: [],
    },
    compatibility: {
      php_runtime_id: "php-8.4.29-nts",
      php_version: "8.4.29",
      overall: "compatible",
      checks: [],
    },
    log_files: [],
  };
}

describe("Part 2 Feature Flows (F-09, F-18, F-20)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("F-09 DomainsPanel opens Local HTTPS trust preview modal, enforces confirm gate, and cancels cleanly", async () => {
    mockGetLocalHttpsStatus.mockResolvedValue({
      openssl_available: true,
      openssl_path: "C:\\LocalDev\\runtimes\\apache\\bin\\openssl.exe",
      ca_cert_exists: true,
      ca_cert_path: "C:\\LocalDev\\config\\ssl\\localdev-root-ca.pem",
      ca_subject: "CN=LocalDev Studio Local CA",
      ca_sha256_fingerprint: "AA:BB:CC:DD",
      certs_dir: "C:\\LocalDev\\config\\ssl",
    });
    mockPreviewLocalHttpsCert.mockResolvedValue({
      domain: "demo-shop.test",
      ca_cert_path: "C:\\LocalDev\\config\\ssl\\localdev-root-ca.pem",
      ca_cert_exists: true,
      ca_subject: "CN=LocalDev Studio Local CA",
      ca_sha256_fingerprint: "AA:BB:CC:DD",
      leaf_cert_path: "C:\\LocalDev\\config\\ssl\\demo-shop.test.crt",
      leaf_key_path: "C:\\LocalDev\\config\\ssl\\demo-shop.test.key",
      trust_store_impact:
        "Adds 'LocalDev Studio Local CA' to your Windows Current User Trusted Root Certification Authorities store ONLY when you explicitly click Trust CA.",
      manual_trust_command: 'certutil -user -addstore Root "C:\\LocalDev\\config\\ssl\\localdev-root-ca.pem"',
      manual_remove_command: 'certutil -user -delstore Root "LocalDev Studio Local CA"',
    });

    render(
      <DomainsPanel
        domains={[makeDomain()]}
        backups={[]}
        diffPreview={null}
        diffMode={null}
        checkResults={{}}
        busy={false}
        onPreviewSync={vi.fn()}
        onPreviewRemoveAll={vi.fn()}
        onPreviewRestoreBackup={vi.fn()}
        onConfirmApplyDiff={vi.fn()}
        onCloseDiff={vi.fn()}
        onCheckResolution={vi.fn()}
        onToggleIpv6={vi.fn()}
        onToggleVhost={vi.fn()}
        onRequestRemoveDomain={vi.fn()}
      />,
    );

    expect(screen.getByText(/HTTP-only \(default\)/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Enable Local HTTPS \(\.test\)/i }));

    await waitFor(() => {
      expect(screen.getByRole("dialog", { name: /Enable Local HTTPS for demo-shop\.test/i })).toBeInTheDocument();
    });
    expect(screen.getAllByText(/CN=LocalDev Studio Local CA/i).length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText("AA:BB:CC:DD")).toBeInTheDocument();
    expect(screen.getByText(/Current User → Trusted Root Certification Authorities/i)).toBeInTheDocument();

    const confirmBtn = screen.getByRole("button", { name: /Confirm & Trust CA/i });
    expect(confirmBtn).toBeDisabled();

    const checkbox = screen.getByRole("checkbox", {
      name: /I explicitly approve adding/i,
    });
    fireEvent.click(checkbox);
    expect(confirmBtn).toBeEnabled();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(mockManageLocalHttpsTrust).not.toHaveBeenCalled();
  });

  it("F-18 ProjectDetailView previews valid localdev.yml checklist and displays rejected unsafe manifest errors", async () => {
    mockDetectProjectManifest.mockResolvedValue({
      path: "C:\\LocalDev\\projects\\demo-shop\\localdev.yml",
      manifest: {
        schema: 1,
        php_version: "8.4",
        required_extensions: ["mbstring", "pdo_sqlite"],
        database: "sqlite",
        domain_suffix: ".test",
      },
      error: null,
    });
    mockParseProjectManifestText.mockRejectedValue(
      new Error("Disallowed or unknown key 'scripts' on line 4. Scripts and shell commands are strictly forbidden in localdev.yml."),
    );
    mockApplyProjectManifest.mockResolvedValue({
      applied_items: ["Assigned managed PHP runtime php-8.4.29-nts (matches 8.4)"],
      warnings: [],
      assigned_php_runtime_id: "php-8.4.29-nts",
    });

    render(
      <ProjectDetailView
        detail={makeProjectDetail()}
        phpRuntimeIds={["php-8.4.29-nts"]}
        composerRuntimeIds={["composer-2.11.4"]}
        mysqlInstanceIds={[]}
        envView={null}
        envPreview={null}
        envLastApply={null}
        dbPreview={null}
        artisanResult={null}
        logTail={null}
        busy={false}
        onBack={vi.fn()}
        onCheckHealth={vi.fn()}
        onOpenFolder={vi.fn()}
        onOpenTerminal={vi.fn()}
        onUpdateRuntimes={vi.fn()}
        onSyncVhost={vi.fn()}
        onToggleEnabled={vi.fn()}
        onPreviewDb={vi.fn()}
        onApplyDb={vi.fn()}
        onRunArtisan={vi.fn()}
        onPreviewKeyGenerate={vi.fn()}
        onLoadEnv={vi.fn()}
        onPreviewEnv={vi.fn()}
        onApplyEnv={vi.fn()}
        onClearEnvPreview={vi.fn()}
        onReadLog={vi.fn()}
        onRequestUnregister={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Logs & Runtime" }));
    fireEvent.click(screen.getByRole("button", { name: /Import \/ Apply localdev\.yml/i }));

    await waitFor(() => {
      expect(screen.getByText("Preview Changes Checklist")).toBeInTheDocument();
    });
    expect(screen.getByText("mbstring, pdo_sqlite")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Confirm & Apply/i })).toBeEnabled();

    fireEvent.change(screen.getByLabelText(/Or paste YAML\/JSON manifest content/i), {
      target: {
        value: 'schema: 1\nphp_version: "8.4"\ndatabase: sqlite\nscripts: whoami\n',
      },
    });
    fireEvent.click(screen.getByRole("button", { name: /Validate Pasted Manifest/i }));

    await waitFor(() => {
      expect(screen.getByRole("alert")).toHaveTextContent(/scripts/i);
    });
    expect(screen.getByRole("button", { name: /Confirm & Apply/i })).toBeDisabled();
  });

  it("F-20 AiTroubleshooterCard is disabled by default and requires redacted preview before Send", async () => {
    mockTauriInvoke.mockImplementation((cmd: string) => {
      if (cmd === "ai_troubleshooter_status") {
        return Promise.resolve({
          enabled: false,
          endpoint_url: "http://127.0.0.1:11434/api/generate",
          model: "llama3.2",
          has_api_key: false,
        });
      }
      if (cmd === "ai_troubleshooter_save_config") {
        return Promise.resolve({
          enabled: true,
          endpoint_url: "http://127.0.0.1:11434/api/generate",
          model: "llama3.2",
          has_api_key: false,
        });
      }
      if (cmd === "ai_troubleshooter_preview_context") {
        return Promise.resolve({
          endpoint_url: "http://127.0.0.1:11434/api/generate",
          model: "llama3.2",
          redacted_context: "Access denied with password [REDACTED]",
        });
      }
      return Promise.resolve(null);
    });
    mockAskAiTroubleshooter.mockResolvedValue({
      endpoint_url: "http://127.0.0.1:11434/api/generate",
      model: "llama3.2",
      answer: "Check your MySQL user password in Windows Credential Manager.",
    });

    render(<AiTroubleshooterCard sampleLog="Access denied with password secret-canary" />);

    expect(screen.getByText("Off (Zero Network)")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send" })).not.toBeInTheDocument();
    expect(mockAskAiTroubleshooter).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("checkbox", { name: /Enable opt-in assistant/i }));
    fireEvent.click(screen.getByRole("button", { name: "Save Config" }));

    await waitFor(() => {
      expect(screen.getByText(/Saved AI settings/i)).toBeInTheDocument();
    });

    const sendBtn = screen.getByRole("button", { name: "Send" });
    expect(sendBtn).toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: "Preview Redacted Context" }));
    await waitFor(() => {
      expect(screen.getByText(/Access denied with password \[REDACTED\]/i)).toBeInTheDocument();
    });
    expect(sendBtn).toBeEnabled();

    fireEvent.click(sendBtn);
    await waitFor(() => {
      expect(mockAskAiTroubleshooter).toHaveBeenCalledWith(
        "Access denied with password secret-canary",
        "Explain this error and suggest safe fixes.",
        true,
      );
      expect(
        screen.getByText(/Check your MySQL user password in Windows Credential Manager/i),
      ).toBeInTheDocument();
    });
  });
});
