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

  it("shows signed-out state when no user is remembered", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    render(
      <AuthProvider>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("signed out")).toBeInTheDocument());
  });

  it("signIn calls login then remember_user, and updates the context", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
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
      await ctx!.signIn("admin@example.com", "s3cret-pass");
    });

    expect(invokeMock).toHaveBeenCalledWith("login", { email: "admin@example.com", password: "s3cret-pass" });
    expect(invokeMock).toHaveBeenCalledWith("remember_user", { userId: "u1" });
    expect(ctx!.user?.name).toBe("Admin");
    expect(ctx!.isAdmin).toBe(true);
  });
});
