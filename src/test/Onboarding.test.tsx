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
        id: "data_root_writable",
        label: "Data Root Write Access",
        state: "ready",
        detected_version: null,
        detail: "C:\\LocalDev is writable by the current user.",
      },
    ],
    port_conflicts: [
      {
        service: "nginx",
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
    runtimes: [],
    ca_bundle: {
      state: "ready",
      certificate_count: 113,
      detail: "ok",
    },
    detected_archives_count: 0,
    setup_warnings: [],
    ...overrides,
  };
}

describe("2-Step Minimal Onboarding Wizard", () => {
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

  it("shows calm 2-step flow with collapsed checks when ready and runs setup on Step 2", async () => {
    const onComplete = vi.fn().mockResolvedValue(undefined);
    const onClose = vi.fn();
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
        onClose={onClose}
      />,
    );

    expect(screen.getByText("Welcome to LocalDev Studio")).toBeInTheDocument();
    expect(screen.getByText("Writable")).toBeInTheDocument();
    expect(screen.getByText("System checks (All Ready)")).toBeInTheDocument();
    expect(screen.getByLabelText("Workspace Directory")).toHaveValue("C:\\LocalDev");

    // Collapsed by default when all checks pass
    expect(screen.queryByText("Elevated Helper")).not.toBeInTheDocument();

    // Expanding shows port details
    fireEvent.click(screen.getByRole("button", { name: /System checks \(All Ready\)/i }));
    expect(screen.getByText("Elevated Helper")).toBeInTheDocument();
    expect(screen.getByText(/auto :3307/i)).toBeInTheDocument();

    // Clicking Set Up Workspace transitions to Step 2 and runs onComplete immediately
    fireEvent.click(screen.getByRole("button", { name: /Set Up Workspace/i }));
    await waitFor(() => {
      expect(onComplete).toHaveBeenCalledWith("C:\\LocalDev", false);
    });

    expect(screen.getByText("PHP 8.4")).toBeInTheDocument();
    expect(screen.getByText("Composer")).toBeInTheDocument();
    expect(screen.getByText("Nginx")).toBeInTheDocument();
    expect(screen.getByText("MySQL 8.4")).toBeInTheDocument();
    expect(screen.getByText("phpMyAdmin")).toBeInTheDocument();
    expect(screen.getByText("SSL Certs")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Open Dashboard" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("auto-expands system checks when a prerequisite warning exists", () => {
    render(
      <OnboardingWizard
        open
        status={makeStatus({
          prerequisites: [
            {
              id: "vc_redist_x64",
              label: "Visual C++ Redistributable (x64)",
              state: "warning",
              detected_version: "14.36",
              detail: "Older runtime.",
              official_url: "https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist",
            },
          ],
        })}
        busy={false}
        error={null}
        canClose
        onInspectPath={vi.fn()}
        onPickFolder={vi.fn()}
        onOpenOfficialUrl={vi.fn()}
        onComplete={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("System checks need attention")).toBeInTheDocument();
    expect(screen.getByText("Visual C++ Redistributable (x64)")).toBeInTheDocument();
  });

  it("detects existing .localdev-root.json marker and passes useExisting=true", async () => {
    const onComplete = vi.fn().mockResolvedValue(undefined);
    const existingInspection = makeInspection({
      path: "D:\\MyLocalDev",
      exists: true,
      is_directory: true,
      has_marker: true,
      has_existing_layout: true,
      detected_subdirs: ["runtimes", "projects"],
    });

    render(
      <OnboardingWizard
        open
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
      expect(screen.getByText(/Existing workspace detected/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: /Set Up Workspace/i }));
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
    expect(screen.getByRole("button", { name: /Set Up Workspace/i })).toBeDisabled();
  });
});
