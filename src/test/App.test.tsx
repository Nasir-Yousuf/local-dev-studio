import { fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";
import App from "../App";
import { ConfirmDialog } from "../components/ConfirmDialog";
import {
  ProcessDiagnosticsPanel,
  ProcessStateBadge,
} from "../features/processes/ProcessDiagnosticsPanel";
import type { ProcessDiagnostics, ProcessState } from "../types/ipc";

describe("LocalDev Studio Shell & Diagnostics", () => {
  it("renders navigation and preview notice without Tauri bridge", () => {
    render(<App />);
    expect(screen.getByText("LocalDev Studio")).toBeInTheDocument();
    expect(screen.getByText("System Doctor")).toBeInTheDocument();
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
});
