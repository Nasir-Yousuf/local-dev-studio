import { fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";
import App from "../App";
import { hasTauriBridge, installCoreBundle } from "../api/client";
import { listProjects } from "../api/projects";
import { ConfirmDialog } from "../components/ConfirmDialog";
import {
  ProcessDiagnosticsPanel,
  ProcessStateBadge,
} from "../features/processes/ProcessDiagnosticsPanel";
import { ApacheManagerSection } from "../features/runtimes/ApacheManagerSection";
import { ComposerManagerSection } from "../features/runtimes/ComposerManagerSection";
import { MysqlManagerSection } from "../features/runtimes/MysqlManagerSection";
import { DomainsPanel } from "../features/domains/DomainsPanel";
import { PhpManagerSection } from "../features/runtimes/PhpManagerSection";
import { QuickSetupSection } from "../features/runtimes/QuickSetupSection";
import { RuntimeManagerPanel } from "../features/runtimes/RuntimeManagerPanel";
import { ALL_ERROR_CODES } from "../types/ipc";
import type {
  ApacheOverview,
  ComposerOverview,
  MysqlOverview,
  PhpOverview,
  ProcessDiagnostics,
  ProcessState,
  RuntimeMetadata,
} from "../types/ipc";

describe("LocalDev Studio Shell & Diagnostics", () => {
  it("renders Laragon-minimal Overview dashboard, collapsible sidebar, and 5-button action bar", () => {
    render(<App />);
    expect(screen.getByText("LocalDev Studio")).toBeInTheDocument();
    expect(screen.getAllByText("Overview").length).toBeGreaterThanOrEqual(1);
    expect(screen.getAllByText("Projects").length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText("Databases")).toBeInTheDocument();
    expect(screen.getByText("Domains")).toBeInTheDocument();
    expect(screen.getByText("Runtimes")).toBeInTheDocument();
    expect(screen.getByText("Services")).toBeInTheDocument();
    expect(screen.getByText("Doctor")).toBeInTheDocument();
    expect(screen.getByText("Logs")).toBeInTheDocument();
    expect(screen.getAllByText("Settings").length).toBeGreaterThanOrEqual(1);

    // Simple Mode default: Recent Activity hidden on Overview
    expect(screen.queryByText("Recent Activity")).not.toBeInTheDocument();

    // Classic Laragon 5-button bottom action bar
    const toolbar = screen.getByRole("toolbar", { name: "Quick stack actions" });
    expect(toolbar).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Start All|Stop All/i })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Web$/i })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Database$/i })).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: /^Terminal$/i }).length).toBeGreaterThanOrEqual(1);
    expect(screen.getByRole("button", { name: /^Root$/i })).toBeInTheDocument();

    // Collapsible sidebar button works
    const collapseBtn = screen.getByRole("button", { name: "Collapse sidebar" });
    fireEvent.click(collapseBtn);
    expect(screen.getByRole("button", { name: "Expand sidebar" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Expand sidebar" }));
    expect(screen.getByRole("button", { name: "Collapse sidebar" })).toBeInTheDocument();

    // No verbatim Windows prefix leaked anywhere on Overview
    expect(document.body.textContent ?? "").not.toContain("\\\\?\\");
    expect(
      screen.getByText(/without the Tauri native bridge/i),
    ).toBeInTheDocument();
  });

  it("toggles Light and Dark theme from the header button", () => {
    render(<App />);
    const toggle = screen.getByRole("button", { name: /Switch to Dark Mode|Switch to Light Mode/i });
    const wasDark = document.documentElement.classList.contains("dark");
    fireEvent.click(toggle);
    expect(document.documentElement.classList.contains("dark")).toBe(!wasDark);
  });

  it("ConfirmDialog gates actions behind explicit user confirmation", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    render(
      <ConfirmDialog
        open
        title="Switch Apache port to 8080?"
        description="Port 80 is in use externally."
        confirmLabel="Use port 8080"
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    expect(onConfirm).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "Use port 8080" }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("renders all explicit process lifecycle state badges", () => {
    const states: ProcessState[] = [
      "NotStarted",
      "Starting",
      "Running",
      "Healthy",
      "Degraded",
      "Stopping",
      "Stopped",
      "Crashed",
      "Failed",
    ];
    render(
      <div>
        {states.map((s) => (
          <ProcessStateBadge key={s} state={s} />
        ))}
      </div>,
    );
    for (const s of states) {
      expect(screen.getByText(s)).toBeInTheDocument();
    }
  });

  it("renders empty state and populated diagnostics panel", () => {
    const noop = vi.fn();
    const { rerender } = render(
      <ProcessDiagnosticsPanel
        processes={[]}
        selected={null}
        onSelect={noop}
        onStart={noop}
        onStop={noop}
        onRestart={noop}
        onClearOutput={noop}
      />,
    );
    expect(screen.getByText("Process Supervisor Ready")).toBeInTheDocument();

    const sample: ProcessDiagnostics = {
      summary: {
        id: "worker-1",
        display_name: "Sample Worker",
        state: "Healthy",
        identity: {
          pid: 4321,
          creation_time_100ns: 123456,
          executable_path: "C:\\sample.exe",
        },
        exit_code: null,
        restart_count: 0,
        startup_duration_ms: 42,
        shutdown_duration_ms: null,
        last_failure_reason: null,
        last_health: {
          ok: true,
          latency_ms: 3,
          message: "TCP OK",
          checked_at: "2026-12-28T11:00:00Z",
          consecutive_successes: 2,
          consecutive_failures: 0,
        },
        job_active_processes: 1,
        kill_on_job_close: true,
        allow_force_kill_on_timeout: true,
        expected_port: 8080,
      },
      stdout_lines: ["ready DB_PASSWORD=[REDACTED]"],
      stderr_lines: [],
      transitions: [
        {
          from: "Starting",
          to: "Running",
          reason: "Spawned",
          timestamp: "2026-12-28T11:00:00Z",
        },
      ],
    };

    rerender(
      <ProcessDiagnosticsPanel
        processes={[sample.summary]}
        selected={sample}
        onSelect={noop}
        onStart={noop}
        onStop={noop}
        onRestart={noop}
        onClearOutput={noop}
      />,
    );
    expect(screen.getByText("Diagnostics: Sample Worker")).toBeInTheDocument();
    expect(screen.getByText("PID 4321")).toBeInTheDocument();
    expect(screen.getByText(/\[REDACTED\]/)).toBeInTheDocument();
  });

  it("renders RuntimeManagerPanel empty state and installed runtime details", () => {
    const noop = vi.fn();
    const { rerender } = render(
      <RuntimeManagerPanel
        guides={[
          {
            kind: "php",
            display_name: "PHP for Windows (NTS x64)",
            official_url: "https://windows.php.net/",
            license: "PHP License v3.01",
            filename_hint: "php-8.x.y-nts-Win32-vs17-x64.zip",
            verification_note: "Verify SHA-256.",
          },
        ]}
        runtimes={[]}
        detected={[]}
        busy={false}
        onOpenOfficialUrl={noop}
        onImport={noop}
        onValidate={noop}
        onRequestRemove={noop}
        onRecover={noop}
        onRescan={noop}
      />,
    );
    expect(screen.getByText(/No runtimes imported yet/i)).toBeInTheDocument();
    expect(screen.getByText("PHP for Windows (NTS x64)")).toBeInTheDocument();

    const sample: RuntimeMetadata = {
      schema: 1,
      id: "php-8.4.5-nts",
      kind: "php",
      version: "8.4.5",
      arch: "x64",
      os: "windows",
      source: "official_guide",
      install_dir: "C:\\LocalDev\\runtimes\\php\\php-8.4.5-nts",
      import_source_filename: "php-8.4.5-nts-Win32-vs17-x64.zip",
      checksum: {
        algorithm: "sha256",
        expected: "a".repeat(64),
        actual: "a".repeat(64),
        matched: true,
      },
      signature: {
        format: "none",
        signature_path: null,
        verified: false,
        note: "None",
      },
      install_status: "installed",
      verification_status: "verified",
      created_at: "2026-12-28T11:00:00Z",
      verified_at: "2026-12-28T11:00:00Z",
      notes: null,
    };

    rerender(
      <RuntimeManagerPanel
        guides={[]}
        runtimes={[sample]}
        detected={[]}
        busy={false}
        onOpenOfficialUrl={noop}
        onImport={noop}
        onValidate={noop}
        onRequestRemove={noop}
        onRecover={noop}
        onRescan={noop}
      />,
    );
    expect(screen.getByText("php-8.4.5-nts")).toBeInTheDocument();
    expect(screen.getByText("Verified")).toBeInTheDocument();
  });

  it("renders PhpManagerSection with external read-only badge and PATH note", () => {
    const overview: PhpOverview = {
      managed: [],
      external: [
        {
          info: {
            executable_path: "C:\\xampp\\php\\php.exe",
            cgi_executable_path: "C:\\xampp\\php\\php-cgi.exe",
            version: "8.2.12",
            major: 8,
            minor: 2,
            patch: 12,
            thread_safe: true,
            is_nts: false,
            arch: "x64",
            vc_tag: "vs16",
            banner: "PHP 8.2.12",
            loaded_ini: "C:\\xampp\\php\\php.ini",
            managed_ini: null,
            extension_dir: "C:\\xampp\\php\\ext",
            enabled_extensions: ["openssl"],
            available_extension_dlls: ["php_openssl.dll"],
            is_managed: false,
            runtime_id: null,
            source_label: "xampp",
          },
          validation: {
            is_valid: true,
            meets_target_version: false,
            is_nts: false,
            is_x64: true,
            vc_runtime_ok: true,
            has_php_cgi: true,
            extensions_dir_exists: true,
            laravel_extensions: [],
            warnings: ["This PHP build is Thread Safe (TS)."],
            errors: [],
          },
        },
      ],
      active_selection: null,
    };

    const { rerender } = render(
      <PhpManagerSection
        overview={overview}
        busy={false}
        onSetActive={vi.fn()}
        onToggleExtension={vi.fn()}
      />,
    );
    // External PHP installs are collapsed by default in the clean UI.
    expect(screen.queryByText("PHP 8.2.12")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /External installs detected \(read-only\)/i }));
    expect(screen.getByText("PHP 8.2.12")).toBeInTheDocument();
    expect(screen.queryByText("TS")).not.toBeInTheDocument();
    expect(screen.getByText(/Read-only \(xampp\)/i)).toBeInTheDocument();

    rerender(
      <PhpManagerSection
        overview={overview}
        busy={false}
        showTechnicalDetails
        onSetActive={vi.fn()}
        onToggleExtension={vi.fn()}
      />,
    );
    expect(screen.getByText("TS")).toBeInTheDocument();
  });

  it("renders ComposerManagerSection with read-only external badge and safe controls", () => {
    const overview: ComposerOverview = {
      managed: [],
      external: [
        {
          id: "external-laragon",
          state: "DetectedExternal",
          version: "2.10.3",
          phar_path: "C:\\laragon\\bin\\composer\\composer.phar",
          size_bytes: 3642137,
          is_managed: false,
          source_label: "laragon",
          verified_with_php: "C:\\laragon\\bin\\php\\php-8.3.37-Win32-vs16-x64\\php.exe",
          checksum: null,
          signature: null,
          verification_status: "unverified",
          warnings: [],
        },
      ],
      active_composer_id: null,
      active_php: null,
      config_path: "C:\\LocalDev\\config\\composer\\config.json",
    };

    render(
      <ComposerManagerSection
        overview={overview}
        config={null}
        lastResult={null}
        busy={false}
        onOpenOfficialUrl={vi.fn()}
        onInstallPhar={vi.fn()}
        onSetActive={vi.fn()}
        onRunAction={vi.fn()}
        onRequestProjectAction={vi.fn()}
        onSaveConfig={vi.fn()}
      />,
    );
    expect(screen.getByText("Composer Manager")).toBeInTheDocument();
    expect(screen.getByText("Composer 2.10.3")).toBeInTheDocument();
    expect(screen.getByText(/Read-only \(laragon\)/i)).toBeInTheDocument();
    expect(screen.getByText(/No automatic downloads or updates/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Diagnose/i })).toBeDisabled();
  });

  it("renders ApacheManagerSection with read-only external badge and third-party note", () => {
    const overview: ApacheOverview = {
      managed: [],
      external: [
        {
          id: "external-laragon-2.4.71",
          state: "DetectedExternal",
          info: {
            server_root: "C:\\laragon\\bin\\apache\\httpd-2.4.71-261112-Win64-VS18",
            httpd_exe: "C:\\laragon\\bin\\apache\\httpd-2.4.71-261112-Win64-VS18\\bin\\httpd.exe",
            version: "2.4.71",
            major: 2,
            minor: 4,
            patch: 71,
            arch: "x64",
            distribution_label: "Apache Lounge (third-party Windows build)",
            vc_tag: "VS18",
            mpm: "WinNT",
            module_magic_number: "20120211:142",
            apr_info: "APR 1.7.6",
            banner: "Server version: Apache/2.4.71 (Win64)",
            conf_dir_exists: true,
            mime_types_exists: true,
            missing_core_dlls: [],
            modules_count: 123,
            fcgid_module_path: null,
            is_managed: false,
            runtime_id: null,
            source_label: "laragon",
          },
          validation: {
            is_valid: true,
            is_x64: true,
            is_2_4: true,
            vc_runtime_ok: true,
            core_dlls_ok: true,
            mime_types_ok: true,
            has_mod_fcgid: false,
            warnings: ["mod_fcgid.so not found in modules\\."],
            errors: [],
          },
          verification_status: "unverified",
        },
      ],
      status: {
        state: "NotInstalled",
        active_runtime_id: null,
        version: null,
        httpd_exe: null,
        server_root: null,
        config_path: "C:\\LocalDev\\config\\apache\\httpd.conf",
        bind_address: "127.0.0.1",
        port: 80,
        document_root: "C:\\LocalDev\\www",
        fastcgi_enabled: false,
        selected_php_runtime_id: null,
        selected_php_cgi: null,
        pid: null,
        http_healthy: false,
        last_health_message: null,
        process: null,
      },
      config_settings: {
        bind_address: "127.0.0.1",
        port: 80,
        server_name: "127.0.0.1",
        document_root: "C:\\LocalDev\\www",
        directory_index: "index.php index.html",
        allow_override: "All",
        enable_directory_listing: false,
        fastcgi_enabled: false,
        fcgid_module_path: null,
        php_runtime_id: null,
        fcgid_max_processes: 16,
        fcgid_max_processes_per_class: 4,
        fcgid_max_request_len: 67108864,
        fcgid_io_timeout_secs: 120,
        fcgid_connect_timeout_secs: 15,
        fcgid_max_requests_per_process: 1000,
      },
      fastcgi_report: null,
    };

    render(
      <ApacheManagerSection
        overview={overview}
        phpOverview={null}
        diagnostics={null}
        logs={null}
        busy={false}
        onOpenOfficialUrl={vi.fn()}
        onSetActive={vi.fn()}
        onRequestConfigUpdate={vi.fn()}
        onValidateConfig={vi.fn()}
        onStart={vi.fn()}
        onStop={vi.fn()}
        onRestart={vi.fn()}
        onReload={vi.fn()}
        onLoadDiagnostics={vi.fn()}
        onLoadLogs={vi.fn()}
      />,
    );
    expect(screen.getByText("Apache HTTP Server")).toBeInTheDocument();
    expect(screen.getByText("Apache 2.4.71")).toBeInTheDocument();
    expect(screen.getByText(/Read-only \(laragon\)/i)).toBeInTheDocument();
    expect(screen.getByText(/third-party \(Apache Lounge\)/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Start$/i })).toBeDisabled();
  });

  it("renders MysqlManagerSection distinguishing MySQL 8.4 LTS and MariaDB read-only", () => {
    const overview: MysqlOverview = {
      managed: [],
      external: [
        {
          id: "external-laragon-mysql-8.4.3",
          state: "DetectedExternal",
          info: {
            engine: "my_sql",
            base_dir: "C:\\laragon\\bin\\mysql\\mysql-8.4.3-winx64",
            mysqld_exe: "C:\\laragon\\bin\\mysql\\mysql-8.4.3-winx64\\bin\\mysqld.exe",
            mysql_exe: null,
            mysqladmin_exe: null,
            mysqldump_exe: null,
            version: { raw: "8.4.3", major: 8, minor: 4, patch: 3, series: "8.4", is_lts: true },
            arch: "x64",
            banner: "mysqld 8.4.3",
            has_errmsg_sys: true,
            is_managed: false,
            runtime_id: null,
            source_label: "laragon",
            capabilities: {
              engine: "my_sql",
              supports_validate_config: true,
              uses_redo_log_capacity: true,
              has_mysqldump: true,
              has_mysqladmin: true,
              default_auth_plugin: "caching_sha2_password",
            },
          },
          validation: {
            is_valid: true,
            is_supported_engine: true,
            is_x64: true,
            is_supported_series: true,
            vc_runtime_ok: true,
            has_required_tools: true,
            has_errmsg_sys: true,
            warnings: [],
            errors: [],
          },
          verification_status: "unverified",
        },
        {
          id: "external-xampp-mariadb-10.4.32",
          state: "DetectedExternal",
          info: {
            engine: "maria_db_unsupported",
            base_dir: "C:\\xampp\\mysql",
            mysqld_exe: "C:\\xampp\\mysql\\bin\\mysqld.exe",
            mysql_exe: null,
            mysqladmin_exe: null,
            mysqldump_exe: null,
            version: {
              raw: "10.4.32",
              major: 10,
              minor: 4,
              patch: 32,
              series: "10.4",
              is_lts: false,
            },
            arch: "x64",
            banner: "10.4.32-MariaDB",
            has_errmsg_sys: true,
            is_managed: false,
            runtime_id: null,
            source_label: "xampp",
            capabilities: {
              engine: "maria_db_unsupported",
              supports_validate_config: false,
              uses_redo_log_capacity: false,
              has_mysqldump: true,
              has_mysqladmin: true,
              default_auth_plugin: "mysql_native_password",
            },
          },
          validation: {
            is_valid: false,
            is_supported_engine: false,
            is_x64: true,
            is_supported_series: false,
            vc_runtime_ok: true,
            has_required_tools: true,
            has_errmsg_sys: true,
            warnings: [],
            errors: ["Detected MariaDB — unsupported in v1.0."],
          },
          verification_status: "unverified",
        },
      ],
      instances: [],
      active_runtime_id: null,
      active_instance_id: null,
    };

    render(
      <MysqlManagerSection
        overview={overview}
        probe={null}
        databases={[]}
        users={[]}
        backups={[]}
        logs={null}
        busy={false}
        onOpenOfficialUrl={vi.fn()}
        onSetActiveRuntime={vi.fn()}
        onCreateInstance={vi.fn()}
        onRequestInitialize={vi.fn()}
        onStart={vi.fn()}
        onStop={vi.fn()}
        onTestConnection={vi.fn()}
        onLoadMetadata={vi.fn()}
        onCreateDatabase={vi.fn()}
        onRequestDropDatabase={vi.fn()}
        onCreateUser={vi.fn()}
        onGrantDatabase={vi.fn()}
        onUpdateUserPassword={vi.fn()}
        onRequestDeleteUser={vi.fn()}
        onCreateBackup={vi.fn()}
        onRequestRestoreBackup={vi.fn()}
        onLoadLogs={vi.fn()}
      />,
    );
    // External MySQL/MariaDB installs are collapsed by default (no scary red MariaDB error text).
    expect(screen.queryByText("MySQL 8.4.3")).not.toBeInTheDocument();
    expect(screen.queryByText("MariaDB 10.4.32")).not.toBeInTheDocument();
    expect(screen.queryByText(/unsupported in v1\.0/i)).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /External installs detected \(read-only\)/i }));
    expect(screen.getByText("MySQL 8.4.3")).toBeInTheDocument();
    expect(screen.getByText("MariaDB 10.4.32")).toBeInTheDocument();
    expect(screen.getByText("(laragon)")).toBeInTheDocument();
    expect(screen.getByText("(xampp)")).toBeInTheDocument();
    expect(screen.getByText(/Read-only \(MariaDB not managed\)/i)).toBeInTheDocument();
  });

  it("renders DomainsPanel and requires explicit UAC checkbox before applying hosts diff", () => {
    const onConfirm = vi.fn();
    render(
      <DomainsPanel
        domains={[
          {
            id: "myapp",
            project_id: null,
            domain: "myapp.test",
            document_root: "C:\\projects\\myapp\\public",
            php_runtime_id: "php-8.4.29-nts",
            vhost_enabled: true,
            config_path: "C:\\LocalDev\\config\\apache\\vhosts\\myapp.conf",
            include_ipv6: false,
            hosts_synced: false,
            desired_hosts_sync: false,
            effective_port: 8080,
            effective_url: "http://myapp.test:8080/",
            state: "VhostOnly",
            state_detail: "Apache VirtualHost ready (not yet added to Windows hosts).",
            last_synced_at: null,
          },
        ]}
        backups={[]}
        diffPreview={{
          has_changes: true,
          expected_hosts_sha256: "a".repeat(64),
          candidate_hosts_sha256: "b".repeat(64),
          current_managed_entries: [],
          desired_managed_entries: [{ ip: "127.0.0.1", domain: "myapp.test" }],
          added: [{ ip: "127.0.0.1", domain: "myapp.test" }],
          removed: [],
          conflicts: [],
          diff_lines: [{ kind: "add", text: "127.0.0.1 myapp.test" }],
          can_apply: true,
        }}
        diffMode="apply"
        checkResults={{}}
        busy={false}
        onPreviewSync={vi.fn()}
        onPreviewRemoveAll={vi.fn()}
        onPreviewRestoreBackup={vi.fn()}
        onConfirmApplyDiff={onConfirm}
        onCloseDiff={vi.fn()}
        onCheckResolution={vi.fn()}
        onToggleIpv6={vi.fn()}
        onToggleVhost={vi.fn()}
        onRequestRemoveDomain={vi.fn()}
      />,
    );
    expect(screen.getByText("myapp.test")).toBeInTheDocument();
    expect(screen.getByText("http://myapp.test:8080/")).toBeInTheDocument();
    const applyBtn = screen.getByRole("button", { name: "Apply via UAC" });
    expect(applyBtn).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox", { name: /localdev-helper\.exe/i }));
    expect(applyBtn).not.toBeDisabled();
    fireEvent.click(applyBtn);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("blocks Apply via UAC when DomainsPanel diff reports external conflicts", () => {
    render(
      <DomainsPanel
        domains={[]}
        backups={[]}
        diffPreview={{
          has_changes: true,
          expected_hosts_sha256: "a".repeat(64),
          candidate_hosts_sha256: "b".repeat(64),
          current_managed_entries: [],
          desired_managed_entries: [{ ip: "127.0.0.1", domain: "taken.test" }],
          added: [{ ip: "127.0.0.1", domain: "taken.test" }],
          removed: [],
          conflicts: [
            {
              domain: "taken.test",
              existing_ip: "127.0.0.1",
              line_number: 12,
              kind: "external_loopback",
              detail: "Line 12 already maps 'taken.test' externally.",
            },
          ],
          diff_lines: [{ kind: "add", text: "127.0.0.1 taken.test" }],
          can_apply: false,
        }}
        diffMode="apply"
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
    expect(screen.getByText(/External conflicts detected/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Apply via UAC" })).toBeDisabled();
  });

  it("synchronizes all 13 Rust ErrorCode variants in frontend IPC contract", () => {
    expect(ALL_ERROR_CODES).toEqual([
      "VALIDATION_FAILED",
      "PATH_OUTSIDE_BOUNDARY",
      "IO_ERROR",
      "DATABASE_ERROR",
      "CONFIG_ERROR",
      "PORT_CONFLICT",
      "PREREQUISITE_MISSING",
      "NOT_FOUND",
      "CANCELLED",
      "PERMISSION_DENIED",
      "ELEVATION_CANCELLED",
      "CONFLICT",
      "INTERNAL_ERROR",
    ]);
  });

  it("guards Tauri IPC calls when native bridge is missing or malformed", async () => {
    const win = window as Window & { __TAURI_INTERNALS__?: { invoke?: unknown } };
    const original = win.__TAURI_INTERNALS__;
    try {
      delete win.__TAURI_INTERNALS__;
      expect(hasTauriBridge()).toBe(false);

      await expect(installCoreBundle(true)).rejects.toMatchObject({
        code: "PREREQUISITE_MISSING",
        retryable: false,
      });
      await expect(listProjects()).rejects.toMatchObject({
        code: "PREREQUISITE_MISSING",
        retryable: false,
      });

      win.__TAURI_INTERNALS__ = {};
      expect(hasTauriBridge()).toBe(false);
    } finally {
      if (original === undefined) delete win.__TAURI_INTERNALS__;
      else win.__TAURI_INTERNALS__ = original;
    }
  });

  it("disables QuickSetupSection native actions in browser preview mode", () => {
    render(
      <QuickSetupSection
        bridgeAvailable={false}
        phpOverview={null}
        composerOverview={null}
        apacheOverview={null}
        mysqlOverview={null}
        caBundle={null}
        guides={[]}
        detected={[]}
        offers={[]}
        offersLoading={false}
        busy={false}
        onRefreshOffers={vi.fn()}
        onRequestDownloadInstall={vi.fn()}
        onRequestInstallCoreBundle={vi.fn()}
        onRequestQuickImport={vi.fn()}
        onOpenOfficialUrl={vi.fn()}
        onOpenTab={vi.fn()}
      />,
    );

    expect(screen.getByRole("button", { name: /Install Core Stack/i })).toBeDisabled();
    expect(screen.getByRole("button", { name: /Check Official Versions/i })).toBeDisabled();
  });

  it("disables Runtimes actions in App preview mode without throwing invoke error", () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Runtimes$/i }));

    expect(screen.getByRole("button", { name: /Install Core Stack/i })).toBeDisabled();
    expect(screen.getByRole("button", { name: /Check Official Versions/i })).toBeDisabled();
    expect(
      screen.queryByText(/Cannot read properties of undefined \(reading 'invoke'\)/i),
    ).not.toBeInTheDocument();

    // Databases view is cleanly separated from Runtimes (no runtime tab strip or purple banner).
    fireEvent.click(screen.getByRole("button", { name: /^Databases$/i }));
    expect(screen.queryByRole("tablist", { name: /Runtime management tabs/i })).not.toBeInTheDocument();
    expect(screen.queryByText("Runtime Manager")).not.toBeInTheDocument();
    expect(screen.queryByText(/GPLv2 · Guided ZIP import only/i)).not.toBeInTheDocument();
  });
});
