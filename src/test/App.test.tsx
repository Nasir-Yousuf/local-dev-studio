import { fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";
import App from "../App";
import { ConfirmDialog } from "../components/ConfirmDialog";
import {
  ProcessDiagnosticsPanel,
  ProcessStateBadge,
} from "../features/processes/ProcessDiagnosticsPanel";
import { ComposerManagerSection } from "../features/runtimes/ComposerManagerSection";
import { PhpManagerSection } from "../features/runtimes/PhpManagerSection";
import { RuntimeManagerPanel } from "../features/runtimes/RuntimeManagerPanel";
import type {
  ComposerOverview,
  PhpOverview,
  ProcessDiagnostics,
  ProcessState,
  RuntimeMetadata,
} from "../types/ipc";

describe("LocalDev Studio Shell & Diagnostics", () => {
  it("renders navigation and preview notice without Tauri bridge", () => {
    render(<App />);
    expect(screen.getByText("LocalDev Studio")).toBeInTheDocument();
    expect(screen.getByText("System Doctor")).toBeInTheDocument();
    expect(screen.getByText("Runtimes")).toBeInTheDocument();
    expect(screen.getByText("Processes")).toBeInTheDocument();
    expect(screen.getByText("App Logs")).toBeInTheDocument();
    expect(screen.getByText("Settings")).toBeInTheDocument();
    expect(
      screen.getByText(/without the Tauri native bridge/i),
    ).toBeInTheDocument();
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

    render(
      <PhpManagerSection
        overview={overview}
        busy={false}
        onSetActive={vi.fn()}
        onToggleExtension={vi.fn()}
      />,
    );
    expect(screen.getByText("PHP 8.2.12")).toBeInTheDocument();
    expect(screen.getByText("TS")).toBeInTheDocument();
    expect(screen.getByText(/Read-only \(xampp\)/i)).toBeInTheDocument();
    expect(screen.getByText(/Windows PATH is never modified/i)).toBeInTheDocument();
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
});
