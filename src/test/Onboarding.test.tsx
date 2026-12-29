import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import {
  HelperStatusBadge,
  OnboardingWizard,
} from "../features/onboarding/OnboardingWizard";
import type { DataRootInspection, OnboardingStatus } from "../types/ipc";

function makeInspection(overrides: Partial<DataRootInspection> = {}): DataRootInspection {
  return {
    path: "C:\\LocalDev",
    exists: false,
    is_directory: false,
    has_marker: false,
    marker: null,
    marker_error: null,
    has_existing_layout: false,
    detected_subdirs: [],
    warnings: {
      has_spaces: false,
      exceeds_recommended_length: false,
      in_program_files: false,
    },
    valid: true,
    validation_error: null,
    ...overrides,
  };
}

function makeStatus(overrides: Partial<OnboardingStatus> = {}): OnboardingStatus {
  return {
    app_version: "0.1.0",
    needs_onboarding: true,
    has_saved_settings: false,
    onboarding_completed: false,
    data_root: "C:\\LocalDev",
    metadata_dir: "C:\\Users\\Dev\\AppData\\Local\\LocalDevStudio",
    data_root_missing: false,
    data_root_inspection: makeInspection(),
    existing_root_detected: false,
    helper: {
      state: "ready",
      path: "C:\\Users\\Dev\\AppData\\Local\\LocalDev Studio\\localdev-helper.exe",
      expected_version: "0.1.0",
      detected_version: "0.1.0",
      message: "localdev-helper.exe 0.1.0 matches LocalDev Studio 0.1.0.",
    },
    prerequisites: [
      {
        id: "webview2",
        label: "Microsoft Edge WebView2 Runtime",
        state: "ready",
        detected_version: "130.0.0",
        detail: "WebView2 Runtime is installed.",
      },
      {
        id: "vc_redist_x64",
        label: "Visual C++ Redistributable (x64)",
        state: "warning",
        detected_version: "14.36",
        detail: "Older VC++ 14.x runtime detected.",
        official_url: "https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist",
      },
    ],
    port_conflicts: [
      {
        service: "apache",
        configured_port: 80,
        in_use: false,
        owners: [],
      },
      {
        service: "mysql",
        configured_port: 3306,
        in_use: true,
        owners: [],
        suggested_port: 3307,
      },
    ],
    runtimes: [
      {
        kind: "php",
        label: "PHP (NTS x64)",
        required_for: "CLI, Artisan, Composer & Apache FastCGI",
        optional: true,
        state: "not_installed",
        managed_count: 0,
        incomplete_count: 0,
        external_count: 1,
        active_label: null,
        detail: "No managed runtime imported yet. 1 external install(s) detected read-only.",
        remediation: "Open Runtimes to import an official PHP NTS x64 ZIP.",
      },
      {
        kind: "mysql",
        label: "MySQL 8.4 LTS",
        required_for: "Local database server",
        optional: true,
        state: "incomplete",
        managed_count: 1,
        incomplete_count: 1,
        external_count: 0,
        active_label: null,
        detail: "1 managed installation(s) are incomplete, interrupted, or failed validation.",
        remediation: "Open Runtimes to run Recovery.",
      },
    ],
    ca_bundle: {
      state: "not_installed",
      certificate_count: 0,
      detail: "No managed CA bundle imported yet.",
    },
    detected_archives_count: 2,
    setup_warnings: [],
    ...overrides,
  };
}

describe("First-Launch Onboarding Wizard", () => {
  it("renders HelperStatusBadge for all helper verification states", () => {
    const { rerender } = render(
      <HelperStatusBadge
        status={{
          state: "ready",
          path: null,
          expected_version: "0.1.0",
          detected_version: "0.1.0",
          message: "ok",
        }}
      />,
    );
    expect(screen.getByText("Ready (0.1.0)")).toBeInTheDocument();

    rerender(
      <HelperStatusBadge
        status={{
          state: "incompatible_version",
          path: null,
          expected_version: "0.1.0",
          detected_version: "0.0.9",
          message: "mismatch",
        }}
      />,
    );
    expect(screen.getByText("Version mismatch")).toBeInTheDocument();

    rerender(
      <HelperStatusBadge
        status={{
          state: "invalid_binary",
          path: null,
          expected_version: "0.1.0",
          detected_version: null,
          message: "invalid",
        }}
      />,
    );
    expect(screen.getByText("Invalid binary")).toBeInTheDocument();

    rerender(
      <HelperStatusBadge
        status={{
          state: "missing",
          path: null,
          expected_version: "0.1.0",
          detected_version: null,
          message: "missing",
        }}
      />,
    );
    expect(screen.getByText("Missing")).toBeInTheDocument();
  });

  it("walks through all 4 onboarding steps and completes initialization with optional runtimes missing", async () => {
    const onComplete = vi.fn().mockResolvedValue(undefined);
    render(
      <OnboardingWizard
        open
        status={makeStatus()}
        busy={false}
        error={null}
        canClose={false}
        onInspectPath={vi.fn().mockResolvedValue(makeInspection())}
        onPickFolder={vi.fn().mockResolvedValue(null)}
        onOpenOfficialUrl={vi.fn()}
        onComplete={onComplete}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("Welcome to LocalDev Studio Setup")).toBeInTheDocument();
    expect(screen.getByText("Ready (0.1.0)")).toBeInTheDocument();
    expect(screen.getByText(/suggested|switch to :3307/i)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByLabelText("Data Root Directory")).toHaveValue("C:\\LocalDev");

    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByText("Incomplete")).toBeInTheDocument();
    expect(screen.getByText(/Detected 2 downloaded archive/i)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Initialize & Open Studio" }));

    await waitFor(() => {
      expect(onComplete).toHaveBeenCalledWith("C:\\LocalDev", false);
    });
  });

  it("detects existing .localdev-root.json marker and passes useExisting=true", async () => {
    const onComplete = vi.fn().mockResolvedValue(undefined);
    const existingInspection = makeInspection({
      path: "D:\\MyLocalDev",
      exists: true,
      is_directory: true,
      has_marker: true,
      marker: {
        schema: 1,
        root_id: "12345678-abcd-ef01-2345-678901234567",
        created_at: "2026-12-29T00:00:00Z",
        app_version: "0.1.0",
      },
      has_existing_layout: true,
      detected_subdirs: ["runtimes", "projects"],
    });

    render(
      <OnboardingWizard
        open
        initialStep={2}
        status={makeStatus()}
        busy={false}
        error={null}
        canClose
        onInspectPath={vi.fn().mockResolvedValue(existingInspection)}
        onPickFolder={vi.fn().mockResolvedValue("D:\\MyLocalDev")}
        onOpenOfficialUrl={vi.fn()}
        onComplete={onComplete}
        onClose={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /Browse/i }));
    await waitFor(() => {
      expect(screen.getByText("Existing LocalDev Data Root Detected")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: /Use Existing Data Root & Open Studio/i }));

    await waitFor(() => {
      expect(onComplete).toHaveBeenCalledWith("D:\\MyLocalDev", true);
    });
  });

  it("blocks progression when .localdev-root.json marker is corrupt", () => {
    const corruptInspection = makeInspection({
      exists: true,
      is_directory: true,
      has_marker: true,
      marker_error: "Corrupt .localdev-root.json: expected value",
    });

    render(
      <OnboardingWizard
        open
        initialStep={2}
        status={makeStatus({ data_root_inspection: corruptInspection })}
        busy={false}
        error={null}
        canClose
        onInspectPath={vi.fn().mockResolvedValue(corruptInspection)}
        onPickFolder={vi.fn().mockResolvedValue(null)}
        onOpenOfficialUrl={vi.fn()}
        onComplete={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText(/Marker error:/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
  });
});
