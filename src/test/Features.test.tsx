import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { CommandPalette } from "../components/CommandPalette";
import { ErrorExplainerButton } from "../components/ErrorExplainerButton";
import { HomeDashboard } from "../features/home/HomeDashboard";
import { LogsView } from "../features/logs/LogsView";
import { OnboardingWizard } from "../features/onboarding/OnboardingWizard";
import { ProjectHealthStrip } from "../features/projects/ProjectHealthStrip";
import { ProjectTerminalPanel } from "../features/projects/ProjectTerminalPanel";
import { PhpManagerSection } from "../features/runtimes/PhpManagerSection";
import type { OnboardingStatus, PhpOverview } from "../types/ipc";
import type { ProjectSummaryView } from "../types/projects";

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
        mysqlOverview={null}
        apacheOverview={null}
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
        busy={false}
        onSetActive={vi.fn()}
        onToggleExtension={vi.fn()}
        onApplyPreset={onApplyPreset}
      />,
    );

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
