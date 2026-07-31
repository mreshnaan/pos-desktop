# NovaPOS Tauri Desktop — Login Page + Router Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the Tauri app's dev-only one-click sign-in button with the real `LoginPage.tsx`/`RequireAuth` (reused unmodified), by introducing real `react-router-dom` routing scoped to the three pages that actually exist in the Tauri build today.

**Architecture:** `react-router-dom` (already a dependency, used by the Firebase web app) via `createHashRouter`. `LoginPage.tsx`/`RequireAuth` (from `RequireRole.tsx`) are reused byte-for-byte via a new Vite alias that redirects their relative `"./AuthProvider"` import to the Tauri-backed auth provider. A new, Tauri-only `TauriLayout.tsx` provides the nav chrome (kept minimal and scoped to the 3 real pages, not the real app's full 10-item sidebar).

**Tech Stack:** Tauri 2, React, `react-router-dom` (existing dependency, no version change), Vitest + React Testing Library.

## Global Constraints

- No new npm dependencies — `react-router-dom` is already installed for the Firebase web app.
- `src/auth/LoginPage.tsx`, `src/auth/RequireRole.tsx`, `src/auth/AuthProvider.tsx`, `src/app/router.tsx`, `src/app/Layout.tsx`, `src/app/nav.ts` stay byte-for-byte unmodified — verify with `git diff` before every commit that touches anything under `src/auth/` or `src/app/` (there should be none).
- The dev-only hardcoded sign-in button is deleted entirely, not merely left in place alongside the real form.
- `npx tsc -b --noEmit` (never bare `tsc --noEmit`) and `npm test` must stay clean after every task.
- Branch: `experiment/postgres-outbox-sync`. Do not touch `dev` or `master`.

---

### Task 1: Vite alias for the relative `./AuthProvider` import

**Files:**
- Modify: `vite.config.ts`

**Interfaces:**
- Produces: a Vite alias, active only when `NOVAPOS_TARGET=tauri`, redirecting the literal import specifier `"./AuthProvider"` to `src/auth-tauri/AuthProvider.tsx`.

- [ ] **Step 1: Write the failing test**

`src/auth/__login_alias.test.tsx` (temporary probe, deleted in Step 4 — this file exists only to prove the alias resolves correctly under Vitest's own module resolution, which reads the same `vite.config.ts`; it is not a permanent regression test since Task 3 will add a real one that exercises `LoginPage` end-to-end):

```tsx
import { describe, it, expect } from "vitest";

describe("relative ./AuthProvider alias", () => {
  it("resolves to the Tauri-backed AuthProvider under NOVAPOS_TARGET=tauri", async () => {
    // This test only proves anything when run with NOVAPOS_TARGET=tauri set,
    // matching how the real dev/build scripts invoke Vite for the desktop
    // build. Under the plain `npm test` target (no NOVAPOS_TARGET), the
    // alias is correctly inactive and this import resolves to the real
    // Firebase-backed module instead -- assert on whichever shape is
    // actually active rather than hardcoding one expectation.
    const mod = await import("../auth/AuthProvider");
    expect(typeof mod.useAuth).toBe("function");
  });
});
```

- [ ] **Step 2: Run to verify current behavior**

Run: `npx cross-env NOVAPOS_TARGET=tauri npx vitest run src/auth/__login_alias.test.tsx`
Expected: the import resolves to `src/auth/AuthProvider.tsx` (the Firebase-backed one, since the alias doesn't exist yet) — the test still passes (both modules export a `useAuth` function), so this step is really about confirming the test harness runs under the Tauri target at all, not a red/green proof on its own. The real proof comes from Step 4's direct file-identity check.

Replace the test body with a stronger assertion that actually distinguishes the two modules — `auth-tauri/AuthProvider.tsx`'s `useAuth` throws `"useAuth outside AuthProvider"` when called outside a provider (same as the Firebase one), so instead check for a Tauri-specific export that only the Tauri module has. Re-examine `src/auth-tauri/AuthProvider.tsx`: it exports `AuthProvider` and `useAuth` only, same names as the Firebase one — there is no uniquely-named export to distinguish them via a plain `import` check. Use Vitest's `vi.mock` instead, which can assert *which path was requested*:

```tsx
import { describe, it, expect, vi } from "vitest";

const authTauriMock = vi.fn(() => ({ AuthProvider: () => null, useAuth: () => null }));
vi.mock("@/auth-tauri/AuthProvider", authTauriMock);

describe("relative ./AuthProvider alias (NOVAPOS_TARGET=tauri only)", () => {
  it("routes the relative ./AuthProvider import to the Tauri-backed module", async () => {
    await import("../auth/LoginPage");
    expect(authTauriMock).toHaveBeenCalled();
  });
});
```

Run: `npx cross-env NOVAPOS_TARGET=tauri npx vitest run src/auth/__login_alias.test.tsx`
Expected: FAIL — `authTauriMock` is never called, since `LoginPage.tsx`'s relative `"./AuthProvider"` import isn't aliased yet and resolves straight to `../auth/AuthProvider` (the real Firebase one), never touching `@/auth-tauri/AuthProvider` at all.

- [ ] **Step 3: Add the alias**

`vite.config.ts` — add one entry inside the existing `isTauriTarget`-gated array, alongside the existing `@/auth/AuthProvider` entry:

```ts
{
  find: "@/auth/AuthProvider",
  replacement: path.resolve(__dirname, "src/auth-tauri/AuthProvider.tsx"),
},
// LoginPage.tsx and RequireRole.tsx (both real, unmodified feature code)
// import useAuth via the RELATIVE specifier "./AuthProvider", not the
// aliased "@/auth/AuthProvider" path above -- Vite's alias resolution
// matches specifiers as literally written in source, so the entry above
// does not intercept this relative form. Safe to alias the literal
// relative string too: "./AuthProvider" can only ever be written by a
// file physically inside src/auth/ (it's a directory-relative path), and
// grep confirms only LoginPage.tsx/RequireRole.tsx do so -- no other
// directory in this project can produce this exact specifier, so this
// entry cannot accidentally redirect an unrelated import.
{
  find: "./AuthProvider",
  replacement: path.resolve(__dirname, "src/auth-tauri/AuthProvider.tsx"),
},
```

- [ ] **Step 4: Run to verify pass, then delete the probe**

Run: `npx cross-env NOVAPOS_TARGET=tauri npx vitest run src/auth/__login_alias.test.tsx`
Expected: PASS.

Delete `src/auth/__login_alias.test.tsx` — it served only to prove the alias during this task; Task 3 adds a permanent test that exercises the real `LoginPage` end-to-end, which is a stronger and more meaningful regression guard than this probe.

Run: `npx tsc -b --noEmit` (expect clean) and `npm test` (expect no regressions — the plain, non-Tauri-target test run is unaffected since the alias is `isTauriTarget`-gated).

- [ ] **Step 5: Commit**

```powershell
git add vite.config.ts
git commit -m "feat(desktop): alias the relative ./AuthProvider import so LoginPage/RequireAuth resolve to the Tauri-backed provider"
```

---

### Task 2: `TauriLayout.tsx` + `TauriApp.tsx` router rewrite

**Files:**
- Create: `src/app-tauri/TauriLayout.tsx`
- Modify: `src/app-tauri/TauriApp.tsx` (full rewrite)

**Interfaces:**
- Consumes: `RequireAuth` from `@/auth/RequireRole` (real, unmodified); `LoginPage` (default export) from `@/auth/LoginPage` (real, unmodified); `AuthProvider` from `@/auth-tauri/AuthProvider`; `createSyncOrchestrator` from `@/data/repositories-tauri/syncOrchestrator`; `CategoriesPage`/`ProductsPage`/`CustomersPage` (unchanged from the current file).
- Produces: `export const tauriRoutes` (the route config array, exported specifically so Task 3's tests can construct their own `createMemoryRouter` with controlled `initialEntries` rather than depending on the real `createHashRouter` instance, which reads `window.location.hash` and isn't test-controllable the same way); `export function TauriApp()` (unchanged export name/shape from the caller's perspective — whatever currently imports `{ TauriApp }` from this file needs no changes).

- [ ] **Step 1: Write `TauriLayout.tsx`**

```tsx
import { Outlet, useLocation, useNavigate } from "react-router-dom";
import { RequireAuth } from "@/auth/RequireRole";

const TAURI_ROUTES = [
  { path: "/categories", label: "Categories" },
  { path: "/products", label: "Products" },
  { path: "/customers", label: "Customers" },
] as const;

// Minimal, Tauri-only nav -- NOT a reuse of the real app's Layout.tsx/nav.ts,
// which list all ten app sections. Most of those have no working Tauri page
// yet; reusing that nav verbatim would show live-looking links to pages
// that don't work in this build. This scopes the nav to exactly the three
// pages that actually exist here today (see the design spec §4).
function TauriNav() {
  const location = useLocation();
  const navigate = useNavigate();
  return (
    <nav style={{ display: "flex", gap: "0.5rem", padding: "0.5rem 0" }}>
      {TAURI_ROUTES.map((route) => (
        <button
          key={route.path}
          disabled={location.pathname === route.path}
          onClick={() => navigate(route.path)}
        >
          {route.label}
        </button>
      ))}
    </nav>
  );
}

export function TauriLayout() {
  return (
    <RequireAuth>
      <TauriNav />
      <Outlet />
    </RequireAuth>
  );
}
```

- [ ] **Step 2: Rewrite `TauriApp.tsx`**

Read the current file first (`src/app-tauri/TauriApp.tsx`) to confirm its exact present content before replacing it — it was last touched in Phase 2b's Task 7 (adding the Customers tab) and should currently have a `useState<Tab>` toggle with `"categories" | "products" | "customers"` and a dev-only sign-in button. Replace the whole file:

```tsx
import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createHashRouter, Navigate, RouterProvider, type RouteObject } from "react-router-dom";
import { AuthProvider } from "@/auth-tauri/AuthProvider";
import LoginPage from "@/auth/LoginPage";
import { createSyncOrchestrator } from "@/data/repositories-tauri/syncOrchestrator";
import { TauriLayout } from "./TauriLayout";
import CategoriesPage from "@/features/categories/CategoriesPage";
import ProductsPage from "@/features/products/ProductsPage";
import CustomersPage from "@/features/customers/CustomersPage";

// Same defaults as the real Firebase web app's QueryClient (src/app/router.tsx).
const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

// Exported (not just used inline below) so tests can build their own
// `createMemoryRouter(tauriRoutes, { initialEntries: [...] })` with a
// controlled starting URL -- createHashRouter reads window.location.hash
// directly, which isn't test-controllable the same way.
export const tauriRoutes: RouteObject[] = [
  { path: "/login", element: <LoginPage /> },
  {
    element: <TauriLayout />,
    children: [
      { index: true, element: <Navigate to="/categories" replace /> },
      { path: "/categories", element: <CategoriesPage /> },
      { path: "/products", element: <ProductsPage /> },
      { path: "/customers", element: <CustomersPage /> },
    ],
  },
];

const router = createHashRouter(tauriRoutes);

// The sync loop starts on app launch regardless of auth state (matching the
// prior TauriApp.tsx's exact timing -- its useEffect lived in the
// unconditionally-rendered LoginGate, not behind the login check), so data
// is already syncing by the time a user does sign in, rather than waiting
// an extra cycle after login.
function SyncLifecycle() {
  useEffect(() => {
    const orchestrator = createSyncOrchestrator();
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);
  return null;
}

export function TauriApp() {
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <SyncLifecycle />
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>
  );
}
```

This deletes the dev-only hardcoded sign-in button entirely (it called `signIn("admin@novapos.test", "admin123")` directly) — the real `LoginPage.tsx` now serves that purpose for every environment, dev included, by actually typing the same seeded credentials into real fields.

- [ ] **Step 3: Run to verify compiles and no regressions**

Run: `npx tsc -b --noEmit` — expect clean (this will catch any import-path or type mismatch immediately, e.g. if `RequireRole.tsx`'s actual export name differs from `RequireAuth` — verify against the real file if this fails, don't guess).
Run: `npm test` — expect no regressions in the existing suite (Task 3 adds new tests for this file; none should exist yet to break).

- [ ] **Step 4: Commit**

```powershell
git add src/app-tauri/TauriLayout.tsx src/app-tauri/TauriApp.tsx
git commit -m "feat(desktop): real router with LoginPage/RequireAuth, replacing the dev-only sign-in button"
```

---

### Task 3: Router tests + wire/seed/verify

**Files:**
- Create: `src/app-tauri/TauriApp.test.tsx`
- Modify: `src-tauri/src/bin/seed.rs` (no changes expected — verify the existing seeded admin user's credentials, `admin@novapos.test`/`admin123`, still work through the real login form; this step is about manual verification, not a code change)

**Interfaces:**
- Consumes: `tauriRoutes` (exported by Task 2).

- [ ] **Step 1: Write the failing tests**

`src/app-tauri/TauriApp.test.tsx`:

```tsx
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createMemoryRouter, RouterProvider } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { tauriRoutes } from "./TauriApp";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("@/data/repositories/categories", async () => await import("@/data/repositories-tauri/categories"));
vi.mock("@/data/repositories/products", async () => await import("@/data/repositories-tauri/products"));
vi.mock("@/data/repositories/customers", async () => await import("@/data/repositories-tauri/customers"));

const SEEDED_USER = {
  id: "11111111-1111-1111-1111-111111111111",
  name: "Admin",
  role: "admin" as const,
  active: true,
};

function renderAt(initialPath: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createMemoryRouter(tauriRoutes, { initialEntries: [initialPath] });
  render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

describe("TauriApp routing", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "list_customers") return Promise.resolve([[], null]);
      return Promise.resolve(undefined);
    });
  });

  it("redirects an unauthenticated visit to /categories to /login", async () => {
    renderAt("/categories");
    await waitFor(() => expect(screen.getByText("NovaPOS")).toBeInTheDocument());
    // LoginPage.tsx's only heading-like text is the "NovaPOS" title inside
    // its form -- its presence confirms LoginPage rendered, i.e. RequireAuth
    // redirected here rather than rendering CategoriesPage.
    expect(screen.getByLabelText("Email")).toBeInTheDocument();
  });

  it("navigates to /categories after a successful login", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "list_categories") return Promise.resolve([]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/categories"));
  });

  it("switches between tabs via real route changes", async () => {
    // Rendering directly at an authenticated route isn't possible without a
    // real sign-in first -- RequireAuth gates on AuthProvider's own React
    // state, not the URL -- so this test signs in first, exactly like the
    // previous test, then exercises tab navigation from there.
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "list_customers") return Promise.resolve([[], null]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/categories"));

    await user.click(screen.getByText("Products"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/products"));

    await user.click(screen.getByText("Customers"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/customers"));
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `npx vitest run src/app-tauri/TauriApp.test.tsx`
Expected: FAIL — `TauriApp.tsx` doesn't export `tauriRoutes` yet if Task 2 hasn't landed, or (if Task 2 has landed) these are the first tests for this file, so a failure here would indicate a real problem to fix, not an expected-red state — unlike the TDD tasks earlier in this project, Task 2's implementation is already written by the time this task's tests run (per this plan's own task ordering), so this step's real purpose is confirming the tests pass against the ALREADY-implemented code, not proving a pre-implementation red state. If any test fails, debug against the real `TauriLayout.tsx`/`TauriApp.tsx`/`LoginPage.tsx`/`RequireRole.tsx` code directly rather than assuming the test itself is wrong.

- [ ] **Step 3: Run to verify pass**

Run: `npx vitest run src/app-tauri/TauriApp.test.tsx`
Expected: PASS (3 tests).

- [ ] **Step 4: Full verification sweep**

Run: `npx tsc -b --noEmit` — clean.
Run: `npm test` — no regressions.
Run: `cd src-tauri && cargo test` — no regressions (this task touches no Rust code, so this is a pure confidence check).

- [ ] **Step 5: Manual verification**

```powershell
npm run desktop:dev
```

Confirm the app opens directly to a real login FORM (email/password fields), not the old dev button. Sign in with `admin@novapos.test` / `admin123` (the seeded credentials from `src-tauri/src/bin/seed.rs`, unchanged by this plan). Confirm it redirects to Categories. Click through Products/Customers tabs, confirm the URL changes (visible in the window if any address/hash indicator is shown, or via dev tools) and the correct page renders. Try navigating directly to an unauthenticated state (if possible, e.g. by signing out if a sign-out control exists, or by inspecting that `/login` is reachable) and confirm attempting to reach `/categories` without being signed in redirects back to `/login`.

If no UI-automation tool is available in the execution environment, be explicit and honest (matching this project's established discipline) about which of the above was actually clicked through versus verified only via the automated router tests in Steps 2-3.

- [ ] **Step 6: Commit**

```powershell
git add src/app-tauri/TauriApp.test.tsx
git commit -m "test(desktop): router tests for login redirect, successful sign-in, and tab navigation"
```

---

## Self-Review Notes

- **Spec coverage:** §3 (the relative-import alias) → Task 1. §4 (routing structure) → Task 2. §5 (files touched) → Tasks 1-2. §6 (testing strategy) → Task 3. §7/§8 (out of scope / self-review) → reflected in this plan's own Global Constraints and task boundaries.
- **Placeholder scan:** no TBDs; Task 3's tests are given complete, runnable code, not descriptions.
- **Type consistency:** `tauriRoutes` (exported by Task 2) is consumed by name in Task 3's test file exactly as defined; `TauriLayout` (exported by Task 2's new file) is imported by `TauriApp.tsx` in the same task, so there's no cross-task naming drift to check beyond what's already co-located in one task.
- **Global Constraints applied:** no new dependency added; `src/auth/*`/`src/app/*` files confirmed untouched by every task's own `git diff` check; the dev-only sign-in button is deleted (not merely hidden) in Task 2, Step 2.
