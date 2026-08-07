import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { SyncTab } from "./SyncTab";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

function renderTab() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <SyncTab />
    </QueryClientProvider>,
  );
}

describe("SyncTab", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("shows not-configured status and lets an admin add a connection", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remote_connection_status") return Promise.resolve({ configured: false, connected: false });
      if (cmd === "save_remote_database_url") return Promise.resolve(undefined);
      return Promise.resolve(undefined);
    });
    const user = userEvent.setup();
    renderTab();

    expect(await screen.findByText(/not connected/i)).toBeInTheDocument();

    await user.type(screen.getByLabelText(/connection string/i), "postgres://new-connection");
    await user.click(screen.getByRole("button", { name: /save/i }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("save_remote_database_url", { url: "postgres://new-connection" }),
    );
  });

  it("shows connected status when already configured", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remote_connection_status") return Promise.resolve({ configured: true, connected: true });
      return Promise.resolve(undefined);
    });
    renderTab();

    expect(await screen.findByText("Connected to cloud database")).toBeInTheDocument();
  });
});
