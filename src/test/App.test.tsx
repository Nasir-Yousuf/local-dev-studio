import { fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";
import App from "../App";
import { ConfirmDialog } from "../components/ConfirmDialog";

describe("LocalDev Studio Phase 1 Shell", () => {
  it("renders navigation and preview notice without Tauri bridge", () => {
    render(<App />);
    expect(screen.getByText("LocalDev Studio")).toBeInTheDocument();
    expect(screen.getByText("System Doctor")).toBeInTheDocument();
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
});
