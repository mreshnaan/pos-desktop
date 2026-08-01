# NovaPOS — Firebase/API-server Removal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Delete the Firebase-backed web app and all API-server-era remnants, and consolidate the codebase onto the single remaining architecture: Tauri + Rust + SQLite, syncing directly to Postgres.

**Architecture:** A strictly ordered sequence — extract the 5 backend-agnostic types hiding inside the doomed Firebase `helpers.ts`, then delete-and-rename each layer (data, auth, app) one at a time so every intermediate commit is internally consistent (no dangling reference to a path that no longer exists), then delete the remaining Firebase-only files/config/tooling, then verify everything end to end.

**Tech Stack:** No new dependencies. This plan only deletes/moves/renames existing TypeScript, JSON, and config files.

## Global Constraints

- Every task must leave the repo in a state where `npx tsc -b --noEmit` and `npm test` both pass — never commit a task that leaves a dangling import to a deleted or not-yet-renamed path.
- `src-tauri/*` is out of scope, with exactly one narrow, deliberate exception: `src-tauri/tauri.conf.json`'s `beforeDevCommand`/`beforeBuildCommand` reference `npm run dev:tauri`/`npm run build:tauri` by literal string — when those npm scripts are renamed (Task 4), these two lines must be updated to match, or `npm run desktop:dev`/`desktop:build` break.
- `src/features/*`, `src/domain/*`, `src/ui/*`, `src/invoicing/*` are never edited in this plan — confirmed zero Firebase imports repo-wide. The only touches to files under `src/features/*` are removing specific `vi.mock` lines in 7 test files (Task 1) that redirect between two paths that become identical after the rename — never touching the component/test logic itself.
- `src/auth/LoginPage.tsx`, `src/auth/RequireRole.tsx` are shared, not Firebase-specific — never deleted or moved, despite living in a directory that otherwise holds Firebase-only code (until Task 2 moves the real `AuthProvider.tsx` in alongside them).
- The two design forks already resolved with the user: the Playwright e2e suite is deleted with no Tauri-side replacement (Task 4); live session revocation for the Tauri `AuthProvider` is explicitly NOT added in this plan — an accepted, recorded gap for a separate future phase.
- Every deletion in this plan uses `git rm`, not a bare filesystem delete, so the removal is staged correctly; every move uses `git mv` so history is preserved.

---

### Task 1: Consolidate the data-repository layer

**Files:**
- Create: `src/data/repositories-tauri/helpers.ts`
- Modify: `src/data/repositories-tauri/{categories,customers,ledger,products,purchases,sales,settings,summaries,suppliers,users}.ts` (import path only)
- Modify: `src/app-tauri/TauriApp.tsx`, `src/auth-tauri/AuthProvider.tsx` (import path only)
- Modify: `src/app-tauri/TauriApp.test.tsx` (remove 11 `vi.mock` lines)
- Modify: `src/features/categories/CategoryFormDialog.test.tsx`, `src/features/customers/CustomerFormDialog.test.tsx`, `src/features/customers/CustomersPage.test.tsx`, `src/features/customers/ReceivePaymentDialog.test.tsx`, `src/features/products/ProductFormDialog.test.tsx`, `src/features/products/StockAdjustDialog.test.tsx`, `src/features/purchases/PurchaseFormDialog.test.tsx` (remove specific `vi.mock` lines only)
- Modify: `vite.config.ts` (remove the 11 repository alias entries)
- Delete: `src/data/repositories/{categories,customers,devices,helpers,ledger,payments,products,purchases,sales,settings,summaries,suppliers,users}.ts`, `src/data/repositories/sales.int.test.ts`
- Rename (git mv): `src/data/repositories-tauri/` → `src/data/repositories/`

**Interfaces:**
- Produces: `src/data/repositories/helpers.ts` exporting `WithId<T>`, `Watcher<T>`, `Unsubscribe`, `Cursor`, `Page<T>` — the same five names the old Firebase `helpers.ts` exported, now with zero Firebase import. Every one of the 47 files across `src/features/*`, `src/auth/AuthProvider.tsx` (moved in Task 2), and `src/data/useInfiniteList.ts` that already imports these types via the unaliased `@/data/repositories/helpers` path needs **zero changes** — confirmed by the fact that this file lands at exactly that path once the directory rename below completes.

- [ ] **Step 1: Create the new `helpers.ts` with only the backend-agnostic types**

```typescript
// src/data/repositories-tauri/helpers.ts
export type WithId<T> = T & { id: string };
export type Watcher<T> = (rows: WithId<T>[]) => void;
export type Unsubscribe = () => void;
export type Cursor = unknown;
export interface Page<T> {
  rows: WithId<T>[];
  cursor: unknown;
}
```

(This lands in `repositories-tauri/` for now — it moves to its final home automatically when the whole directory is renamed in Step 4.)

- [ ] **Step 2: Update the 10 sibling files' helpers import**

In each of these files, change the import line from `import type { ... } from "@/data/repositories/helpers";` to the same names imported from `"./helpers"` (relative — the file now lives right next to them):

- `src/data/repositories-tauri/categories.ts:3` — `import type { WithId } from "./helpers";`
- `src/data/repositories-tauri/customers.ts:3` — `import type { Page, WithId } from "./helpers";`
- `src/data/repositories-tauri/ledger.ts:3` — `import type { Page } from "./helpers";`
- `src/data/repositories-tauri/products.ts:3` — `import type { Cursor, Page, WithId } from "./helpers";`
- `src/data/repositories-tauri/purchases.ts:3` — `import type { Cursor, Page, WithId } from "./helpers";`
- `src/data/repositories-tauri/sales.ts:6` — `import type { Cursor, Page, WithId } from "./helpers";`
- `src/data/repositories-tauri/settings.ts:9` — `import type { Unsubscribe } from "./helpers";`
- `src/data/repositories-tauri/summaries.ts:3` — `import type { WithId } from "./helpers";`
- `src/data/repositories-tauri/suppliers.ts:3` — `import type { Cursor, Page, WithId } from "./helpers";`
- `src/data/repositories-tauri/users.ts:2` — `import type { Unsubscribe, Watcher, WithId } from "./helpers";`

Only the import line changes in each file — nothing else.

- [ ] **Step 3: Delete the Firebase repository files**

```bash
git rm src/data/repositories/categories.ts src/data/repositories/customers.ts src/data/repositories/devices.ts src/data/repositories/helpers.ts src/data/repositories/ledger.ts src/data/repositories/payments.ts src/data/repositories/products.ts src/data/repositories/purchases.ts src/data/repositories/sales.ts src/data/repositories/sales.int.test.ts src/data/repositories/settings.ts src/data/repositories/summaries.ts src/data/repositories/suppliers.ts src/data/repositories/users.ts
```

- [ ] **Step 4: Rename the Tauri repository directory into the now-vacant path**

```bash
git mv src/data/repositories-tauri src/data/repositories
```

- [ ] **Step 5: Fix the two files that referenced the old `-tauri` repository path directly**

`src/app-tauri/TauriApp.tsx:7` — change:
```typescript
import { createSyncOrchestrator } from "@/data/repositories-tauri/syncOrchestrator";
```
to:
```typescript
import { createSyncOrchestrator } from "@/data/repositories/syncOrchestrator";
```

`src/auth-tauri/AuthProvider.tsx:3` — change:
```typescript
import { devicesRepo } from "@/data/repositories-tauri/devices";
```
to:
```typescript
import { devicesRepo } from "@/data/repositories/devices";
```

- [ ] **Step 6: Remove the 11 repository alias entries from `vite.config.ts`**

Delete every alias object whose `find` starts with `"@/data/repositories/"` (categories, products, customers, payments, ledger, sales, settings, users, summaries, suppliers, purchases) from the `isTauriTarget ? [...] : []` array, along with their explanatory comments. Leave the `isTauriTarget` variable, the two auth-related alias entries, the `{ find: "@", replacement: ... }` entry, and the `server`/`appType` block untouched for now — those are handled in Tasks 2 and 3.

- [ ] **Step 7: Remove the now-pointless redirect mocks from `src/app-tauri/TauriApp.test.tsx`**

Delete lines 11–21 entirely (all 11 `vi.mock("@/data/repositories/X", async () => await import("@/data/repositories-tauri/X"));` lines) — after Step 4, `@/data/repositories/X` unconditionally *is* the Tauri implementation, so no redirect is needed even in this test file.

- [ ] **Step 8: Remove the matching redirect mocks from the 7 feature test files**

Delete only the specific lines shown — nothing else in these files changes:

`src/features/categories/CategoryFormDialog.test.tsx:11`:
```typescript
vi.mock("@/data/repositories/categories", async () => await import("@/data/repositories-tauri/categories"));
```

`src/features/customers/CustomerFormDialog.test.tsx:11`:
```typescript
vi.mock("@/data/repositories/customers", async () => await import("@/data/repositories-tauri/customers"));
```

`src/features/customers/CustomersPage.test.tsx:10-12` (all three lines):
```typescript
vi.mock("@/data/repositories/customers", async () => await import("@/data/repositories-tauri/customers"));
vi.mock("@/data/repositories/payments", async () => await import("@/data/repositories-tauri/payments"));
vi.mock("@/data/repositories/ledger", async () => await import("@/data/repositories-tauri/ledger"));
```

`src/features/customers/ReceivePaymentDialog.test.tsx:9`:
```typescript
vi.mock("@/data/repositories/payments", async () => await import("@/data/repositories-tauri/payments"));
```

`src/features/products/ProductFormDialog.test.tsx:22`:
```typescript
vi.mock("@/data/repositories/products", async () => await import("@/data/repositories-tauri/products"));
```

`src/features/products/StockAdjustDialog.test.tsx:9`:
```typescript
vi.mock("@/data/repositories/products", async () => await import("@/data/repositories-tauri/products"));
```

`src/features/purchases/PurchaseFormDialog.test.tsx:30` (only this line — lines 27-28 in this same file are unrelated, purpose-built mocks with no Firebase/Tauri redirect pattern and must NOT be touched):
```typescript
vi.mock("@/data/repositories/products", async () => await import("@/data/repositories-tauri/products"));
```

- [ ] **Step 9: Verify**

```bash
npx tsc -b --noEmit
npm test
```

Expected: `tsc` clean, `npm test` passes with the same counts as before this task (no test was deleted, only import redirects removed — every test still exercises the same, now-unconditionally-Tauri repos).

- [ ] **Step 10: Commit**

```bash
git add -A
git commit -m "refactor: consolidate data-repository layer, delete Firebase repos"
```

---

### Task 2: Consolidate the auth layer

**Files:**
- Delete: `src/auth/AuthProvider.tsx`, `src/auth/AuthProvider.test.tsx`
- Rename (git mv): `src/auth-tauri/AuthProvider.tsx` → `src/auth/AuthProvider.tsx`, `src/auth-tauri/AuthProvider.test.tsx` → `src/auth/AuthProvider.test.tsx`
- Delete: `src/app-tauri/tauriAlias.test.tsx`
- Modify: `src/app-tauri/TauriApp.tsx`, `src/app-tauri/TauriLayout.tsx` (import path only)
- Modify: `src/app-tauri/TauriApp.test.tsx` (fix one import, remove the auth redirect mock)
- Modify: `vite.config.ts` (remove the 2 auth alias entries)

**Interfaces:**
- Consumes: nothing new from Task 1.
- Produces: `src/auth/AuthProvider.tsx` at the path every existing `@/auth/AuthProvider` and relative `./AuthProvider` import already uses — **zero changes needed** in `LoginPage.tsx`, `RequireRole.tsx`, or any `src/features/*` file that reads `useAuth`.

- [ ] **Step 1: Delete the Firebase auth provider**

```bash
git rm src/auth/AuthProvider.tsx src/auth/AuthProvider.test.tsx
```

- [ ] **Step 2: Move the Tauri auth provider into its place**

```bash
git mv src/auth-tauri/AuthProvider.tsx src/auth/AuthProvider.tsx
git mv src/auth-tauri/AuthProvider.test.tsx src/auth/AuthProvider.test.tsx
```

(`src/auth-tauri/` is now empty and will be removed by git automatically once it has no tracked files; if it still shows up as an empty directory afterward, that's a filesystem artifact only — git doesn't track empty directories.)

- [ ] **Step 3: Fix the two files that referenced `@/auth-tauri/AuthProvider` directly**

`src/app-tauri/TauriApp.tsx:4` — change:
```typescript
import { AuthProvider } from "@/auth-tauri/AuthProvider";
```
to:
```typescript
import { AuthProvider } from "@/auth/AuthProvider";
```

`src/app-tauri/TauriLayout.tsx:3` — change:
```typescript
import { useAuth } from "@/auth-tauri/AuthProvider";
```
to:
```typescript
import { useAuth } from "@/auth/AuthProvider";
```

- [ ] **Step 4: Fix `src/app-tauri/TauriApp.test.tsx` and delete its now-obsolete alias-regression mock**

Change line 7 from:
```typescript
import { AuthProvider } from "@/auth-tauri/AuthProvider";
```
to:
```typescript
import { AuthProvider } from "@/auth/AuthProvider";
```

Delete lines 22–38 entirely — the comment block explaining why `@/auth/AuthProvider` needed redirecting, plus the mock itself:
```typescript
// ProductsPage.tsx and ReceivePaymentDialog.tsx (both real, unmodified feature
// code rendered via CategoriesPage/ProductsPage/CustomersPage below) import
// `useAuth` from "@/auth/AuthProvider" -- the Firebase-backed module -- for
// isAdmin/uid. In the real Tauri build this gets redirected to
// src/auth-tauri/AuthProvider.tsx by vite.config.ts's `NOVAPOS_TARGET=tauri`
// alias, but that alias is only active for the `dev:tauri`/`build:tauri`
// scripts -- never for `vitest run` (the plain `test` script never sets that
// env var) -- so without this mock, mounting /products or /customers here
// would call the real src/auth/AuthProvider.tsx's useAuth(), which throws
// "useAuth outside AuthProvider" (this test tree only wraps in
// auth-tauri/AuthProvider's <AuthProvider>, a different Context object) and,
// separately, that module also unconditionally calls firebase/app's
// initializeApp() at import time, which this test has no business loading.
// Mocking by resolved module id (Vitest, unlike Vite's own alias, matches
// this way) also covers LoginPage.tsx/RequireRole.tsx's `./AuthProvider`
// relative import, since it resolves to the same file.
vi.mock("@/auth/AuthProvider", async () => await import("@/auth-tauri/AuthProvider"));
```
(leave the blank line that follows, before `const SEEDED_USER = {`)

- [ ] **Step 5: Delete the alias-regression test file**

```bash
git rm src/app-tauri/tauriAlias.test.tsx
```
Its entire purpose was regression-testing the `./AuthProvider` alias this task removes — once the alias is gone, the test proves nothing (it would `describe.skipIf` itself out under the plain `npm test` run anyway, and there's no `test:tauri`/`NOVAPOS_TARGET` path left to ever un-skip it).

- [ ] **Step 6: Remove the 2 auth alias entries from `vite.config.ts`**

Delete the `{ find: "@/auth/AuthProvider", replacement: ... }` and `{ find: "./AuthProvider", replacement: ... }` entries (and their explanatory comments) from the `isTauriTarget ? [...] : []` array. After this step, that array's only remaining content is `{ find: "@", replacement: path.resolve(__dirname, "src") }`, sitting outside the conditional — meaning the conditional array is now empty. Leave the `isTauriTarget` variable and the `server`/`appType` block for Task 3.

- [ ] **Step 7: Verify**

```bash
npx tsc -b --noEmit
npm test
```

Expected: `tsc` clean. `npm test` passes with one fewer test file than before this task (`tauriAlias.test.tsx` deleted, which contributed 0 or 1 passing test depending on whether `NOVAPOS_TARGET` was set — under plain `npm test` it always self-skipped, so the total passing-test count is unaffected; only the file count in the summary drops by one).

- [ ] **Step 8: Commit**

```bash
git add -A
git commit -m "refactor: consolidate auth layer, delete Firebase AuthProvider"
```

---

### Task 3: Consolidate the app layer, finish removing the alias mechanism

**Files:**
- Delete: `src/app/ErrorBoundary.tsx`, `src/app/Layout.tsx`, `src/app/OnlineIndicator.tsx`, `src/app/nav.ts`, `src/app/router.tsx`
- Rename (git mv) and rewrite: `src/app-tauri/TauriApp.tsx` → `src/app/App.tsx`, `src/app-tauri/TauriLayout.tsx` → `src/app/Layout.tsx`, `src/app-tauri/TauriApp.test.tsx` → `src/app/App.test.tsx`, `src/app-tauri/main.tsx` → `src/app/main.tsx`
- Modify: `tauri.html`
- Modify: `vite.config.ts` (remove the `isTauriTarget` conditional entirely)

**Interfaces:**
- Consumes: `src/auth/AuthProvider.tsx` from Task 2, `src/data/repositories/*` from Task 1.
- Produces: `App` (function, was `TauriApp`), `appRoutes` (was `tauriRoutes`) from `src/app/App.tsx`; `Layout` (function, was `TauriLayout`) from `src/app/Layout.tsx`.

- [ ] **Step 1: Delete the Firebase web app's own app-layer files**

```bash
git rm src/app/ErrorBoundary.tsx src/app/Layout.tsx src/app/OnlineIndicator.tsx src/app/nav.ts src/app/router.tsx
```

(Confirmed zero external references to any of these five outside `src/main.tsx`, which is deleted in Task 4.)

- [ ] **Step 2: Move and rewrite `TauriLayout.tsx` → `Layout.tsx`**

```bash
git mv src/app-tauri/TauriLayout.tsx src/app/Layout.tsx
```

Replace its full contents with:

```tsx
import { Outlet, useLocation, useNavigate } from "react-router-dom";
import { RequireAuth } from "@/auth/RequireRole";
import { useAuth } from "@/auth/AuthProvider";

const ROUTES = [
  { path: "/dashboard", label: "Dashboard", adminOnly: false },
  { path: "/categories", label: "Categories", adminOnly: true },
  { path: "/products", label: "Products", adminOnly: false },
  { path: "/customers", label: "Customers", adminOnly: false },
  { path: "/pos", label: "POS", adminOnly: false },
  { path: "/invoices", label: "Invoices", adminOnly: false },
  { path: "/suppliers", label: "Suppliers", adminOnly: true },
  { path: "/purchases", label: "Purchases", adminOnly: true },
  { path: "/reports", label: "Reports", adminOnly: true },
  { path: "/settings", label: "Settings", adminOnly: true },
] as const;

// Admin-only entries are filtered out for non-admin users. Route-level
// enforcement (RequireRole, in App.tsx) is what actually blocks direct
// navigation to a hidden path -- this filter only controls what's visibly
// clickable.
function Nav() {
  const location = useLocation();
  const navigate = useNavigate();
  const { isAdmin } = useAuth();
  return (
    <nav style={{ display: "flex", gap: "0.5rem", padding: "0.5rem 0" }}>
      {ROUTES.filter((route) => !route.adminOnly || isAdmin).map((route) => (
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

export function Layout() {
  return (
    <RequireAuth>
      <Nav />
      <Outlet />
    </RequireAuth>
  );
}
```

- [ ] **Step 3: Move and rewrite `TauriApp.tsx` → `App.tsx`**

```bash
git mv src/app-tauri/TauriApp.tsx src/app/App.tsx
```

Replace its full contents with:

```tsx
import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createHashRouter, Navigate, RouterProvider, type RouteObject } from "react-router-dom";
import { AuthProvider } from "@/auth/AuthProvider";
import { RequireRole } from "@/auth/RequireRole";
import LoginPage from "@/auth/LoginPage";
import { createSyncOrchestrator } from "@/data/repositories/syncOrchestrator";
import { Layout } from "./Layout";
import DashboardPage from "@/features/dashboard/DashboardPage";
import CategoriesPage from "@/features/categories/CategoriesPage";
import ProductsPage from "@/features/products/ProductsPage";
import CustomersPage from "@/features/customers/CustomersPage";
import PosPage from "@/features/pos/PosPage";
import InvoicesPage from "@/features/invoices/InvoicesPage";
import SuppliersPage from "@/features/suppliers/SuppliersPage";
import PurchasesPage from "@/features/purchases/PurchasesPage";
import ReportsPage from "@/features/reports/ReportsPage";
import SettingsPage from "@/features/settings/SettingsPage";

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

// Exported (not just used inline below) so tests can build their own
// `createMemoryRouter(appRoutes, { initialEntries: [...] })` with a
// controlled starting URL -- createHashRouter reads window.location.hash
// directly, which isn't test-controllable the same way.
export const appRoutes: RouteObject[] = [
  { path: "/login", element: <LoginPage /> },
  {
    element: <Layout />,
    children: [
      { index: true, element: <Navigate to="/dashboard" replace /> },
      { path: "/dashboard", element: <DashboardPage /> },
      {
        path: "/categories",
        element: (
          <RequireRole role="admin">
            <CategoriesPage />
          </RequireRole>
        ),
      },
      { path: "/products", element: <ProductsPage /> },
      { path: "/customers", element: <CustomersPage /> },
      { path: "/pos", element: <PosPage /> },
      { path: "/invoices", element: <InvoicesPage /> },
      {
        path: "/suppliers",
        element: (
          <RequireRole role="admin">
            <SuppliersPage />
          </RequireRole>
        ),
      },
      {
        path: "/purchases",
        element: (
          <RequireRole role="admin">
            <PurchasesPage />
          </RequireRole>
        ),
      },
      {
        path: "/reports",
        element: (
          <RequireRole role="admin">
            <ReportsPage />
          </RequireRole>
        ),
      },
      {
        path: "/settings",
        element: (
          <RequireRole role="admin">
            <SettingsPage />
          </RequireRole>
        ),
      },
    ],
  },
];

const router = createHashRouter(appRoutes);

// The sync loop starts on app launch regardless of auth state, so data is
// already syncing by the time a user does sign in, rather than waiting an
// extra cycle after login.
function SyncLifecycle() {
  useEffect(() => {
    const orchestrator = createSyncOrchestrator();
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);
  return null;
}

export function App() {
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

- [ ] **Step 4: Move and rewrite `main.tsx`**

```bash
git mv src/app-tauri/main.tsx src/app/main.tsx
```

Replace its full contents with:

```tsx
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "@/index.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
```

- [ ] **Step 5: Move and rewrite `TauriApp.test.tsx`**

```bash
git mv src/app-tauri/TauriApp.test.tsx src/app/App.test.tsx
```

Replace only lines 1–74 (everything from the top of the file through the `describe(` line) with:

```tsx
import { describe, it, expect, vi, beforeEach, beforeAll } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createMemoryRouter, RouterProvider } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { appRoutes } from "./App";
import { AuthProvider } from "@/auth/AuthProvider";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const SEEDED_USER = {
  id: "11111111-1111-1111-1111-111111111111",
  name: "Admin",
  role: "admin" as const,
  active: true,
};

const SEEDED_CASHIER = {
  id: "22222222-2222-2222-2222-222222222222",
  name: "Cashier",
  role: "cashier" as const,
  active: true,
};

function renderAt(initialPath: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createMemoryRouter(appRoutes, { initialEntries: [initialPath] });
  // `appRoutes` is just the route tree -- App.tsx itself is what wraps
  // <RouterProvider> in <AuthProvider> (see App.tsx's `App()`). Since this
  // test builds its own RouterProvider directly around `appRoutes` (to get
  // a test-controllable `initialEntries`, per the comment on `appRoutes`'s
  // export), it has to reproduce that same wrapping here, or every route
  // under it sees `useAuth()` with no Provider above it at all and throws
  // "useAuth outside AuthProvider".
  render(
    <QueryClientProvider client={qc}>
      <AuthProvider>
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>,
  );
  return router;
}

describe("App routing", () => {
```

Every line from `beforeAll(() => {` (originally line 79) through the file's final `});` (originally line 395) stays **byte-for-byte identical** — none of the actual test bodies reference `Tauri`/`tauriRoutes`/`-tauri` anywhere (confirmed by grep before writing this plan).

- [ ] **Step 6: Delete the now-empty `src/app-tauri/` directory tracking**

```bash
git status
```

Confirm no files remain under `src/app-tauri/` in `git status` output (git doesn't track empty directories, so no explicit removal command is needed — this step is just a verification that Steps 2–5 moved everything).

- [ ] **Step 7: Update `tauri.html`'s script reference**

Change:
```html
<script type="module" src="/src/app-tauri/main.tsx"></script>
```
to:
```html
<script type="module" src="/src/app/main.tsx"></script>
```

- [ ] **Step 8: Remove the `isTauriTarget` conditional entirely from `vite.config.ts`**

By this point, the array that used to be `isTauriTarget ? [ ...11 repo aliases, ...2 auth aliases ] : []` has had all 13 entries removed by Tasks 1–2, leaving only the always-present `{ find: "@", replacement: ... }` entry as a sibling. Replace the whole `resolve.alias` block:

```typescript
resolve: {
  alias: [
    ...(isTauriTarget
      ? []
      : []),
    { find: "@", replacement: path.resolve(__dirname, "src") },
  ],
},
```

with:

```typescript
resolve: {
  alias: [{ find: "@", replacement: path.resolve(__dirname, "src") }],
},
```

Delete the `const isTauriTarget = process.env.NOVAPOS_TARGET === "tauri";` line and its long explanatory comment above it (the comment describes exactly the mechanism this whole plan removes).

Change the `server`/`appType` block from:
```typescript
...(isTauriTarget ? { server: { port: 5199, strictPort: true }, appType: "mpa" as const } : {}),
```
to an unconditional:
```typescript
server: { port: 5199, strictPort: true },
appType: "mpa" as const,
```
(Leave `appType: "mpa"` in place even though `index.html` — the original reason it was needed — isn't deleted until Task 4. `"mpa"` mode with a single remaining HTML entry point is harmless and correct either way; removing it is optional tidiness this plan doesn't need to chase.)

- [ ] **Step 9: Verify**

```bash
npx tsc -b --noEmit
npm run dev:tauri
```

For the second command: confirm Vite starts cleanly on port 5199 with no resolution errors, then stop it (Ctrl-C or kill the process) — a full `npm run desktop:dev` boot check happens in Task 5, this is just confirming Vite itself (not yet the Rust side) resolves every import correctly post-rename.

```bash
npm test
```

Expected: `tsc` clean, `npm run dev:tauri` boots without alias-resolution errors, `npm test` passes with the same test count as after Task 2 (only file renames happened, no test added or removed).

- [ ] **Step 10: Commit**

```bash
git add -A
git commit -m "refactor: consolidate app layer, remove the NOVAPOS_TARGET alias mechanism"
```

---

### Task 4: Delete remaining Firebase-only files, config, and tooling

**Files:**
- Delete: `src/data/firebase.ts`, `src/data/firebase.test.ts`, `src/main.tsx`, `index.html`, `public/favicon.svg`, `.firebaserc`, `firebase.json`, `firebase/` (whole directory), `.env.development`, `.env.test`, `.env.production`, `.env.production.example`, `e2e/` (whole directory), `playwright.config.ts`, `scripts/seed.mjs`, `tests/` (whole directory), `dist/`, `test-results/`
- Modify: `.gitignore`, `package.json`, `src-tauri/tauri.conf.json`

**Interfaces:**
- Consumes: nothing from Tasks 1–3 (this task's deletions are independent of the rename work — nothing in the surviving Tauri code ever referenced any of these files).

- [ ] **Step 1: Delete the remaining Firebase source files**

```bash
git rm src/data/firebase.ts src/data/firebase.test.ts src/main.tsx index.html public/favicon.svg
```

- [ ] **Step 2: Delete Firebase project config**

```bash
git rm .firebaserc firebase.json
git rm -r firebase
```

- [ ] **Step 3: Delete Firebase/emulator environment files**

```bash
git rm .env.development .env.test .env.production .env.production.example
```

(`src-tauri/.env`/`.env.example` are a separate, unrelated config surface — not touched.)

- [ ] **Step 4: Delete the e2e suite and its seed script**

```bash
git rm -r e2e
git rm playwright.config.ts scripts/seed.mjs
```

- [ ] **Step 5: Delete the Firestore rules-testing suite**

```bash
git rm -r tests
```

- [ ] **Step 6: Clean up stale build/test output directories**

```bash
git rm -r --cached dist test-results 2>/dev/null || true
rm -rf dist test-results
```

(These are build artifacts; the `--cached` removal only matters if either was accidentally committed — if `git rm -r --cached` reports nothing to remove, that's expected and fine, the `|| true` keeps the step from failing either way.)

- [ ] **Step 7: Clean up `.gitignore`'s Firebase section**

Remove the `.firebase/`, `firebase-debug.log`, `firebase-debug.*.log` lines and the `# Firebase` heading above them.

- [ ] **Step 8: Update `package.json`**

Remove these dependencies from `dependencies`:
```json
"firebase": "^12.16.0",
```

Remove these dependencies from `devDependencies`:
```json
"@firebase/rules-unit-testing": "^5.0.1",
"@playwright/test": "^1.61.1",
"concurrently": "^9.2.4",
"cross-env": "^10.1.0",
"firebase-tools": "^15.24.0",
"wait-on": "^9.0.10",
```

Replace the full `scripts` block:

```json
  "scripts": {
    "dev": "vite",
    "build": "tsc -b && vite build",
    "test": "vitest run",
    "test:watch": "vitest",
    "lint": "oxlint",
    "format": "prettier --write .",
    "tauri": "tauri",
    "desktop:dev": "tauri dev",
    "desktop:build": "tauri build"
  },
```

(`dev:tauri`/`build:tauri` are renamed to plain `dev`/`build` — no more `cross-env NOVAPOS_TARGET=tauri` prefix needed, since `vite.config.ts` no longer branches on that variable. `preview`, `test:tauri`, `test:int`, `test:rules`, `emulators`, `dev:emu`, `seed`, `dev:e2e`, `e2e`, `e2e:ui`, `deploy` are all removed — each either served the deleted web app, deleted Firebase tooling, or (`test:tauri`) is now redundant with the plain `test` script, which already covers `src/app/*.test.tsx` unconditionally.)

- [ ] **Step 9: Update `src-tauri/tauri.conf.json` to match the renamed scripts**

Change:
```json
"beforeDevCommand": "npm run dev:tauri",
"beforeBuildCommand": "npm run build:tauri",
```
to:
```json
"beforeDevCommand": "npm run dev",
"beforeBuildCommand": "npm run build",
```

(`devUrl`/`frontendDist` are untouched — those don't reference script names.)

- [ ] **Step 10: Reinstall to sync the lockfile**

```bash
npm install
```

Expected: `package-lock.json` updates to drop the removed dependencies' entries; no errors.

- [ ] **Step 11: Verify**

```bash
npx tsc -b --noEmit
npm test
npm run lint
```

Expected: all three clean. `npm test` count matches the end of Task 3 (this task deleted zero test files that were still running — `firebase.test.ts` was already excluded from `src/**/*.test.{ts,tsx}`'s effective coverage the moment `firebase.ts` itself was still present but now both are gone together, net zero change to what `npm test` was actually exercising post-Task-3, since neither file was ever part of the Tauri-only surface `npm test` already covered after Task 1).

- [ ] **Step 12: Commit**

```bash
git add -A
git commit -m "chore: delete remaining Firebase config, tooling, and dependencies"
```

---

### Task 5: Final verification sweep

**Files:** none (verification only — this task should require zero further code changes if Tasks 1–4 were done correctly; if it finds something, fix it here and note the fix in the report).

**Interfaces:** none.

- [ ] **Step 1: Grep for orphaned references**

```bash
grep -rn "firebase\|Firestore" --include="*.ts" --include="*.tsx" --include="*.json" --include="*.html" src/ *.ts *.json *.html 2>/dev/null | grep -v "src-tauri/"
```

Expected: no output (or only matches inside `docs/superpowers/specs/2026-07-22-novapos-postgres-migration-design.md`-style historical docs, which are explicitly out of scope per the design spec's §7 and should not appear in this `src/`-scoped grep anyway).

```bash
grep -rln "repositories-tauri\|auth-tauri\|app-tauri\|NOVAPOS_TARGET" src/ vite.config.ts tauri.html package.json src-tauri/tauri.conf.json 2>/dev/null
```

Expected: no output. If either grep finds something, investigate and fix it directly in this task, then re-run both greps to confirm clean.

- [ ] **Step 2: Full test and typecheck sweep**

```bash
npx tsc -b --noEmit
npm test
npm run lint
```

Expected: all clean, matching Task 4's final counts.

- [ ] **Step 3: Rust no-regression check**

```bash
cd src-tauri
cargo test --lib -- --test-threads=1
```

Expected: same pass count as before this plan started (this whole plan touches zero Rust code) — all passing, no failures.

- [ ] **Step 4: Manual boot verification**

```bash
cd ..
npm run desktop:dev
```

Manually confirm: Vite starts on port 5199, the Rust side compiles, the Tauri window process launches, no errors in the log. Be honest in the report about what could and couldn't be click-through verified (no GUI-automation tool available) — this project's established discipline. Stop the process afterward and confirm no orphaned `novapos-desktop.exe`/related process remains.

- [ ] **Step 5: Confirm the deletion actually happened**

```bash
git log --oneline -6
git diff --stat 3bbaa30..HEAD -- src/data/repositories src/auth src/app 2>/dev/null | tail -5
find src/ -iname "*tauri*" -o -iname "firebase*" 2>/dev/null
```

The `find` command's expected output: only genuinely-Tauri-specific files that were never meant to be renamed (e.g. anything under `src-tauri/` itself is outside this glob since the search is scoped to `src/`, but double check nothing under plain `src/` still has "tauri" in a filename apart from intentional exceptions — there should be none left, since `app-tauri`/`auth-tauri`/`repositories-tauri` are all fully renamed away by this point).

- [ ] **Step 6: Write the final report**

No commit needed for this task (verification-only) unless Step 1 found something to fix, in which case commit that fix with a message describing exactly what was found and corrected.

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review (most capable model) before considering this cleanup complete. Specifically re-verify, across task boundaries:
- Every one of the 47 files that imported `WithId`/`Page`/`Cursor`/`Watcher`/`Unsubscribe` from `@/data/repositories/helpers` before this plan started still resolves correctly — spot-check a sample from `src/features/*` directly, don't just trust `tsc` (a stale cached build could theoretically mask a resolution issue `tsc -b`'s incremental mode might not catch on every environment — a clean `rm -rf` of TypeScript's build info and a fresh `tsc -b --noEmit` run is worth doing once here).
- `src/auth/LoginPage.tsx` and `src/auth/RequireRole.tsx` are confirmed byte-for-byte unmodified across the whole plan (`git diff 3bbaa30..HEAD -- src/auth/LoginPage.tsx src/auth/RequireRole.tsx` should be empty).
- No file under `src/features/*`, `src/domain/*`, `src/ui/*`, `src/invoicing/*` has any diff at all (`git diff 3bbaa30..HEAD --stat -- src/features src/domain src/ui src/invoicing` should be empty except for the 7 specific test files' `vi.mock` line removals from Task 1, which should be minimal 1-3-line diffs each).
- `npm run dev`/`npm run build` (the renamed former `:tauri` scripts) and `npm run desktop:dev`/`desktop:build` all still work — confirm `tauri.conf.json`'s updated script references are correct by reading the file directly, not just trusting Task 4's own report.
- The two deliberately-deferred items (session revocation, Tauri e2e coverage) are not silently expected anywhere else in the docs/specs — a final grep of `docs/superpowers/` for any other reference assuming Firebase still exists would be worth a quick check, though out of scope to fix if found (just flag it).
