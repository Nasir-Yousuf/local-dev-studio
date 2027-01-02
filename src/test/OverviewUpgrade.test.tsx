import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import App from "../App";
import { HomeDashboard } from "../features/home/HomeDashboard";
import { SettingsView } from "../features/settings/SettingsView";
import type {
  ApacheOverview,
  MysqlInstanceSummary,
  MysqlOverview,
} from "../types/ipc";
import type { ProjectSummaryView } from "../types/projects";

function mkProject(id: string, name: string, updatedAt: string): ProjectSummaryView {
  return {
    id,
    name,
    root_path: `C:\\LocalDev\\projects\\${name}`,
    project_type: "laravel",
    laravel_version: "12.0.0",
    php_requirement: "^8.2",
    php_runtime_id: "php-8.4.29-nts",
    composer_runtime_id: "composer-2.11.4",
    domain: `${name}.test`,
    effective_url: `http://${name}.test/`,
    vhost_id: `vh-${id}`,
    vhost_enabled: false,
    domain_state: null,
    domain_detail: null,
    mysql_instance_id: "default",
    db_name: `laravel_${name}`,
    db_user: `${name}_u`,
    has_db_credential: true,
    health_status: "healthy",
    last_health_check_at: null,
    last_error: null,
    created_at: "2026-12-30T00:00:00Z",
    updated_at: updatedAt,
  };
}

function mkMysqlOverview(initialized = true): MysqlOverview {
  const inst: MysqlInstanceSummary = {
    id: "default",
    runtime_id: "mysql-8.4.13.1",
    version: "8.4.13.1",
    data_dir: "C:\\LocalDev\\data\\mysql\\default",
    config_path: "C:\\LocalDev\\config\\mysql\\default\\my.ini",
    error_log_path: "C:\\LocalDev\\logs\\mysql\\default\\error.log",
    bind_address: "127.0.0.1",
    port: 3307,
    initialized,
    initialization_interrupted: false,
    has_root_credential: true,
    state: "Stopped",
    pid: null,
    db_healthy: false,
    last_health_message: null,
    process: null,
  };
  return {
    managed: [
      {
        id: "mysql-8.4.13.1",
        state: "Installed",
        info: {
          engine: "my_sql",
          base_dir: "C:\\LocalDev\\runtimes\\mysql\\mysql-8.4.13.1",
          mysqld_exe: "C:\\LocalDev\\runtimes\\mysql\\mysql-8.4.13.1\\bin\\mysqld.exe",
          mysql_exe: null,
          mysqladmin_exe: null,
          mysqldump_exe: null,
          version: { raw: "8.4.13.1", major: 8, minor: 4, patch: 13, series: "8.4", is_lts: true },
          arch: "x64",
          banner: "mysqld 8.4.13.1",
          has_errmsg_sys: true,
          is_managed: true,
          runtime_id: "mysql-8.4.13.1",
          source_label: "managed",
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
        verification_status: "verified",
      },
    ],
    external: [],
    instances: [inst],
    active_runtime_id: "mysql-8.4.13.1",
    active_instance_id: "default",
  };
}

function mkEmptyApache(): ApacheOverview {
  return {
    managed: [],
    external: [],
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
}

describe("Overview Upgrade, Auto-Port Hints, 1-Click phpMyAdmin & Brand Attribution", () => {
  afterEach(() => {
    localStorage.clear();
  });

  it("removes duplicate + New Laravel Project link on Overview (keeps only header + New Project)", () => {
    render(<App />);
    expect(screen.queryByRole("button", { name: /New Laravel Project/i })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New Project" })).toBeInTheDocument();
  });

  it("shows top 3 projects with Show more/fewer toggle, keeps selected active project visible, and displays auto-port hints", () => {
    const onSelectProject = vi.fn();
    const onViewAllProjects = vi.fn();
    const projects = [
      mkProject("p1", "alpha", "2026-12-31T05:00:00Z"),
      mkProject("p2", "beta", "2026-12-31T04:00:00Z"),
      mkProject("p3", "gamma", "2026-12-31T03:00:00Z"),
      mkProject("p4", "delta", "2026-12-31T02:00:00Z"),
      mkProject("p5", "epsilon", "2026-12-31T01:00:00Z"),
    ];

    render(
      <HomeDashboard
        bridgeAvailable
        doctor={null}
        onboardingStatus={null}
        phpOverview={null}
        composerOverview={null}
        mysqlOverview={mkMysqlOverview(true)}
        apacheOverview={mkEmptyApache()}
        nginxInstallations={[
          {
            id: "nginx-1.30.9",
            version: "1.30.9",
            install_dir: "C:\\LocalDev\\runtimes\\nginx\\nginx-1.30.9",
            source: "managed",
            is_default: true,
            info: {
              runtime_id: "nginx-1.30.9",
              install_dir: "C:\\LocalDev\\runtimes\\nginx\\nginx-1.30.9",
              nginx_exe: "C:\\LocalDev\\runtimes\\nginx\\nginx-1.30.9\\nginx.exe",
              conf_dir: "C:\\LocalDev\\runtimes\\nginx\\nginx-1.30.9\\conf",
              version: "1.30.9",
              valid: true,
              issues: [],
            },
          },
        ]}
        stackStatus={{
          mysql_instance_id: "default",
          mysql_port: 3307,
          mysql_auto_port_from: 3306,
          mysql_state: "Stopped",
          mysql_pid: null,
          apache_port: 8080,
          apache_auto_port_from: 80,
          apache_state: "NotStarted",
          apache_pid: null,
          nginx_port: 8080,
          nginx_auto_port_from: 80,
          nginx_state: "Running",
          nginx_pid: 4242,
          any_running: true,
          active_services: ["Nginx Web Server"],
          recovery_outcomes: [],
        }}
        mailCatcherStatus={{
          running: true,
          bind_address: "127.0.0.1",
          port: 1026,
          auto_shifted_from: 1025,
          message_count: 2,
          max_messages: 100,
          env_snippet: "MAIL_PORT=1026",
        }}
        logs={null}
        projects={projects}
        projectServers={{}}
        selectedProjectId="p5"
        onSelectProject={onSelectProject}
        onViewAllProjects={onViewAllProjects}
        busy={false}
        onCreateProject={vi.fn()}
        onOpenProjectDetail={vi.fn()}
        onOpenProjectUrl={vi.fn()}
        onOpenProjectTerminal={vi.fn()}
        onStartProjectServer={vi.fn()}
        onOpenRuntimesTab={vi.fn()}
        onOpenDatabases={vi.fn()}
        onToggleApache={vi.fn()}
        onToggleNginx={vi.fn()}
        onReloadNginx={vi.fn()}
        onToggleMysql={vi.fn()}
        onToggleMailCatcher={vi.fn()}
      />,
    );

    // Selected active project (p5 'epsilon') is elevated to the top 3 even when collapsed.
    expect(screen.getByRole("button", { name: "epsilon" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "alpha" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "beta" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "gamma" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "delta" })).not.toBeInTheDocument();

    expect(
      screen.getByRole("radio", { name: "Select epsilon as active project" }),
    ).toHaveAttribute("aria-checked", "true");

    // Auto-port subtle hints and tooltips (Nginx + MySQL + Mail Catcher)
    const autoBadges = screen.getAllByText("(auto)");
    expect(autoBadges).toHaveLength(3);
    expect(screen.getByRole("button", { name: "Reload" })).toBeInTheDocument();
    expect(
      screen.getByTitle(
        "Port 3306 is used by another app, so LocalDev Studio chose 3307 automatically.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByTitle(
        "Port 1025 is used by another app, so LocalDev Studio chose 1026 automatically.",
      ),
    ).toBeInTheDocument();

    // Expand all 5 projects
    fireEvent.click(screen.getByRole("button", { name: /Show 2 more projects/i }));
    expect(screen.getByText("gamma")).toBeInTheDocument();
    expect(screen.getByText("delta")).toBeInTheDocument();

    // Select another active project via radio button
    fireEvent.click(screen.getByRole("radio", { name: "Select gamma as active project" }));
    expect(onSelectProject).toHaveBeenCalledWith("p3");

    // Collapse back down
    fireEvent.click(screen.getByRole("button", { name: /Show fewer/i }));
    expect(screen.queryByText("gamma")).not.toBeInTheDocument();

    // All Projects link
    fireEvent.click(screen.getByRole("button", { name: "All Projects →" }));
    expect(onViewAllProjects).toHaveBeenCalledTimes(1);

    // Optional Apache is hidden when uninstalled; bundled Nginx + MySQL + Mail Catcher have live toggle switches
    expect(screen.queryByRole("button", { name: "Install Apache →" })).not.toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Toggle Nginx Web Server" })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Toggle MySQL 8.4 LTS" })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Toggle Mail Catcher" })).toBeInTheDocument();
  });

  it("1-click Database auto-starts MySQL + phpMyAdmin, shows Copy root password toast, and targets active project for Terminal/Root", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });

    const invokeCalls: { cmd: string; args?: Record<string, unknown> }[] = [];
    const secretCanary = "SuperSecret_CSPRNG_Test_Pw!";
    const win = window as Window & {
      __TAURI_INTERNALS__?: {
        invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
        transformCallback?: (cb: unknown) => number;
      };
      __TAURI_EVENT_PLUGIN_INTERNALS__?: {
        unregisterListener: (event: string, eventId: number) => void;
      };
    };
    const orig = win.__TAURI_INTERNALS__;
    const origEvent = (win as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;

    const projects = [
      mkProject("proj-old", "legacy-app", "2026-12-20T00:00:00Z"),
      mkProject("proj-new", "fresh-app", "2026-12-31T06:00:00Z"),
    ];
    localStorage.setItem("localdev.selectedOverviewProjectId", "proj-old");

    (win as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ =
      {
        unregisterListener: () => {},
      };
    win.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
        invokeCalls.push({ cmd, args });
        switch (cmd) {
          case "settings_get":
            return {
              data_root: "C:\\LocalDev",
              bind_address: "127.0.0.1",
              apache_port: 80,
              mysql_port: 3307,
              mysql_auto_port_from: 3306,
              graceful_mysql_timeout_secs: 60,
              auto_start_apache: false,
              auto_start_mysql: false,
              theme: "light",
              default_php_runtime_id: "php-8.4.29-nts",
              default_composer_runtime_id: "composer-2.11.4",
              default_mysql_runtime_id: "mysql-8.4.13.1",
              active_mysql_instance_id: "default",
              onboarding_completed: true,
            };
          case "stack_get_status":
            return {
              mysql_instance_id: "default",
              mysql_port: 3307,
              mysql_auto_port_from: 3306,
              mysql_state: "Stopped",
              mysql_pid: null,
              apache_port: 80,
              apache_state: "NotStarted",
              apache_pid: null,
              any_running: false,
              active_services: [],
              recovery_outcomes: [],
            };
          case "mysql_list_installations":
            return mkMysqlOverview(true);
          case "apache_list_installations":
            return mkEmptyApache();
          case "php_list_installations":
            return { managed: [], external: [], active_selection: null };
          case "composer_list_installations":
            return { managed: [], external: [], active_composer_id: null, active_php: null, config_path: "" };
          case "project_list":
            return projects;
          case "project_list_servers":
            return [];
          case "phpmyadmin_get_status":
          case "phpmyadmin_open_in_chrome":
            return {
              installed: true,
              version: "5.2.3",
              install_dir: "C:\\LocalDev\\tools\\phpmyadmin",
              running: cmd === "phpmyadmin_open_in_chrome",
              port: cmd === "phpmyadmin_open_in_chrome" ? 8088 : null,
              url: cmd === "phpmyadmin_open_in_chrome" ? "http://127.0.0.1:8088/" : null,
              mysql_port: 3307,
              chrome_detected: true,
              chrome_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
              last_error: null,
            };
          case "mail_catcher_status":
            return {
              running: false,
              bind_address: "127.0.0.1",
              port: 1025,
              message_count: 0,
              max_messages: 100,
              env_snippet: "MAIL_PORT=1025",
            };
          case "system_get_doctor":
            return {
              data_root: "C:\\LocalDev",
              metadata_dir: "C:\\Meta",
              app_logs_dir: "C:\\Logs",
              path_warnings: { has_spaces: false, exceeds_recommended_length: false, in_program_files: false },
              prerequisites: [],
              port_conflicts: [],
              is_loopback_bind: true,
            };
          case "onboarding_get_status":
            return {
              app_version: "0.1.0",
              needs_onboarding: false,
              has_saved_settings: true,
              onboarding_completed: true,
              data_root: "C:\\LocalDev",
              metadata_dir: "C:\\Meta",
              data_root_missing: false,
              data_root_inspection: {
                path: "C:\\LocalDev",
                exists: true,
                is_directory: true,
                has_marker: true,
                marker: null,
                marker_error: null,
                has_existing_layout: true,
                detected_subdirs: [],
                warnings: { has_spaces: false, exceeds_recommended_length: false, in_program_files: false },
                valid: true,
                validation_error: null,
              },
              existing_root_detected: true,
              helper: { state: "ready", path: null, expected_version: "0.1.0", detected_version: "0.1.0", message: "ok" },
              prerequisites: [],
              port_conflicts: [],
              runtimes: [],
              ca_bundle: { state: "ready", certificate_count: 100, detail: "ok" },
              detected_archives_count: 0,
              setup_warnings: [],
            };
          case "logs_read_app_tail":
            return { file_path: null, lines: [], truncated: false };
          case "editor_list_installed":
            return [];
          case "mysql_start":
            return { id: "mysql-default", state: "Healthy" };
          case "mysql_get_root_password":
            return secretCanary;
          default:
            return null;
        }
      }),
    };

    try {
      const { unmount } = render(<App />);
      await waitFor(() => {
        expect(screen.getByRole("button", { name: "legacy-app" })).toBeInTheDocument();
      });

      // Dock Terminal & Root buttons target persisted active project 'proj-old'
      fireEvent.click(screen.getByRole("button", { name: /^Root$/i }));
      await waitFor(() => {
        expect(invokeCalls).toContainEqual({
          cmd: "system_open_projects_root",
          args: { projectId: "proj-old" },
        });
      });

      const toolbar = screen.getByRole("toolbar", { name: "Quick stack actions" });
      const dockTerminal = Array.from(toolbar.querySelectorAll("button")).find((b) =>
        b.textContent?.includes("Terminal"),
      )!;
      fireEvent.click(dockTerminal);
      await waitFor(() => {
        expect(invokeCalls).toContainEqual({
          cmd: "system_open_terminal",
          args: { projectId: "proj-old" },
        });
      });

      // Switch active project to 'fresh-app' and confirm Terminal targets 'proj-new'
      fireEvent.click(screen.getByRole("radio", { name: "Select fresh-app as active project" }));
      expect(localStorage.getItem("localdev.selectedOverviewProjectId")).toBe("proj-new");
      fireEvent.click(dockTerminal);
      await waitFor(() => {
        expect(invokeCalls).toContainEqual({
          cmd: "system_open_terminal",
          args: { projectId: "proj-new" },
        });
      });

      // 1-click Database -> starts MySQL -> opens phpMyAdmin -> shows toast with Copy root password
      fireEvent.click(screen.getByRole("button", { name: /^Database$/i }));
      await waitFor(() => {
        expect(screen.getByText("Opened phpMyAdmin (user: root)")).toBeInTheDocument();
      });
      expect(invokeCalls.some((c) => c.cmd === "mysql_start")).toBe(true);
      expect(invokeCalls.some((c) => c.cmd === "phpmyadmin_open_in_chrome")).toBe(true);
      // Secret MUST NEVER appear in rendered DOM text!
      expect(document.body.textContent ?? "").not.toContain(secretCanary);

      // Click Copy root password -> fetches from Credential Manager IPC & writes clipboard
      fireEvent.click(screen.getByRole("button", { name: "Copy root password" }));
      await waitFor(() => {
        expect(writeText).toHaveBeenCalledWith(secretCanary);
      });
      expect(invokeCalls).toContainEqual({
        cmd: "mysql_get_root_password",
        args: { instanceId: "default" },
      });
      expect(document.body.textContent ?? "").not.toContain(secretCanary);
      unmount();
    } finally {
      if (orig === undefined) delete win.__TAURI_INTERNALS__;
      else win.__TAURI_INTERNALS__ = orig;
      const evtHost = win as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown };
      if (origEvent === undefined) delete evtHost.__TAURI_EVENT_PLUGIN_INTERNALS__;
      else evtHost.__TAURI_EVENT_PLUGIN_INTERNALS__ = origEvent;
    }
  });

  it("SettingsView About section renders cleanly with zero broken images when optional NIYD logo is absent", () => {
    const { container } = render(
      <SettingsView
        themeMode="light"
        onChangeTheme={vi.fn()}
        userName="Dev"
        onChangeUserName={vi.fn()}
        draftSettings={null}
        onChangeDraft={vi.fn()}
        onSaveSettings={vi.fn()}
      />,
    );
    expect(screen.getByLabelText("About LocalDev Studio")).toBeInTheDocument();
    expect(screen.getByText(/National Institute of Youth Development/i)).toBeInTheDocument();
    expect(container.querySelectorAll("img")).toHaveLength(0);
  });
});
