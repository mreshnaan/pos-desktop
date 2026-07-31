import type { ReactNode } from "react";
import { describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";

// This test only proves anything under `NOVAPOS_TARGET=tauri` (run via
// `npm run test:tauri`), the same env var `dev:tauri`/`build:tauri` set
// before invoking Vite -- it's what activates the `isTauriTarget`-gated
// alias block in vite.config.ts, including the
// `{ find: "./AuthProvider", replacement: .../src/auth-tauri/AuthProvider.tsx }`
// entry this test exists to guard. Under the plain `npm test` run that env
// var is unset, so the alias is inactive and this test would prove nothing
// either way -- skip cleanly instead of asserting on the wrong resolution
// or silently passing for the wrong reason.
const isTauriTarget = process.env.NOVAPOS_TARGET === "tauri";

// vi.mock factories are hoisted above this file's other top-level
// statements, including `const` declarations -- referencing a plain
// `vi.fn()` assigned to a const from inside the factory below throws
// "Cannot access '...' before initialization". `vi.hoisted()` is Vitest's
// documented fix: it runs its callback during the same hoisting pass, so
// the returned value is safely defined by the time the mock factory runs.
const useAuthMock = vi.hoisted(() =>
  vi.fn(() => ({
    user: null,
    uid: null,
    loading: false,
    isAdmin: false,
    signIn: vi.fn(),
    signOutUser: vi.fn(),
  })),
);

// Mock the alias TARGET (@/auth-tauri/AuthProvider), not the alias SOURCE
// (@/auth/AuthProvider, or the relative "./AuthProvider" specifier
// LoginPage.tsx actually writes). If `NOVAPOS_TARGET=tauri`'s vite.config.ts
// alias is correctly redirecting LoginPage.tsx's relative `./AuthProvider`
// import to this exact resolved module, this mock intercepts it and
// `useAuthMock` gets called when LoginPage renders -- proving the alias
// actually redirected the import, not just that some `useAuth` ran.
// Mocking the source instead wouldn't prove anything about which module
// Vite actually loaded.
vi.mock("@/auth-tauri/AuthProvider", () => ({
  useAuth: useAuthMock,
  AuthProvider: ({ children }: { children: ReactNode }) => children,
}));

describe.skipIf(!isTauriTarget)(
  "./AuthProvider relative-specifier alias (NOVAPOS_TARGET=tauri only)",
  () => {
    it("routes LoginPage's relative ./AuthProvider import to the Tauri-backed module", async () => {
      // Dynamic import (rather than a static top-of-file import) so
      // resolution happens after `vi.mock` above is registered, matching
      // the pattern used by Task 1's original (now-deleted) probe test.
      const { default: LoginPage } = await import("@/auth/LoginPage");

      render(
        <MemoryRouter>
          <LoginPage />
        </MemoryRouter>,
      );

      // Confirms LoginPage actually rendered (not e.g. an error boundary).
      expect(screen.getByText("NovaPOS")).toBeInTheDocument();
      // The real proof: LoginPage's `./AuthProvider` import resolved to
      // the mocked @/auth-tauri/AuthProvider module, not the real
      // Firebase-backed src/auth/AuthProvider.tsx.
      expect(useAuthMock).toHaveBeenCalled();
    });
  },
);
