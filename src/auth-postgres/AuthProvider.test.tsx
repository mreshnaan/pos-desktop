import { describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { AuthProvider, useAuth } from "./AuthProvider";
import type { IApiClient } from "@/data/local/IApiClient";

function TestConsumer() {
  const { user, loading, isAdmin } = useAuth();
  if (loading) return <div>loading</div>;
  return <div>{user ? `${user.name} (${isAdmin ? "admin" : "cashier"})` : "signed out"}</div>;
}

describe("AuthProvider (postgres-backed)", () => {
  it("shows signed-out state when /auth/me returns 401", async () => {
    const api: IApiClient = { request: vi.fn().mockRejectedValue(new Error("401")) };

    render(
      <AuthProvider api={api}>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("signed out")).toBeInTheDocument());
  });

  it("shows the signed-in user when /auth/me succeeds", async () => {
    const api: IApiClient = {
      request: vi.fn().mockResolvedValue({ user: { id: "u1", name: "Admin", role: "admin", active: true } }),
    };

    render(
      <AuthProvider api={api}>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("Admin (admin)")).toBeInTheDocument());
  });
});
