import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { CommandPalette } from "../components/CommandPalette";
import { EditorPickerButton } from "../components/EditorPickerButton";
import { ErrorExplainerButton } from "../components/ErrorExplainerButton";
import { DoctorView } from "../features/doctor/DoctorView";
import { HomeDashboard, formatActivityLine } from "../features/home/HomeDashboard";
import { formatError, stripVerbatimPath } from "../utils/format";
import { LogsView } from "../features/logs/LogsView";
import { OnboardingWizard } from "../features/onboarding/OnboardingWizard";
import { ProjectHealthStrip } from "../features/projects/ProjectHealthStrip";
import { ProjectTerminalPanel } from "../features/projects/ProjectTerminalPanel";
import { PhpManagerSection } from "../features/runtimes/PhpManagerSection";
import type {
  ApacheInstallation,
  ApacheOverview,
  MysqlInstallation,
  MysqlInstanceSummary,
  MysqlOverview,
  OnboardingStatus,
  PhpOverview,
} from "../types/ipc";
import type { ProjectSummaryView } from "../types/projects";

function makeApacheInstall(isManaged: boolean): ApacheInstallation {
  return {
    id: isManaged ? "apache-2.4.62" : "external-xampp-apache",
    state: isManaged ? "Running" : "DetectedExternal",
    info: {
      server_root: isManaged ? "C:\\LocalDev\\runtimes\\apache" : "C:\\xampp\\apache",
      httpd_exe: isManaged ? "C:\\LocalDev\\runtimes\\apache\\bin\\httpd.exe" : "C:\\xampp\\apache\\bin\\httpd.exe",
      version: "2.4.62",
      major: 2,
      minor: 4,
      patch: 62,
      arch: "x64",
      distribution_label: "Apache Lounge",
      vc_tag: "vs17",
      mpm: "winnt",
      module_magic_number: null,
      apr_info: null,
      banner: "Apache/2.4.62",
      conf_dir_exists: true,
      mime_types_exists: true,
      missing_core_dlls: [],
      modules_count: 10,
      fcgid_module_path: null,
      is_managed: isManaged,
      runtime_id: isManaged ? "apache-2.4.62" : null,
      source_label: isManaged ? "managed" : "xampp",
    },
    validation: {
      is_valid: true,
      is_x64: true,
      is_2_4: true,
      vc_runtime_ok: true,
      core_dlls_ok: true,
      mime_types_ok: true,
      has_mod_fcgid: true,
      warnings: [],
      errors: [],
    },
    verification_status: "verified",
  };
}

function makeApacheOverview(managed: ApacheInstallation[], external: ApacheInstallation[]): ApacheOverview {
  return {
    managed,
    external,
    status: {
      state: managed.length > 0 ? "Running" : "NotInstalled",
      active_runtime_id: managed[0]?.id ?? null,
      version: managed[0]?.info.version ?? null,
      httpd_exe: managed[0]?.info.httpd_exe ?? null,
      server_root: managed[0]?.info.server_root ?? null,
      config_path: "C:\\LocalDev\\config\\apache\\httpd.conf",
      bind_address: "127.0.0.1",
      port: 80,
      document_root: "C:\\LocalDev\\www",
      fastcgi_enabled: true,
      selected_php_runtime_id: null,
      selected_php_cgi: null,
      pid: managed.length > 0 ? 1234 : null,
      http_healthy: managed.length > 0,
      last_health_message: null,
      process: null,
    },
    config_settings: {
      bind_address: "127.0.0.1",
      port: 80,
      server_name: "localhost",
      document_root: "C:\\LocalDev\\www",
      directory_index: "index.php index.html",
      allow_override: "All",
      enable_directory_listing: false,
      fastcgi_enabled: true,
      fcgid_module_path: null,
      php_runtime_id: null,
      fcgid_max_processes: 8,
      fcgid_max_processes_per_class: 4,
      fcgid_max_request_len: 134217728,
      fcgid_io_timeout_secs: 60,
      fcgid_connect_timeout_secs: 15,
      fcgid_max_requests_per_process: 500,
    },
    fastcgi_report: null,
  };
}

function makeMysqlInstall(isManaged: boolean): MysqlInstallation {
  return {
    id: isManaged ? "mysql-8.4.3" : "external-xampp-mariadb",
    state: isManaged ? "Configured" : "DetectedExternal",
    info: {
      engine: isManaged ? "my_sql" : "maria_db_unsupported",
      base_dir: isManaged ? "C:\\LocalDev\\runtimes\\mysql" : "C:\\xampp\\mysql",
      mysqld_exe: isManaged ? "C:\\LocalDev\\runtimes\\mysql\\bin\\mysqld.exe" : "C:\\xampp\\mysql\\bin\\mysqld.exe",
      mysql_exe: null,
      mysqladmin_exe: null,
      mysqldump_exe: null,
      version: {
        raw: isManaged ? "8.4.3" : "10.4.32",
        major: isManaged ? 8 : 10,
        minor: 4,
        patch: isManaged ? 3 : 32,
        series: isManaged ? "8.4" : "10.4",
        is_lts: isManaged,
      },
      arch: "x64",
      banner: isManaged ? "mysql 8.4.3" : "mariadb 10.4.32",
      has_errmsg_sys: true,
      is_managed: isManaged,
      runtime_id: isManaged ? "mysql-8.4.3" : null,
      source_label: isManaged ? "managed" : "xampp",
      capabilities: {
        engine: isManaged ? "my_sql" : "maria_db_unsupported",
        supports_validate_config: isManaged,
        uses_redo_log_capacity: isManaged,
        has_mysqldump: true,
        has_mysqladmin: true,
        default_auth_plugin: "caching_sha2_password",
      },
    },
    validation: {
      is_valid: true,
      is_supported_engine: isManaged,
      is_x64: true,
      is_supported_series: isManaged,
      vc_runtime_ok: true,
      has_required_tools: true,
      has_errmsg_sys: true,
      warnings: [],
      errors: [],
    },
    verification_status: "verified",
  };
}

function makeMysqlInstance(initialized: boolean): MysqlInstanceSummary {
  return {
    id: "mysql-1",
    runtime_id: "mysql-8.4.3",
    version: "8.4.3",
    data_dir: "C:\\LocalDev\\data\\mysql\\mysql-1",
    config_path: "C:\\LocalDev\\config\\mysql\\mysql-1.ini",
    error_log_path: "C:\\LocalDev\\logs\\mysql-1.err",
    bind_address: "127.0.0.1",
    port: 3306,
    initialized,
    initialization_interrupted: false,
    has_root_credential: true,
    state: initialized ? "Stopped" : "Uninitialized",
    pid: null,
    db_healthy: false,
    last_health_message: null,
    process: null,
  };
}

function makeMysqlOverview(
  managed: MysqlInstallation[],
  external: MysqlInstallation[],
  instances: MysqlInstanceSummary[],
): MysqlOverview {
  return {
    managed,
    external,
    instances,
    active_runtime_id: managed[0]?.id ?? null,
    active_instance_id: instances[0]?.id ?? null,
  };
}

function makeProject(overrides: Partial<ProjectSummaryView> = {}): ProjectSummaryView {
  return {
    id: "proj-1",
    name: "starter-blog",
    root_path: "C:\\LocalDev\\projects\\starter-blog",
    project_type: "laravel",
    laravel_version: "12.0.0",
    php_requirement: "^8.2",
    php_runtime_id: "php-8.4.29-nts",
    composer_runtime_id: "composer-2.11.4",
    domain: "starter-blog.test",
    effective_url: "http://starter-blog.test/",
    vhost_id: "vh-1",
    vhost_enabled: true,
    domain_state: "Active",
    domain_detail: "ok",
    mysql_instance_id: "mysql-1",
    db_name: "starter_blog",
    db_user: "starter_u",
    has_db_credential: true,
    health_status: "healthy",
    last_health_check_at: null,
    last_error: null,
    created_at: "2026-12-30T00:00:00Z",
    updated_at: "2026-12-30T00:00:00Z",
    ...overrides,
  };
}

describe("Batch 2–6 New Features & Regressions", () => {
  it("HomeDashboard renders honest project statuses and zero nested interactive switches", () => {
    const { container } = render(
      <HomeDashboard
        bridgeAvailable
        doctor={null}
        onboardingStatus={null}
        phpOverview={null}
        composerOverview={null}
        mysqlOverview={makeMysqlOverview([makeMysqlInstall(true)], [], [makeMysqlInstance(true)])}
        apacheOverview={makeApacheOverview([makeApacheInstall(true)], [])}
        stackStatus={{
          mysql_instance_id: "mysql-1",
          mysql_port: 3306,
          mysql_state: "Stopped",
          mysql_pid: null,
          apache_port: 80,
          apache_state: "Running",
          apache_pid: 1234,
          any_running: true,
          active_services: ["apache"],
          recovery_outcomes: [],
        }}
        logs={null}
        projects={[
          makeProject({ id: "p-cfg", name: "active-vhost", vhost_enabled: true, domain_state: "Active" }),
          makeProject({ id: "p-pend", name: "pending-vhost", vhost_enabled: true, domain_state: "VhostOnly" }),
          makeProject({ id: "p-run", name: "live-serve", vhost_enabled: false, domain_state: null }),
        ]}
        projectServers={{
          "p-run": {
            project_id: "p-run",
            mode: "artisan_serve",
            running: true,
            state: "Healthy",
            port: 8000,
            url: "http://127.0.0.1:8000/",
            pid: 9999,
            last_error: null,
          },
        }}
        busy={false}
        onCreateProject={vi.fn()}
        onOpenProjectDetail={vi.fn()}
        onOpenProjectUrl={vi.fn()}
        onOpenProjectTerminal={vi.fn()}
        onStartProjectServer={vi.fn()}
        onOpenRuntimesTab={vi.fn()}
        onOpenDatabases={vi.fn()}
        onToggleApache={vi.fn()}
        onToggleMysql={vi.fn()}
      />,
    );

    // BUG-10: vhost-enabled + apacheRunning alone is NOT marked Running!
    expect(screen.getByText("Configured")).toBeInTheDocument();
    expect(screen.getByText("Pending hosts")).toBeInTheDocument();
    expect(screen.getAllByText("Running").length).toBeGreaterThanOrEqual(2);

    // BUG-12: Zero nested interactive elements inside [role="button"] or <button>
    const switches = container.querySelectorAll('button[role="switch"]');
    expect(switches.length).toBe(2);
    for (const sw of switches) {
      expect(sw.parentElement?.closest('[role="button"]')).toBeNull();
      expect(sw.parentElement?.closest("button")).toBeNull();
    }
  });

  it("HomeDashboard shows External (Read-only) and Setup Managed CTA when only external runtimes exist", () => {
    const onOpenRuntimesTab = vi.fn();
    const { container } = render(
      <HomeDashboard
        bridgeAvailable
        doctor={null}
        onboardingStatus={null}
        phpOverview={null}
        composerOverview={null}
        mysqlOverview={makeMysqlOverview([], [makeMysqlInstall(false)], [])}
        apacheOverview={makeApacheOverview([], [makeApacheInstall(false)])}
        stackStatus={null}
        logs={null}
        projects={[]}
        projectServers={{}}
        busy={false}
        onCreateProject={vi.fn()}
        onOpenProjectDetail={vi.fn()}
        onOpenProjectUrl={vi.fn()}
        onOpenProjectTerminal={vi.fn()}
        onStartProjectServer={vi.fn()}
        onOpenRuntimesTab={onOpenRuntimesTab}
        onOpenDatabases={vi.fn()}
        onToggleApache={vi.fn()}
        onToggleMysql={vi.fn()}
      />,
    );

    expect(container.querySelectorAll('button[role="switch"]').length).toBe(0);
    expect(screen.getAllByText("External detected")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Install Apache →" })).not.toBeInTheDocument();
    const nginxBtn = screen.getByRole("button", { name: "Nginx" });
    const setupMysqlBtn = screen.getByRole("button", { name: "Setup →" });
    fireEvent.click(nginxBtn);
    fireEvent.click(setupMysqlBtn);
    expect(onOpenRuntimesTab).toHaveBeenNthCalledWith(1, "nginx");
    expect(onOpenRuntimesTab).toHaveBeenNthCalledWith(2, "mysql");
  });

  it("HomeDashboard shows Not installed / Not initialized without disabled switches when unmanaged", () => {
    const { container } = render(
      <HomeDashboard
        bridgeAvailable
        doctor={null}
        onboardingStatus={null}
        phpOverview={null}
        composerOverview={null}
        mysqlOverview={makeMysqlOverview([makeMysqlInstall(true)], [], [makeMysqlInstance(false)])}
        apacheOverview={makeApacheOverview([], [])}
        stackStatus={null}
        dataRoot={"\\\\?\\C:\\LocalDev"}
        showTechnicalDetails
        logs={{
          file_path: "C:\\LocalDev\\logs\\localdev.jsonl",
          lines: [
            "",
            '{"timestamp":"2026-12-31T04:41:47.123Z","level":"info","fields":{"message":"LocalDev Studio started"}}',
            "Plain fallback activity line",
          ],
          truncated: false,
        }}
        projects={[]}
        projectServers={{}}
        busy={false}
        onCreateProject={vi.fn()}
        onOpenProjectDetail={vi.fn()}
        onOpenProjectUrl={vi.fn()}
        onOpenProjectTerminal={vi.fn()}
        onStartProjectServer={vi.fn()}
        onOpenRuntimesTab={vi.fn()}
        onOpenDatabases={vi.fn()}
        onToggleApache={vi.fn()}
        onToggleMysql={vi.fn()}
      />,
    );

    expect(container.querySelectorAll('button[role="switch"]').length).toBe(0);
    expect(screen.getByText("C:\\LocalDev")).toBeInTheDocument();
    expect(container.textContent ?? "").not.toContain("\\\\?\\");
    expect(screen.getByText("Not initialized")).toBeInTheDocument();
    expect(screen.getAllByText("Not installed").length).toBeGreaterThanOrEqual(1);
    expect(
      screen.getByText(/^\[\d{2}:\d{2}:\d{2}\] INFO  LocalDev Studio started$/, {
        normalizer: (s) => s,
      }),
    ).toBeInTheDocument();
    expect(screen.getByText("Plain fallback activity line")).toBeInTheDocument();
    expect(formatActivityLine("not json")).toBe("not json");
    expect(
      formatActivityLine(
        '{"timestamp":"2026-12-31T10:15:09Z","level":"warn","fields":{"message":"Port busy"}}',
      ),
    ).toMatch(/^\[\d{2}:\d{2}:\d{2}\] WARN  Port busy$/);
  });

  it("HomeDashboard shows clean port conflict action and never renders [object Object]", () => {
    const onRequestPortChange = vi.fn();
    const portConflictDoctor = {
      data_root: "\\\\?\\C:\\LocalDev",
      metadata_dir: "C:\\Meta",
      app_logs_dir: "C:\\Logs",
      path_warnings: { has_spaces: false, exceeds_recommended_length: false, in_program_files: false },
      prerequisites: [],
      port_conflicts: [
        {
          service: "apache" as const,
          configured_port: 80,
          in_use: true,
          owners: [],
          suggested_port: 8080,
          explanation: "Laragon Apache is listening on port 80.",
        },
        {
          service: "mysql" as const,
          configured_port: 3306,
          in_use: true,
          owners: [],
          suggested_port: 3307,
          explanation: "Laragon MySQL is listening on port 3306.",
        },
      ],
      is_loopback_bind: true,
    };

    // Uninstalled Apache & uninitialized MySQL conflicts are ignored on Overview.
    const { rerender } = render(
      <HomeDashboard
        bridgeAvailable
        doctor={portConflictDoctor}
        onboardingStatus={null}
        phpOverview={null}
        composerOverview={null}
        mysqlOverview={null}
        apacheOverview={null}
        stackStatus={null}
        logs={null}
        projects={[]}
        projectServers={{}}
        busy={false}
        onCreateProject={vi.fn()}
        onOpenProjectDetail={vi.fn()}
        onOpenProjectUrl={vi.fn()}
        onOpenProjectTerminal={vi.fn()}
        onStartProjectServer={vi.fn()}
        onOpenRuntimesTab={vi.fn()}
        onOpenDatabases={vi.fn()}
        onRequestPortChange={onRequestPortChange}
        onToggleApache={vi.fn()}
        onToggleMysql={vi.fn()}
      />,
    );
    expect(screen.queryByRole("button", { name: "Use 8080" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Use 3307" })).not.toBeInTheDocument();

    // Managed Apache installed -> Apache conflict surfaces cleanly while uninitialized MySQL stays hidden.
    rerender(
      <HomeDashboard
        bridgeAvailable
        doctor={portConflictDoctor}
        onboardingStatus={null}
        phpOverview={null}
        composerOverview={null}
        mysqlOverview={null}
        apacheOverview={makeApacheOverview([makeApacheInstall(true)], [])}
        stackStatus={null}
        logs={null}
        projects={[]}
        projectServers={{}}
        busy={false}
        onCreateProject={vi.fn()}
        onOpenProjectDetail={vi.fn()}
        onOpenProjectUrl={vi.fn()}
        onOpenProjectTerminal={vi.fn()}
        onStartProjectServer={vi.fn()}
        onOpenRuntimesTab={vi.fn()}
        onOpenDatabases={vi.fn()}
        onRequestPortChange={onRequestPortChange}
        onToggleApache={vi.fn()}
        onToggleMysql={vi.fn()}
      />,
    );

    const useAltBtn = screen.getByRole("button", { name: "Use 8080" });
    expect(screen.queryByRole("button", { name: "Use 3307" })).not.toBeInTheDocument();
    fireEvent.click(useAltBtn);
    expect(onRequestPortChange).toHaveBeenCalledTimes(1);
    expect(formatError({ message: "Port 1025 in use.", remediation: "Stop Mailpit." })).toBe(
      "Port 1025 in use. Stop Mailpit.",
    );
    expect(formatError({ message: "Port 1025 in use." })).not.toContain("[object Object]");
  });

  it("EditorPickerButton supports 0-editor toast error, 1-click launch, and multi-editor dropdown", async () => {
    const win = window as Window & {
      __TAURI_INTERNALS__?: {
        invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
      };
    };
    const orig = win.__TAURI_INTERNALS__;
    try {
      // Case 1: 0 editors detected -> clickable, shows clear error message
      const invokeNone = vi.fn().mockImplementation(async (cmd: string) => {
        if (cmd === "editor_list_installed") return [];
        return undefined;
      });
      win.__TAURI_INTERNALS__ = { invoke: invokeNone };
      const onError = vi.fn();
      const { unmount } = render(<EditorPickerButton projectId="p1" compact onError={onError} />);
      const btn = screen.getByRole("button", { name: "IDE" });
      expect(btn).not.toBeDisabled();
      fireEvent.click(btn);
      await waitFor(() => {
        expect(onError).toHaveBeenCalledWith(expect.stringMatching(/No supported code editor detected/i));
      });
      unmount();

      // Case 2: 1 editor detected -> 1-click direct launch
      const invokeOne = vi.fn().mockImplementation(async (cmd: string) => {
        if (cmd === "editor_list_installed") {
          return [{ id: "vscode", name: "Visual Studio Code", executable_path: "C:\\Code.exe" }];
        }
        if (cmd === "project_open_in_editor") return undefined;
        return undefined;
      });
      win.__TAURI_INTERNALS__ = { invoke: invokeOne };
      const onOpened = vi.fn();
      const r2 = render(<EditorPickerButton projectId="p2" compact onOpened={onOpened} />);
      await waitFor(() => {
        expect(screen.getByTitle("Open in Visual Studio Code")).toBeInTheDocument();
      });
      fireEvent.click(screen.getByTitle("Open in Visual Studio Code"));
      await waitFor(() => {
        expect(invokeOne).toHaveBeenCalledWith(
          "project_open_in_editor",
          {
            projectId: "p2",
            editorId: "vscode",
          },
          undefined,
        );
        expect(onOpened).toHaveBeenCalledWith("Visual Studio Code");
      });
      r2.unmount();

      // Case 3: multiple editors -> dropdown + Escape closes + structured ApiError formatted cleanly
      const invokeMany = vi.fn().mockImplementation(async (cmd: string) => {
        if (cmd === "editor_list_installed") {
          return [
            { id: "vscode", name: "Visual Studio Code", executable_path: "C:\\Code.exe" },
            { id: "cursor", name: "Cursor", executable_path: "C:\\Cursor.exe" },
          ];
        }
        if (cmd === "project_open_in_editor") {
          throw { code: "IO_ERROR", message: "Editor failed to start.", remediation: "Reinstall VS Code." };
        }
        return undefined;
      });
      win.__TAURI_INTERNALS__ = { invoke: invokeMany };
      const onMultiError = vi.fn();
      render(<EditorPickerButton projectId="p3" compact onError={onMultiError} />);
      await waitFor(() => {
        expect(screen.getByRole("button", { name: "IDE" })).toHaveAttribute("aria-haspopup", "menu");
      });
      fireEvent.click(screen.getByRole("button", { name: "IDE" }));
      expect(screen.getByRole("menuitem", { name: "Cursor" })).toBeInTheDocument();
      fireEvent.keyDown(document, { key: "Escape" });
      expect(screen.queryByRole("menuitem", { name: "Cursor" })).not.toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "IDE" }));
      fireEvent.click(screen.getByRole("menuitem", { name: "Visual Studio Code" }));
      await waitFor(() => {
        expect(onMultiError).toHaveBeenCalledWith("Editor failed to start. Reinstall VS Code.");
      });
    } finally {
      if (orig === undefined) delete win.__TAURI_INTERNALS__;
      else win.__TAURI_INTERNALS__ = orig;
    }
  });

  it("CommandPalette supports keyboard navigation (ArrowDown, ArrowUp, Enter, Escape)", () => {
    const runFirst = vi.fn();
    const runSecond = vi.fn();
    const onClose = vi.fn();

    render(
      <CommandPalette
        open
        items={[
          { id: "a", label: "Open Overview", group: "Page", run: runFirst },
          { id: "b", label: "Start Stack", group: "Action", run: runSecond },
        ]}
        onClose={onClose}
      />,
    );

    const input = screen.getByRole("combobox", { name: "Command palette search" });
    fireEvent.keyDown(input, { key: "ArrowDown" });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(runSecond).toHaveBeenCalledTimes(1);
    expect(runFirst).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("OnboardingWizard shows live bundled progress, Retry Setup on error, and instant SQLite starter CTA", () => {
    const onRetry = vi.fn();
    const onCreateSqlite = vi.fn();
    const status: OnboardingStatus = {
      app_version: "0.1.0",
      needs_onboarding: true,
      has_saved_settings: false,
      onboarding_completed: false,
      data_root: "C:\\LocalDev",
      metadata_dir: "C:\\Meta",
      data_root_missing: false,
      data_root_inspection: {
        path: "C:\\LocalDev",
        exists: true,
        is_directory: true,
        has_marker: false,
        marker: null,
        marker_error: null,
        has_existing_layout: false,
        detected_subdirs: [],
        warnings: { has_spaces: false, exceeds_recommended_length: false, in_program_files: false },
        valid: true,
        validation_error: null,
      },
      existing_root_detected: false,
      helper: {
        state: "ready",
        path: null,
        expected_version: "0.1.0",
        detected_version: "0.1.0",
        message: "ok",
      },
      prerequisites: [],
      port_conflicts: [],
      runtimes: [],
      ca_bundle: { state: "ready", certificate_count: 113, detail: "ok" },
      detected_archives_count: 0,
      setup_warnings: [],
    };

    render(
      <OnboardingWizard
        open
        initialStep={4}
        status={status}
        busy={false}
        error={null}
        canClose
        bundledProgress={[
          { step: 1, total: 3, label: "Mozilla CA Bundle", status: "done", detail: "Installed 113 certs" },
          { step: 2, total: 3, label: "PHP 8.4.29", status: "error", detail: "Checksum mismatch" },
        ]}
        bundledError={{ errors: ["PHP checksum mismatch"], remediation: "Retry" }}
        onRetryBundled={onRetry}
        onCreateFirstSqliteProject={onCreateSqlite}
        onInspectPath={vi.fn()}
        onPickFolder={vi.fn()}
        onOpenOfficialUrl={vi.fn()}
        onComplete={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText(/Installed 113 certs/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Retry Setup" }));
    expect(onRetry).toHaveBeenCalledTimes(1);

    fireEvent.click(
      screen.getByRole("button", { name: /Create Your First Laravel Project \(Instant SQLite\)/i }),
    );
    expect(onCreateSqlite).toHaveBeenCalledTimes(1);
  });

  it("LogsView filters by source, severity, search text, and renders offline Error Explainer", async () => {
    const onNav = vi.fn();
    render(
      <LogsView
        logs={{
          file_path: "C:\\LocalDev\\logs\\localdev.jsonl",
          lines: [
            "INFO Server started cleanly",
            "ERROR SQLSTATE[HY000] [1045] Access denied for user 'dev'@'127.0.0.1'",
          ],
          truncated: false,
        }}
        apacheLogs={{
          log_kind: "error",
          file_path: "C:\\LocalDev\\logs\\apache.log",
          lines: ["WARN AH00558: ServerName notice"],
          truncated: false,
        }}
        onNavigate={onNav}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "apache" }));
    expect(screen.getByText(/AH00558/)).toBeInTheDocument();
    expect(screen.queryByText(/Server started cleanly/)).not.toBeInTheDocument();

    fireEvent.click(screen.getAllByRole("button", { name: "all" })[0]);
    fireEvent.click(screen.getByRole("button", { name: "error" }));
    expect(screen.getAllByText(/Access denied for user/).length).toBeGreaterThanOrEqual(1);

    fireEvent.click(screen.getByRole("button", { name: "Explain Error" }));
    await waitFor(() => {
      expect(screen.getByText("MySQL rejected the username or password")).toBeInTheDocument();
    });
  });

  it("LogsView and ProjectTerminalPanel scroll only their inner container and never call scrollIntoView", () => {
    const origScrollIntoView = Element.prototype.scrollIntoView;
    const scrollIntoViewSpy = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoViewSpy;
    try {
      const { rerender, container } = render(
        <LogsView
          logs={{
            file_path: "C:\\LocalDev\\logs\\localdev.jsonl",
            lines: ["INFO Line 1"],
            truncated: false,
          }}
        />,
      );
      const logBox = container.querySelector('div[class*="max-h-[65vh]"]') as HTMLDivElement;
      expect(logBox).not.toBeNull();
      Object.defineProperty(logBox, "scrollHeight", { value: 500, configurable: true });
      Object.defineProperty(logBox, "clientHeight", { value: 200, configurable: true });
      logBox.scrollTop = 280; // near bottom (500 - 280 - 200 = 20 <= 40)
      fireEvent.scroll(logBox);
      rerender(
        <LogsView
          logs={{
            file_path: "C:\\LocalDev\\logs\\localdev.jsonl",
            lines: ["INFO Line 1", "INFO Line 2"],
            truncated: false,
          }}
        />,
      );
      expect(logBox.scrollTop).toBe(500);

      // Scrolling up manually stops auto-jumping until back near bottom or re-enabled.
      logBox.scrollTop = 50;
      fireEvent.scroll(logBox);
      rerender(
        <LogsView
          logs={{
            file_path: "C:\\LocalDev\\logs\\localdev.jsonl",
            lines: ["INFO Line 1", "INFO Line 2", "INFO Line 3"],
            truncated: false,
          }}
        />,
      );
      expect(logBox.scrollTop).toBe(50);

      const term = render(
        <ProjectTerminalPanel
          projectId="proj-scroll"
          projectName="starter-blog"
          onRunArtisan={vi.fn()}
          onOpenExternalPowerShell={vi.fn()}
        />,
      );
      const termBox = term.container.querySelector(".ld-terminal .overflow-y-auto") as HTMLDivElement;
      expect(termBox).not.toBeNull();
      expect(scrollIntoViewSpy).not.toHaveBeenCalled();
    } finally {
      Element.prototype.scrollIntoView = origScrollIntoView;
    }
  });

  it("DoctorView hides msvc_build_tools in Simple Mode, strips verbatim paths, and formatError handles ApiError", () => {
    expect(stripVerbatimPath("\\\\?\\C:\\LocalDev\\runtimes\\php.exe")).toBe(
      "C:\\LocalDev\\runtimes\\php.exe",
    );
    expect(
      formatError({
        code: "PORT_CONFLICT",
        message: "Port 1025 is already in use.",
        remediation: "Stop Mailpit.",
      }),
    ).toBe("Port 1025 is already in use. Stop Mailpit.");

    const { rerender } = render(
      <DoctorView
        bridgeAvailable
        loading={false}
        doctor={{
          data_root: "\\\\?\\C:\\LocalDev",
          metadata_dir: "\\\\?\\C:\\Meta",
          app_logs_dir: "\\\\?\\C:\\LocalDev\\logs",
          path_warnings: { has_spaces: false, exceeds_recommended_length: false, in_program_files: false },
          prerequisites: [
            {
              id: "webview2",
              label: "WebView2 Runtime",
              state: "ready",
              detected_version: "130",
              detail: "Ready",
            },
            {
              id: "msvc_build_tools",
              label: "Rust MSVC & VS C++ Build Tools (source builds)",
              state: "warning",
              detected_version: null,
              detail: "Incomplete",
            },
          ],
          port_conflicts: [],
          is_loopback_bind: true,
        }}
        onboardingStatus={null}
        stackStatus={null}
        lastStackReport={null}
        onManageRuntimes={vi.fn()}
        onOpenWizard={vi.fn()}
        onStartAll={vi.fn()}
        onStopAll={vi.fn()}
        onRequestPortChange={vi.fn()}
        onOpenOfficialUrl={vi.fn()}
      />,
    );

    expect(screen.getByText("C:\\LocalDev")).toBeInTheDocument();
    expect(screen.queryByText(/Rust MSVC & VS C\+\+ Build Tools/)).not.toBeInTheDocument();

    rerender(
      <DoctorView
        bridgeAvailable
        loading={false}
        showTechnicalDetails
        doctor={{
          data_root: "\\\\?\\C:\\LocalDev",
          metadata_dir: "\\\\?\\C:\\Meta",
          app_logs_dir: "\\\\?\\C:\\LocalDev\\logs",
          path_warnings: { has_spaces: false, exceeds_recommended_length: false, in_program_files: false },
          prerequisites: [
            {
              id: "msvc_build_tools",
              label: "Rust MSVC & VS C++ Build Tools (source builds)",
              state: "warning",
              detected_version: null,
              detail: "Incomplete",
            },
          ],
          port_conflicts: [],
          is_loopback_bind: true,
        }}
        onboardingStatus={null}
        stackStatus={null}
        lastStackReport={null}
        onManageRuntimes={vi.fn()}
        onOpenWizard={vi.fn()}
        onStartAll={vi.fn()}
        onStopAll={vi.fn()}
        onRequestPortChange={vi.fn()}
        onOpenOfficialUrl={vi.fn()}
      />,
    );
    expect(screen.getByText(/Rust MSVC & VS C\+\+ Build Tools/)).toBeInTheDocument();
  });

  it("ProjectHealthStrip and ErrorExplainerButton render accessible status info", async () => {
    render(
      <div>
        <ProjectHealthStrip project={makeProject()} />
        <ErrorExplainerButton errorText="cURL error 60: SSL certificate problem" />
      </div>,
    );

    expect(
      screen.getByLabelText(/Project health strip for starter-blog: PHP ready, Database ready, Domain ready/i),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Explain Error" }));
    await waitFor(() => {
      expect(screen.getAllByText(/cacert\.pem/i).length).toBeGreaterThanOrEqual(1);
    });
  });

  it("PhpManagerSection preset switcher invokes onApplyPreset cleanly", () => {
    const onApplyPreset = vi.fn();
    const overview: PhpOverview = {
      managed: [
        {
          info: {
            executable_path: "C:\\LocalDev\\runtimes\\php\\php-8.4.29-nts\\php.exe",
            cgi_executable_path: "C:\\LocalDev\\runtimes\\php\\php-8.4.29-nts\\php-cgi.exe",
            version: "8.4.29",
            major: 8,
            minor: 4,
            patch: 29,
            thread_safe: false,
            is_nts: true,
            arch: "x64",
            vc_tag: "vs17",
            banner: "PHP 8.4.29",
            loaded_ini: "C:\\LocalDev\\config\\php\\php.ini",
            managed_ini: "C:\\LocalDev\\config\\php\\php.ini",
            extension_dir: "C:\\LocalDev\\runtimes\\php\\php-8.4.29-nts\\ext",
            enabled_extensions: ["openssl"],
            available_extension_dlls: ["php_openssl.dll"],
            is_managed: true,
            runtime_id: "php-8.4.29-nts",
            source_label: "managed",
          },
          validation: {
            is_valid: true,
            meets_target_version: true,
            is_nts: true,
            is_x64: true,
            vc_runtime_ok: true,
            has_php_cgi: true,
            extensions_dir_exists: true,
            laravel_extensions: [],
            warnings: [],
            errors: [],
          },
        },
      ],
      external: [],
      active_selection: {
        runtime_id: "php-8.4.29-nts",
        php_exe: "C:\\LocalDev\\runtimes\\php\\php-8.4.29-nts\\php.exe",
        php_cgi_exe: "C:\\LocalDev\\runtimes\\php\\php-8.4.29-nts\\php-cgi.exe",
        php_ini: "C:\\LocalDev\\config\\php\\php.ini",
        version: "8.4.29",
        is_nts: true,
        arch: "x64",
        verified: true,
        verified_banner: "PHP 8.4.29 (cli)",
      },
    };

    render(
      <PhpManagerSection
        overview={overview}
        caBundle={{
          path: "C:\\LocalDev\\runtimes\\ca\\cacert.pem",
          exists: true,
          size_bytes: 200000,
          certificate_count: 113,
          sha256: "abcdef1234567890",
        }}
        busy={false}
        onSetActive={vi.fn()}
        onToggleExtension={vi.fn()}
        onApplyPreset={onApplyPreset}
        onImportCaBundle={vi.fn()}
      />,
    );

    expect(screen.getByText("CA Bundle Ready · 113 certs")).toBeInTheDocument();
    expect(screen.queryByPlaceholderText("C:\\path\\to\\cacert.pem")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Replace / Advanced" }));
    expect(screen.getByPlaceholderText("C:\\path\\to\\cacert.pem")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "High Upload (64M/128M)" }));
    expect(onApplyPreset).toHaveBeenCalledWith(
      "php-8.4.29-nts",
      expect.objectContaining({ id: "high_upload" }),
    );
  });

  it("ProjectTerminalPanel uses sequence cursors to preserve repeated identical log lines", async () => {
    const win = window as Window & {
      __TAURI_INTERNALS__?: {
        invoke: (cmd: string) => Promise<unknown>;
      };
    };
    const orig = win.__TAURI_INTERNALS__;
    try {
      win.__TAURI_INTERNALS__ = {
        invoke: vi.fn().mockResolvedValue({
          project_id: "proj-seq",
          running: true,
          lines: ["GET /ping 200 OK", "GET /ping 200 OK"],
          entries: [
            { seq: 1, stream: "stdout", text: "GET /ping 200 OK" },
            { seq: 2, stream: "stdout", text: "GET /ping 200 OK" },
          ],
          last_seq: 2,
        }),
      };

      render(
        <ProjectTerminalPanel
          projectId="proj-seq"
          projectName="starter-blog"
          serverRunning
          onRunArtisan={vi.fn()}
          onOpenExternalPowerShell={vi.fn()}
        />,
      );

      await waitFor(() => {
        expect(screen.getAllByText("GET /ping 200 OK")).toHaveLength(2);
      });
    } finally {
      if (orig === undefined) delete win.__TAURI_INTERNALS__;
      else win.__TAURI_INTERNALS__ = orig;
    }
  });
});
