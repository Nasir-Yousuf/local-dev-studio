import { fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";
import { ProjectCreateWizard } from "../features/projects/ProjectCreateWizard";
import { ProjectDetailView } from "../features/projects/ProjectDetailView";
import { ProjectEnvEditor } from "../features/projects/ProjectEnvEditor";
import { ProjectImportModal } from "../features/projects/ProjectImportModal";
import { ProjectsPanel } from "../features/projects/ProjectsPanel";
import { TaskDrawer } from "../features/projects/TaskDrawer";
import type { TaskSnapshot } from "../types/ipc";
import type {
  ProjectDetailView as DetailData,
  ProjectDiscoveryReport,
  ProjectSummaryView,
} from "../types/projects";

const SAMPLE_PROJECT: ProjectSummaryView = {
  id: "proj-shop",
  name: "Shop App",
  root_path: "C:\\LocalDev\\projects\\shop-app",
  project_type: "laravel",
  laravel_version: "v12.4.1",
  php_requirement: "^8.2",
  php_runtime_id: "php-8.4-nts",
  composer_runtime_id: "composer-2.10",
  domain: "shop-app.test",
  effective_url: "http://shop-app.test:8080/",
  vhost_id: "proj-proj-shop",
  vhost_enabled: true,
  domain_state: "VhostOnly",
  domain_detail: "VirtualHost ready",
  mysql_instance_id: "mysql-8.4",
  db_name: "laravel_shop",
  db_user: "shop_usr",
  has_db_credential: true,
  health_status: "healthy",
  last_health_check_at: "2026-12-29T00:00:00Z",
  last_error: null,
  created_at: "2026-12-29T00:00:00Z",
  updated_at: "2026-12-29T00:00:00Z",
};

const SAMPLE_DISCOVERY: ProjectDiscoveryReport = {
  root_path: "C:\\LocalDev\\projects\\shop-app",
  canonical_root_key: "c:\\localdev\\projects\\shop-app",
  suggested_name: "shop-app",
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
  laravel_installed_version: "v12.4.1",
  php_requirement: "^8.2",
  php_lock_requirement: "^8.2",
  required_extensions: ["intl"],
  composer_runtime_requirement: null,
  apache_document_root: "C:\\LocalDev\\projects\\shop-app\\public",
  apache_docroot_compatible: true,
  apache_docroot_note: "ready",
  database: {
    connection: "mysql",
    host: "127.0.0.1",
    port: "3307",
    database: "laravel_shop",
    username: "shop_usr",
    has_password: true,
    is_mysql_like: true,
  },
  health_status: "healthy",
  warnings: [],
  issues: [],
};

const SAMPLE_DETAIL: DetailData = {
  summary: SAMPLE_PROJECT,
  discovery: SAMPLE_DISCOVERY,
  compatibility: {
    overall: "compatible",
    php_runtime_id: "php-8.4-nts",
    php_version: "8.4.29",
    checks: [
      {
        id: "php_version",
        label: "PHP Version",
        status: "compatible",
        message: "PHP 8.4.29 satisfies ^8.2.",
        remediation: null,
      },
    ],
  },
  log_files: [{ name: "laravel.log", size_bytes: 2048, modified_at: null }],
};

describe("Laravel Project Manager UI (Phase 5 M5)", () => {
  it("renders dashboard with project metadata and supports search/filter", () => {
    const noop = vi.fn();
    render(
      <ProjectsPanel
        projects={[
          SAMPLE_PROJECT,
          { ...SAMPLE_PROJECT, id: "p2", name: "Broken Blog", health_status: "incomplete_install" },
        ]}
        tasks={[]}
        dataRoot="C:\\LocalDev"
        apachePort={8080}
        phpRuntimes={[{ id: "php-8.4-nts", version: "8.4.29", isNts: true }]}
        composerRuntimeIds={["composer-2.10"]}
        mysqlInstanceIds={["mysql-8.4"]}
        selectedDetail={null}
        importDiscovery={null}
        envView={null}
        envPreview={null}
        envLastApply={null}
        dbPreview={null}
        artisanResult={null}
        logTail={null}
        busy={false}
        onSelectProject={noop}
        onClearSelection={noop}
        onPickFolder={async () => null}
        onInspectImport={noop}
        onRegisterImport={noop}
        onCreateWizardSubmit={noop}
        onCheckHealth={noop}
        onOpenFolder={noop}
        onOpenTerminal={noop}
        onUpdateRuntimes={noop}
        onSyncVhost={noop}
        onToggleEnabled={noop}
        onPreviewDb={noop}
        onApplyDb={noop}
        onRunArtisan={noop}
        onPreviewKeyGenerate={noop}
        onLoadEnv={noop}
        onPreviewEnv={noop}
        onApplyEnv={noop}
        onClearEnvPreview={noop}
        onReadLog={noop}
        onUnregister={noop}
        onRefreshTasks={noop}
        onCancelTask={noop}
      />,
    );
    expect(screen.getAllByText("Shop App").length).toBeGreaterThanOrEqual(1);
    expect(screen.getAllByText("Broken Blog").length).toBeGreaterThanOrEqual(1);

    fireEvent.change(screen.getByLabelText("Filter by health"), { target: { value: "healthy" } });
    expect(screen.getAllByText("Shop App").length).toBeGreaterThanOrEqual(1);
    expect(screen.queryByText("Broken Blog")).not.toBeInTheDocument();
  });

  it("submits compact single-form create modal with SQLite default and zero confirmation checkbox", () => {
    const onSubmit = vi.fn();
    render(
      <ProjectCreateWizard
        open={true}
        dataRoot="C:\\LocalDev"
        apachePort={8080}
        phpRuntimes={[{ id: "php-8.4-nts", version: "8.4.29", isNts: true }]}
        composerRuntimeIds={["composer-2.10"]}
        mysqlInstanceIds={["mysql-8.4"]}
        busy={false}
        onSubmit={onSubmit}
        onClose={vi.fn()}
      />,
    );

    // Single PHP runtime shows quiet badge rather than dropdown
    expect(screen.getByText("PHP 8.4.29")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: /Confirm running Composer/i })).not.toBeInTheDocument();

    fireEvent.change(screen.getByPlaceholderText("Shop App"), { target: { value: "Billing App" } });
    expect(screen.getByText("billing-app.test")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Create Project" }));
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit.mock.calls[0][0].request.folder_name).toBe("billing-app");
    expect(onSubmit.mock.calls[0][0].domain).toBe("billing-app.test");
    expect(onSubmit.mock.calls[0][0].provisionDb).toBe(false);
  });

  it("renders live creation progress, ready actions, and error retry state inside modal", () => {
    const onOpenBrowser = vi.fn();
    const onOpenEditor = vi.fn();
    const onRetry = vi.fn();
    const onClose = vi.fn();

    const { rerender } = render(
      <ProjectCreateWizard
        open={true}
        dataRoot="C:\\LocalDev"
        apachePort={80}
        phpRuntimes={[{ id: "php-8.4-nts", version: "8.4.29", isNts: true }]}
        composerRuntimeIds={["composer-2.10"]}
        mysqlInstanceIds={["mysql-8.4"]}
        busy={true}
        phase="creating"
        creatingName="Billing App"
        progressSteps={[
          { step: 1, label: "Prepared PHP 8.4.29 & Composer", status: "done" },
          { step: 2, label: "Installing Laravel via Composer (30–60s)", status: "running", detail: "Downloading packages" },
          { step: 3, label: "Configuring SQLite & migrations", status: "pending" },
          { step: 4, label: "Starting local server & Nginx site", status: "pending" },
        ]}
        onSubmit={vi.fn()}
        onClose={onClose}
      />,
    );

    expect(screen.getByText("Creating Billing App…")).toBeInTheDocument();
    expect(screen.getByText("Prepared PHP 8.4.29 & Composer")).toBeInTheDocument();
    expect(screen.getByText("Downloading packages")).toBeInTheDocument();
    expect(screen.getByText("0:00")).toBeInTheDocument();

    rerender(
      <ProjectCreateWizard
        open={true}
        dataRoot="C:\\LocalDev"
        apachePort={80}
        phpRuntimes={[{ id: "php-8.4-nts", version: "8.4.29", isNts: true }]}
        composerRuntimeIds={["composer-2.10"]}
        mysqlInstanceIds={["mysql-8.4"]}
        busy={false}
        phase="ready"
        createdProject={{
          id: "billing-app-1",
          name: "Billing App",
          domain: "billing-app.test",
          url: "http://127.0.0.1:8000/",
        }}
        onOpenCreatedBrowser={onOpenBrowser}
        onOpenCreatedEditor={onOpenEditor}
        onSubmit={vi.fn()}
        onClose={onClose}
      />,
    );

    expect(screen.getByText("Project Ready!")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Open in Browser/i }));
    expect(onOpenBrowser).toHaveBeenCalledWith("http://127.0.0.1:8000/");
    fireEvent.click(screen.getByRole("button", { name: /Open in VS Code/i }));
    expect(onOpenEditor).toHaveBeenCalledWith("billing-app-1");

    rerender(
      <ProjectCreateWizard
        open={true}
        dataRoot="C:\\LocalDev"
        apachePort={80}
        phpRuntimes={[{ id: "php-8.4-nts", version: "8.4.29", isNts: true }]}
        composerRuntimeIds={["composer-2.10"]}
        mysqlInstanceIds={["mysql-8.4"]}
        busy={false}
        phase="error"
        createError="Composer timed out"
        onRetryCreate={onRetry}
        onSubmit={vi.fn()}
        onClose={onClose}
      />,
    );

    expect(screen.getByText("Composer timed out")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Try Again" }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("gates import registration on valid Laravel discovery", () => {
    const onRegister = vi.fn();
    const { rerender } = render(
      <ProjectImportModal
        open={true}
        phpRuntimeIds={["php-8.4-nts"]}
        composerRuntimeIds={[]}
        discovery={{ ...SAMPLE_DISCOVERY, is_laravel_project: false, issues: ["Missing artisan."] }}
        busy={false}
        onPickFolder={async () => null}
        onInspect={vi.fn()}
        onRegister={onRegister}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByRole("button", { name: /Register Project/i })).toBeDisabled();

    rerender(
      <ProjectImportModal
        open={true}
        phpRuntimeIds={["php-8.4-nts"]}
        composerRuntimeIds={[]}
        discovery={SAMPLE_DISCOVERY}
        busy={false}
        onPickFolder={async () => null}
        onInspect={vi.fn()}
        onRegister={onRegister}
        onClose={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /Register Project/i }));
    expect(onRegister).toHaveBeenCalledTimes(1);
  });

  it("requires explicit confirmation for db:seed and key:generate in ProjectDetailView", () => {
    const onRunArtisan = vi.fn();
    const noop = vi.fn();
    render(
      <ProjectDetailView
        detail={SAMPLE_DETAIL}
        phpRuntimeIds={["php-8.4-nts"]}
        composerRuntimeIds={["composer-2.10"]}
        mysqlInstanceIds={["mysql-8.4"]}
        envView={null}
        envPreview={null}
        envLastApply={null}
        dbPreview={null}
        artisanResult={null}
        logTail={null}
        busy={false}
        onBack={noop}
        onCheckHealth={noop}
        onOpenFolder={noop}
        onOpenTerminal={noop}
        onUpdateRuntimes={noop}
        onSyncVhost={noop}
        onToggleEnabled={noop}
        onPreviewDb={noop}
        onApplyDb={noop}
        onRunArtisan={onRunArtisan}
        onPreviewKeyGenerate={noop}
        onLoadEnv={noop}
        onPreviewEnv={noop}
        onApplyEnv={noop}
        onClearEnvPreview={noop}
        onReadLog={noop}
        onRequestUnregister={noop}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Logs & Runtime" }));
    const seedBtn = screen.getByRole("button", { name: "db:seed" });
    expect(seedBtn).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox", { name: /Confirm db:seed/i }));
    expect(seedBtn).toBeEnabled();
    fireEvent.click(seedBtn);
    expect(onRunArtisan).toHaveBeenCalledWith("proj-shop", { action: "db_seed", confirmed: true });
  });

  it("consumes autoOpenCreateKey via onAutoOpenHandled so reopening Projects does not re-open wizard", () => {
    const noop = vi.fn();
    const onAutoOpenHandled = vi.fn();
    render(
      <ProjectsPanel
        projects={[SAMPLE_PROJECT]}
        tasks={[]}
        dataRoot="C:\\LocalDev"
        apachePort={8080}
        phpRuntimes={[{ id: "php-8.4-nts", version: "8.4.29", isNts: true }]}
        composerRuntimeIds={["composer-2.10"]}
        mysqlInstanceIds={["mysql-8.4"]}
        selectedDetail={null}
        importDiscovery={null}
        envView={null}
        envPreview={null}
        envLastApply={null}
        dbPreview={null}
        artisanResult={null}
        logTail={null}
        autoOpenCreateKey={1}
        onAutoOpenHandled={onAutoOpenHandled}
        busy={false}
        onSelectProject={noop}
        onClearSelection={noop}
        onPickFolder={async () => null}
        onInspectImport={noop}
        onRegisterImport={noop}
        onCreateWizardSubmit={noop}
        onCheckHealth={noop}
        onOpenFolder={noop}
        onOpenTerminal={noop}
        onUpdateRuntimes={noop}
        onSyncVhost={noop}
        onToggleEnabled={noop}
        onPreviewDb={noop}
        onApplyDb={noop}
        onRunArtisan={noop}
        onPreviewKeyGenerate={noop}
        onLoadEnv={noop}
        onPreviewEnv={noop}
        onApplyEnv={noop}
        onClearEnvPreview={noop}
        onReadLog={noop}
        onUnregister={noop}
        onRefreshTasks={noop}
        onCancelTask={noop}
      />,
    );
    expect(onAutoOpenHandled).toHaveBeenCalledTimes(1);
    expect(screen.getByPlaceholderText("Filter projects...")).toBeInTheDocument();
  });

  it("masks .env secrets by default and requires confirmation before applying diff", () => {
    const onApply = vi.fn();
    render(
      <ProjectEnvEditor
        envView={{
          file_path: "C:\\LocalDev\\projects\\shop-app\\.env",
          sha256: "abc",
          line_ending: "CRLF",
          entries: [
            {
              key: "DB_PASSWORD",
              value: "[MASKED]",
              is_secret: true,
              masked: true,
              line_number: 1,
              quoted: "'",
            },
          ],
        }}
        preview={{
          file_path: "C:\\LocalDev\\projects\\shop-app\\.env",
          current_sha256: "abc",
          has_changes: true,
          changes: [
            {
              kind: "modify",
              key: "DB_PASSWORD",
              before: "[MASKED]",
              after: "[MASKED]",
              is_secret: true,
            },
          ],
        }}
        lastApply={null}
        busy={false}
        onReload={vi.fn()}
        onPreview={vi.fn()}
        onApply={onApply}
        onClearPreview={vi.fn()}
      />,
    );
    const pwInput = screen.getByLabelText("Value for DB_PASSWORD") as HTMLInputElement;
    expect(pwInput.type).toBe("password");
    const applyBtn = screen.getByRole("button", { name: "Apply .env Changes" });
    expect(applyBtn).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed these changes/i }));
    expect(applyBtn).toBeEnabled();
    fireEvent.click(applyBtn);
    expect(onApply).toHaveBeenCalledWith("abc", [], true);
  });

  it("shows live task progress, errors, and invokes cancellation callback", () => {
    const onCancel = vi.fn();
    const tasks: TaskSnapshot[] = [
      {
        id: "proj-create-1",
        kind: "project-create",
        project_id: null,
        status: "running",
        summary: "Create Laravel project 'Shop'",
        progress: 45,
        progress_message: "Downloading packages",
        log_path: null,
        error_message: null,
        started_at: "2026-12-29T00:00:00Z",
        finished_at: null,
        cancellable: true,
      },
      {
        id: "artisan-2",
        kind: "artisan",
        project_id: "proj-shop",
        status: "failed",
        summary: "Artisan migrate:status",
        progress: null,
        progress_message: null,
        log_path: null,
        error_message: "Connection refused",
        started_at: "2026-12-29T00:00:00Z",
        finished_at: "2026-12-29T00:00:05Z",
        cancellable: false,
      },
    ];
    render(<TaskDrawer tasks={tasks} busy={false} onRefresh={vi.fn()} onCancel={onCancel} />);
    expect(screen.getByText("Downloading packages")).toBeInTheDocument();
    expect(screen.getByText("Connection refused")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancel Task" }));
    expect(onCancel).toHaveBeenCalledWith("proj-create-1");
  });
});
