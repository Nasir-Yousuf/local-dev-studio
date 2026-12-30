import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { QuickSetupSection } from "../features/runtimes/QuickSetupSection";
import { ProjectCreateWizard } from "../features/projects/ProjectCreateWizard";
import type { AvailableRuntimeOffer, DetectedArchive } from "../types/ipc";

describe("QuickSetupSection & ProjectCreateWizard UX", () => {
  it("shows clean 5-row Quick Setup checklist, collapses external builds, and triggers approved download", () => {
    const onRequestDownloadInstall = vi.fn();
    const onRequestQuickImport = vi.fn();
    const phpOffer: AvailableRuntimeOffer = {
      offer_kind: "php",
      display_name: "PHP 8.4.5 (NTS x64)",
      id: "php-8.4.5-nts",
      version: "8.4.5",
      arch: "x64",
      filename: "php-8.4.5-nts-Win32-vs17-x64.zip",
      download_url: "https://windows.php.net/downloads/releases/php-8.4.5-nts-Win32-vs17-x64.zip",
      checksum_algorithm: "sha256",
      expected_checksum: "a".repeat(64),
      license: "PHP License v3.01",
      notes: "Official",
    };
    const detectedApache: DetectedArchive = {
      path: "C:\\Users\\Dev\\Downloads\\httpd-2.4.63-win64-VS17.zip",
      filename: "httpd-2.4.63-win64-VS17.zip",
      size_bytes: 12 * 1024 * 1024,
      guessed_kind: "apache",
      guessed_version: "2.4.63",
      guessed_arch: "x64",
      suggested_id: "apache-2.4.63",
      source_label: "Downloads",
      has_adjacent_signature: false,
    };

    render(
      <QuickSetupSection
        phpOverview={{ managed: [], external: [{ info: {} as never, validation: {} as never }], active_selection: null }}
        composerOverview={null}
        apacheOverview={null}
        mysqlOverview={null}
        caBundle={null}
        guides={[
          {
            kind: "apache",
            display_name: "Apache HTTP Server 2.4",
            official_url: "https://www.apachelounge.com/download/",
            license: "Apache 2.0",
            filename_hint: "httpd-*.zip",
            verification_note: "PGP",
          },
        ]}
        detected={[detectedApache]}
        offers={[phpOffer]}
        offersLoading={false}
        busy={false}
        onRefreshOffers={vi.fn()}
        onRequestDownloadInstall={onRequestDownloadInstall}
        onRequestQuickImport={onRequestQuickImport}
        onOpenOfficialUrl={vi.fn()}
        onOpenTab={vi.fn()}
      />,
    );

    expect(screen.getByText("Quick Setup")).toBeInTheDocument();
    expect(screen.getByText(/1 external installation\(s\) detected/i)).toBeInTheDocument();
    expect(screen.queryByText(/PHP: 1 external build/i)).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Install 8\.4\.5/i }));
    expect(onRequestDownloadInstall).toHaveBeenCalledWith(phpOffer);

    fireEvent.click(screen.getByRole("button", { name: /1-Click Import/i }));
    expect(onRequestQuickImport).toHaveBeenCalledWith(detectedApache);

    fireEvent.click(screen.getByText(/1 external installation\(s\) detected/i));
    expect(screen.getByText(/PHP: 1 external build/i)).toBeInTheDocument();
  });

  it("shows inline 1-click install and SQLite default in ProjectCreateWizard when no managed PHP exists", async () => {
    const onGoToRuntimes = vi.fn();
    const onInstallCoreBundle = vi.fn().mockResolvedValue(undefined);
    const onClose = vi.fn();
    render(
      <ProjectCreateWizard
        open
        dataRoot="C:\\LocalDev"
        apachePort={80}
        phpRuntimes={[]}
        composerRuntimeIds={[]}
        mysqlInstanceIds={[]}
        busy={false}
        onGoToRuntimes={onGoToRuntimes}
        onInstallCoreBundle={onInstallCoreBundle}
        onSubmit={vi.fn()}
        onClose={onClose}
      />,
    );

    fireEvent.change(screen.getByPlaceholderText(/Shop App/i), { target: { value: "My Blog" } });
    fireEvent.click(screen.getByRole("button", { name: /Next/i }));
    expect(screen.getByText(/Database: SQLite/i)).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Install PHP \+ Composer \+ CA Bundle/i }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Install PHP \+ Composer \+ CA Bundle/i }));
    fireEvent.click(screen.getByRole("button", { name: /Confirm & Install Now/i }));
    await waitFor(() => {
      expect(onInstallCoreBundle).toHaveBeenCalledTimes(1);
    });

    fireEvent.click(screen.getByRole("button", { name: "Open Runtimes" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onGoToRuntimes).toHaveBeenCalledTimes(1);
  });
});
