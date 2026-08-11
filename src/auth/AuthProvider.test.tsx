import { describe, expect, it, vi, beforeEach } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { AuthProvider, useAuth } from "./AuthProvider";

function TestConsumer() {
  const { user, loading, isAdmin } = useAuth();
  if (loading) return <div>loading</div>;
  return <div>{user ? `${user.name} (${isAdmin ? "admin" : "cashier"})` : "signed out"}</div>;
}

describe("AuthProvider (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    localStorage.clear();
  });

  it("shows signed-out state when there is no active session", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_current_session") return Promise.resolve(null);
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    render(
      <AuthProvider>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("signed out")).toBeInTheDocument());
  });

  // Regression: a webview reload restarts the frontend but not the Rust
  // process, so an already-logged-in session must come back without a
  // fresh login, not drop the user back to the login screen.
  it("restores an already-authenticated session on mount", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_current_session") {
        return Promise.resolve({ id: "u1", name: "Admin", role: "admin", active: true });
      }
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    render(
      <AuthProvider>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("Admin (admin)")).toBeInTheDocument());
  });

  it("signIn calls login then remember_user, and updates the context", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_current_session") return Promise.resolve(null);
      if (cmd === "login") return Promise.resolve({ id: "u1", name: "Admin", role: "admin", active: true });
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "claim_device_code") return Promise.resolve("A");
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    let ctx: ReturnType<typeof useAuth> | null = null;
    function Capture() {
      ctx = useAuth();
      return null;
    }
    render(
      <AuthProvider>
        <Capture />
      </AuthProvider>,
    );
    await waitFor(() => expect(ctx?.loading).toBe(false));

    await act(async () => {
      await ctx!.signIn("admin", "4821");
    });

    expect(invokeMock).toHaveBeenCalledWith("login", { username: "admin", pin: "4821" });
    expect(invokeMock).toHaveBeenCalledWith("remember_user", { userId: "u1" });
    expect(ctx!.user?.name).toBe("Admin");
    expect(ctx!.isAdmin).toBe(true);
  });
});
