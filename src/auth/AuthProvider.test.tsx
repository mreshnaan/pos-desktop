import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";

vi.mock("@/data/firebase", () => ({ auth: {}, db: {}, app: { options: {} } }));
vi.mock("firebase/auth", () => ({
  onAuthStateChanged: (_a: unknown, cb: (u: { uid: string } | null) => void) => {
    cb(null);
    return () => {};
  },
  signInWithEmailAndPassword: vi.fn(),
  signOut: vi.fn(),
}));
vi.mock("@/data/repositories/users", () => ({ usersRepo: { watch: () => () => {} } }));
vi.mock("@/data/repositories/devices", () => ({ devicesRepo: { getDeviceCode: vi.fn() } }));

import { AuthProvider } from "./AuthProvider";
import { RequireAuth } from "./RequireRole";

describe("RequireAuth", () => {
  it("redirects signed-out users to /login", () => {
    render(
      <MemoryRouter initialEntries={["/"]}>
        <AuthProvider>
          <RequireAuth>
            <div>secret</div>
          </RequireAuth>
        </AuthProvider>
      </MemoryRouter>,
    );
    expect(screen.queryByText("secret")).not.toBeInTheDocument();
  });
});
