import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { ProjectTerminalPanel } from "../features/projects/ProjectTerminalPanel";

describe("ProjectTerminalPanel", () => {
  it("supports help, clear, external PowerShell launch, and mutation confirmation gate", async () => {
    const onRunArtisan = vi.fn();
    const onOpenExternal = vi.fn();

    render(
      <ProjectTerminalPanel
        projectId="proj-1"
        projectName="starter-blog"
        onRunArtisan={onRunArtisan}
        onOpenExternalPowerShell={onOpenExternal}
      />,
    );

    const input = screen.getByLabelText("Terminal command input");
    fireEvent.change(input, { target: { value: "help" } });
    fireEvent.submit(input.closest("form")!);
    expect(screen.getByText(/Supported fast commands/i)).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "php artisan db:seed" } });
    fireEvent.submit(input.closest("form")!);
    expect(onRunArtisan).not.toHaveBeenCalled();
    expect(screen.getByText(/Confirm running/i)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Confirm & Run" }));
    await waitFor(() => {
      expect(onRunArtisan).toHaveBeenCalledWith("proj-1", { action: "db_seed", confirmed: true });
    });

    fireEvent.click(screen.getByRole("button", { name: /External PowerShell/i }));
    expect(onOpenExternal).toHaveBeenCalledWith("proj-1");

    fireEvent.click(screen.getByRole("button", { name: /^Clear$/i }));
    expect(screen.getByText("Console cleared.")).toBeInTheDocument();
  });
});
