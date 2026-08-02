import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { BackupTab } from "./BackupTab";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const BACKUP_ROW = {
  filename: "novapos-backup-20260101-000000.sqlite",
  createdAt: "2026-01-01T00:00:00Z",
  sizeBytes: 2048,
};

function renderTab() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <BackupTab />
    </QueryClientProvider>,
  );
}

// Opens the confirm dialog for BACKUP_ROW and waits for its content to appear
// -- clicking "Restore" also triggers pendingSyncQuery.refetch() (Important
// #1's fix), so the count reflected is whatever the current mock returns at
// click time, not just at initial mount.
async function openConfirmDialog() {
  const restoreButton = await screen.findByRole("button", { name: "Restore" });
  fireEvent.click(restoreButton);
  await screen.findByText(`Restore from ${BACKUP_ROW.filename}?`);
}

describe("BackupTab", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("warns about unsynced changes when the pending sync count is positive", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_backups") return Promise.resolve([BACKUP_ROW]);
      if (cmd === "get_backup_dir") return Promise.resolve("C:\\backups");
      if (cmd === "get_pending_sync_count") return Promise.resolve(3);
      return Promise.resolve(undefined);
    });

    renderTab();
    await openConfirmDialog();

    expect(await screen.findByText("3 unsynced changes on this device will be lost.")).toBeInTheDocument();
    expect(
      screen.queryByText("Unable to confirm whether there are unsynced changes on this device."),
    ).not.toBeInTheDocument();
  });

  it("shows neither warning when the pending sync count is zero", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_backups") return Promise.resolve([BACKUP_ROW]);
      if (cmd === "get_backup_dir") return Promise.resolve("C:\\backups");
      if (cmd === "get_pending_sync_count") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    renderTab();
    await openConfirmDialog();

    // Give any (incorrect) async warning render a chance to appear before
    // asserting its absence.
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_pending_sync_count"));

    expect(screen.queryByText(/unsynced change.*will be lost/)).not.toBeInTheDocument();
    expect(
      screen.queryByText("Unable to confirm whether there are unsynced changes on this device."),
    ).not.toBeInTheDocument();
  });

  it("shows an 'unable to confirm' message when the pending sync count fails to load", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_backups") return Promise.resolve([BACKUP_ROW]);
      if (cmd === "get_backup_dir") return Promise.resolve("C:\\backups");
      if (cmd === "get_pending_sync_count") return Promise.reject(new Error("db locked"));
      return Promise.resolve(undefined);
    });

    renderTab();
    await openConfirmDialog();

    expect(
      await screen.findByText("Unable to confirm whether there are unsynced changes on this device."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/unsynced change.*will be lost/)).not.toBeInTheDocument();
  });
});
