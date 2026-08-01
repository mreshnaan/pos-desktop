# NovaPOS Tauri Desktop — Reports Phase Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port the Reports page to the Tauri desktop app, reusing `src/features/reports/*` unmodified, and add role-based route gating to the Tauri router (retroactively applied to every route the real Firebase app already restricts to admins), closing a pre-existing gap discovered while scoping this phase.

**Architecture:** A new local SQLite `users` mirror table + `pull_users` sync function (read-only — no local writes to `users` exist until a future Users-admin phase), a thin `list_users` Rust read command backed by that mirror, a real `usersRepo.watchAll` implementation in the Tauri TS repo layer (following the established `categories.ts` pub-sub-over-one-shot-invoke pattern), and `RequireRole`-based gating wired into the Tauri router — `RequireRole` itself needs no changes, since its `useAuth` import already resolves correctly in the Tauri build via the existing Vite alias.

**Tech Stack:** Rust (sqlx, Tauri commands), SQLite + Postgres (dual-migration sync pattern), React + react-router-dom, Vitest.

## Global Constraints

- `password_hash` and `email` are never mirrored to local SQLite — Postgres remains the sole store for credentials; only `id, name, role, active, updated_at` are mirrored (design spec §3).
- No `push_users_upsert` and no `("users", "upsert")` dispatch arm in `do_drain_and_push` — nothing in this phase writes to `users`; that's future Users-admin-phase scope. Do not add a push path with no caller.
- `list_users` reads local SQLite (not Postgres directly), matching every other Reports-feeding command's offline-capable pattern — this is a deliberate deviation from how `login` works (direct Postgres), not an oversight (design spec §3).
- `list_users` has no server-side role/auth enforcement, consistent with every other command in this codebase — authorization is UI-level (`RequireRole`) only (design spec §5).
- Role gating applies to exactly the four paths `src/app/nav.ts` marks `adminOnly: true`: `/categories`, `/suppliers`, `/purchases`, `/reports`. `/dashboard`, `/products`, `/customers`, `/pos`, `/invoices` stay ungated. `/settings` is not wired in this phase — nothing to gate there yet.
- `RequireRole`/`RequireAuth` (`src/auth/RequireRole.tsx`) are real, unmodified, shared code — do not edit them. Only Tauri-specific files (`TauriApp.tsx`, `TauriLayout.tsx`) change.
- `ReportsPage` and all its child components (`SummaryCards`, `TopProductsTable`, `CashierBreakdownTable`, `DuesTable`, `StockValuationTable`, `reportMath.ts`) are real, unmodified, shared feature code — do not edit them.

---

### Task 1: Local `users` mirror table + `pull_users` sync

**Files:**
- Create: `src-tauri/migrations/sqlite/0012_users.sql`
- Modify: `src-tauri/src/commands/sync.rs`
- Modify: `src-tauri/src/db.rs`

**Interfaces:**
- Produces: local SQLite table `users(id text PRIMARY KEY, name text NOT NULL, role text NOT NULL, active integer NOT NULL DEFAULT 1, updated_at text NOT NULL)`; `async fn pull_users(local: &SqlitePool, remote: &PgPool) -> Result<usize, String>`, wired into `do_pull_and_apply`.

- [ ] **Step 1: Create the SQLite migration**

```sql
-- src-tauri/migrations/sqlite/0012_users.sql
CREATE TABLE users (
  id text PRIMARY KEY,
  name text NOT NULL,
  role text NOT NULL,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);
```

No Postgres migration — the Postgres `users` table already exists (`postgres/0001_init.sql`), unchanged by this phase.

- [ ] **Step 2: Add the cursor constant**

In `src-tauri/src/commands/sync.rs`, add to the existing block of cursor constants (currently ending with `PURCHASES_CURSOR_KEY` at line 14):

```rust
const USERS_CURSOR_KEY: &str = "users_last_pulled_at";
```

- [ ] **Step 3: Add `pull_users`**

Add after `pull_suppliers` (which ends around line 1713, right before the `PurchaseLinePullRow` struct). This mirrors `pull_suppliers`'s exact structure — cursor read with self-healing on a malformed stored value, last-write-wins per row with self-healing on a malformed local row's `updated_at`, cursor advanced to the max `updated_at` seen — with `phone`/`address` replaced by `role`, and no separate authoritative-total column (same shape reasoning as `pull_suppliers` vs. `pull_customers`):

```rust
#[derive(Debug, sqlx::FromRow)]
struct UserPullRow {
    id: String,
    name: String,
    role: String,
    active: bool,
    updated_at: DateTime<Utc>,
}

// Mirrors pull_suppliers's exact structure. Read-only: no push_users_upsert
// exists (see this plan's Global Constraints) since nothing in this phase
// writes to users -- a future Users-admin phase will add writes and their
// own sync, at which point this pull function does not need to change.
async fn pull_users(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(USERS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_users: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<UserPullRow> = sqlx::query_as(
        "SELECT id::text, name, role, active, updated_at
         FROM users WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.updated_at > latest {
            latest = row.updated_at;
        }

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM users WHERE id = ?")
            .bind(&row.id)
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_users: local row {} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal",
                        row.id
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO users (id, name, role, active, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, role = excluded.role,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.name)
        .bind(&row.role)
        .bind(row.active)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(USERS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
```

- [ ] **Step 4: Wire `pull_users` into `do_pull_and_apply`**

In `do_pull_and_apply` (`sync.rs`, the block currently ending `total_applied += pull_purchases(local, remote).await?;` around line 788), add:

```rust
    total_applied += pull_users(local, remote).await?;
```

- [ ] **Step 5: Add the regression test**

Add to `mod sync_tests`, after `pull_and_apply_brings_a_remote_only_supplier_into_local_sqlite`. Uses the existing `insert_test_user`/`cleanup_user` helpers (already in this file, used by other tests to satisfy FK constraints) — `insert_test_user` inserts a row with `name = 'Test User', role = 'admin', active = true`:

```rust
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_user_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    let user_id = insert_test_user(&remote, "pull-users-remote-only-test@example.com").await;

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name, role, active): (String, String, bool) =
        sqlx::query_as("SELECT name, role, active FROM users WHERE id = ?")
            .bind(&user_id)
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(name, "Test User");
    assert_eq!(role, "admin");
    assert!(active);

    cleanup_user(&remote, &user_id).await;
}
```

- [ ] **Step 6: Update the four table-list regression tests in `db.rs`**

Add `"users"` to the end of the SQLite table vectors (alphabetically last: `sync_state` < `users`) in `migrations_create_the_expected_tables` and `local_migrations_include_customers_payments_and_ledger`:

```rust
vec![
    "categories", "customers", "devices", "ledger", "outbox", "payments",
    "products", "purchase_lines", "purchases", "sale_lines", "sales",
    "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
    "suppliers", "sync_state", "users",
]
```

The two Postgres table-list tests (`remote_pool_migrates_the_expected_tables`, `remote_migrations_include_customers_payments_and_ledger`) already include `"users"` — no change needed there, since the Postgres `users` table already existed before this phase.

- [ ] **Step 7: Run the tests**

```bash
cd src-tauri
cargo test db::tests -- --nocapture --test-threads=1
cargo test commands::sync::sync_tests -- --nocapture --test-threads=1
```

Expected: all pass, including the new `pull_and_apply_brings_a_remote_only_user_into_local_sqlite` test and the two updated `db::tests` table-list tests.

- [ ] **Step 8: Commit**

```bash
git add src-tauri/migrations/sqlite/0012_users.sql src-tauri/src/commands/sync.rs src-tauri/src/db.rs
git commit -m "feat(desktop): local users mirror table + pull_users sync"
```

---

### Task 2: `list_users` read command

**Files:**
- Modify: `src-tauri/src/models.rs`
- Create: `src-tauri/src/commands/users.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: the local `users` table from Task 1.
- Produces: `#[tauri::command] pub async fn list_users(pool: State<'_, SqlitePool>) -> Result<Vec<User>, String>`; `pub(crate) async fn do_list_users(pool: &SqlitePool) -> Result<Vec<User>, String>`; `User { id: String, name: String, role: String, active: bool }` (serde `camelCase`, no field actually changes case since none contain underscores).

- [ ] **Step 1: Add the `User` struct**

Append to the end of `src-tauri/src/models.rs` (after `PurchaseWithLines`):

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub name: String,
    pub role: String,
    pub active: bool,
}
```

- [ ] **Step 2: Create `src-tauri/src/commands/users.rs`**

Returns every row regardless of `active` status — Reports needs to label historical sales by cashiers who may since be deactivated (design spec §5). No pagination (this table is always small). No server-side role enforcement (matches every other command in this codebase).

```rust
use crate::models::User;
use sqlx::SqlitePool;
use tauri::State;

pub(crate) async fn do_list_users(pool: &SqlitePool) -> Result<Vec<User>, String> {
    sqlx::query_as("SELECT id, name, role, active FROM users ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_users(pool: State<'_, SqlitePool>) -> Result<Vec<User>, String> {
    do_list_users(pool.inner()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    #[tokio::test]
    async fn list_users_returns_all_rows_including_inactive_ones() {
        let pool = setup_test_db().await;
        sqlx::query(
            "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u1', 'Alice', 'admin', 1, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u2', 'Bob', 'cashier', 0, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let users = do_list_users(&pool).await.unwrap();

        assert_eq!(users.len(), 2);
        assert!(users.iter().any(|u| u.name == "Alice" && u.role == "admin" && u.active));
        assert!(users.iter().any(|u| u.name == "Bob" && u.role == "cashier" && !u.active));
    }

    #[tokio::test]
    async fn list_users_returns_an_empty_vec_for_an_empty_table() {
        let pool = setup_test_db().await;

        let users = do_list_users(&pool).await.unwrap();

        assert!(users.is_empty());
    }
}
```

- [ ] **Step 3: Register the module**

In `src-tauri/src/commands/mod.rs`, add `pub mod users;` at the end (alphabetically last — `users` sorts after `sync`):

```rust
pub mod categories;
pub mod customers;
pub mod devices;
pub mod products;
pub mod purchases;
pub mod sales;
pub mod suppliers;
pub mod sync;
pub mod users;
```

- [ ] **Step 4: Register the command in `lib.rs`**

In `src-tauri/src/lib.rs`'s `tauri::generate_handler![...]` list, add `commands::users::list_users,` after `commands::purchases::record_purchase,` and before `commands::sync::drain_and_push,`:

```rust
            commands::purchases::list_purchases,
            commands::purchases::get_purchase,
            commands::purchases::record_purchase,
            commands::users::list_users,
            commands::sync::drain_and_push,
            commands::sync::pull_and_apply,
```

- [ ] **Step 5: Run the tests**

```bash
cd src-tauri
cargo test commands::users::tests -- --nocapture --test-threads=1
cargo build --lib
```

Expected: 2 passed, 0 failed. Build compiles clean.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/models.rs src-tauri/src/commands/users.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): list_users read command"
```

---

### Task 3: `usersRepo.watchAll` (Tauri TS repo)

**Files:**
- Modify: `src/data/repositories-tauri/users.ts`
- Create: `src/data/repositories-tauri/users.test.ts`

**Interfaces:**
- Consumes: the `list_users` Tauri command from Task 2, returning `{ id: string, name: string, role: "admin" | "cashier", active: boolean }[]`.
- Produces: `usersRepo.watchAll(cb: Watcher<UserDoc>): Unsubscribe` (real implementation, replacing the throwing-adjacent stub). `usersRepo.watch`, `.get`, `.save`, `.createWithAuth` remain the existing throwing stubs — untouched by this task.

No `vite.config.ts` change needed — `@/data/repositories/users` is already aliased to this file (added in a prior phase for `InvoiceFiltersBar.tsx`'s existing `watchAll` call).

- [ ] **Step 1: Replace `src/data/repositories-tauri/users.ts`'s `watchAll`**

Full new file contents. Mirrors `categories.ts`'s `listeners`/`refreshListeners` pub-sub-over-one-shot-invoke pattern — built now even though nothing calls `refreshListeners` yet in this phase (no writes to `users` exist), so a future Users-admin phase's `save`/`deactivate` doesn't have to remember to retrofit the fix for the stale-`watchAll`-after-mutation bug class already found once in this exact codebase (`categories.ts`'s own comments document that history):

```typescript
import type { UserDoc } from "@/data/schemas";
import type { Unsubscribe, Watcher, WithId } from "@/data/repositories/helpers";
import { invoke } from "@tauri-apps/api/core";

interface UserRustRow {
  id: string;
  name: string;
  role: "admin" | "cashier";
  active: boolean;
}

function toDoc(row: UserRustRow): WithId<UserDoc> {
  return { id: row.id, name: row.name, role: row.role, active: row.active };
}

// `invoke("list_users")` is a one-shot fetch, not a live subscription like
// the Firestore version's `onSnapshot`. Mirrors categories.ts's fix for the
// same gap: keep every registered `watchAll` callback in `listeners`, ready
// for a future save()/deactivate() (Users-admin phase, not yet built) to
// call refreshListeners() after its own invoke() succeeds. Nothing calls
// refreshListeners in this phase -- it exists so the next phase doesn't
// have to add this same fix again.
const listeners = new Set<(rows: WithId<UserDoc>[]) => void>();

function refreshListeners(): void {
  invoke<UserRustRow[]>("list_users")
    .then((rows) => {
      const mapped = rows.map(toDoc);
      listeners.forEach((cb) => cb(mapped));
    })
    .catch((error: unknown) => {
      console.error("usersRepo: refresh after mutation failed", error);
    });
}

export const usersRepo = {
  watchAll(cb: Watcher<UserDoc>): Unsubscribe {
    listeners.add(cb);
    invoke<UserRustRow[]>("list_users")
      .then((rows) => cb(rows.map(toDoc)))
      .catch((error: unknown) => {
        console.error("usersRepo.watchAll: list_users failed", error);
      });
    return () => {
      listeners.delete(cb);
    };
  },
  watch(_uid: string, _cb: (u: WithId<UserDoc> | null) => void): Unsubscribe {
    throw new Error("usersRepo.watch is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async get(_uid: string): Promise<WithId<UserDoc> | null> {
    throw new Error("usersRepo.get is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async save(_uid: string, _data: UserDoc): Promise<void> {
    throw new Error("usersRepo.save is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async createWithAuth(_email: string, _password: string, _data: UserDoc): Promise<void> {
    throw new Error("usersRepo.createWithAuth is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
};
```

`refreshListeners` is intentionally unused by anything in this task (no `eslint-disable` needed — it's `export`ed implicitly reachable dead code from the linter's perspective only if the linter flags unused non-exported functions; if `cargo`... — this is TypeScript, not Rust: if the linter flags `refreshListeners` as unused, that is expected and acceptable here per the Global Constraints' documented reasoning; do not delete it to silence a lint warning).

- [ ] **Step 2: Create `src/data/repositories-tauri/users.test.ts`**

Mirrors `categories.test.ts`'s `watchAll`-only tests (the re-broadcast-after-mutation tests from `categories.test.ts` don't apply here since no mutation exists in this phase):

```typescript
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { usersRepo } from "./users";

describe("usersRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchAll calls list_users and invokes the callback with the mapped rows", async () => {
    invokeMock.mockResolvedValue([
      { id: "u1", name: "Alice", role: "admin", active: true },
      { id: "u2", name: "Bob", role: "cashier", active: false },
    ]);
    const cb = vi.fn();

    usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("list_users");
    expect(cb).toHaveBeenCalledWith([
      { id: "u1", name: "Alice", role: "admin", active: true },
      { id: "u2", name: "Bob", role: "cashier", active: false },
    ]);
  });

  it("unsubscribe stops a callback from being tracked in listeners", async () => {
    invokeMock.mockResolvedValue([]);
    const cb = vi.fn();

    const unsubscribe = usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    unsubscribe();

    expect(cb).toHaveBeenCalledTimes(1);
  });

  it("watchAll does not throw an unhandled rejection when list_users fails", async () => {
    const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    invokeMock.mockRejectedValue(new Error("db unreachable"));
    const cb = vi.fn();

    usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).not.toHaveBeenCalled();
    expect(consoleErrorSpy).toHaveBeenCalled();
    consoleErrorSpy.mockRestore();
  });
});
```

- [ ] **Step 3: Run the tests**

```bash
npx vitest run src/data/repositories-tauri/users.test.ts
npx tsc -b --noEmit
```

Expected: 3 passed. `tsc` clean.

- [ ] **Step 4: Commit**

```bash
git add src/data/repositories-tauri/users.ts src/data/repositories-tauri/users.test.ts
git commit -m "feat(desktop): real usersRepo.watchAll backed by list_users"
```

---

### Task 4: Role gating + Reports route wiring + frontend tests

**Files:**
- Modify: `src/app-tauri/TauriLayout.tsx`
- Modify: `src/app-tauri/TauriApp.tsx`
- Modify: `src/app-tauri/TauriApp.test.tsx`

**Interfaces:**
- Consumes: `usersRepo.watchAll` (Task 3, via `ReportsPage`'s existing import — no change needed to `ReportsPage.tsx` itself), `ReportsPage` (real, unmodified, `@/features/reports/ReportsPage`), `RequireRole` (real, unmodified, `@/auth/RequireRole`), `useAuth` (real, unmodified, `@/auth-tauri/AuthProvider`, already exposes `isAdmin`).

- [ ] **Step 1: Add `adminOnly` to `TAURI_ROUTES` and filter the nav**

Full new contents of `src/app-tauri/TauriLayout.tsx`:

```tsx
import { Outlet, useLocation, useNavigate } from "react-router-dom";
import { RequireAuth } from "@/auth/RequireRole";
import { useAuth } from "@/auth-tauri/AuthProvider";

// adminOnly values copied verbatim from src/app/nav.ts (the real Firebase
// app's own nav list) for every path that exists in both.
const TAURI_ROUTES = [
  { path: "/dashboard", label: "Dashboard", adminOnly: false },
  { path: "/categories", label: "Categories", adminOnly: true },
  { path: "/products", label: "Products", adminOnly: false },
  { path: "/customers", label: "Customers", adminOnly: false },
  { path: "/pos", label: "POS", adminOnly: false },
  { path: "/invoices", label: "Invoices", adminOnly: false },
  { path: "/suppliers", label: "Suppliers", adminOnly: true },
  { path: "/purchases", label: "Purchases", adminOnly: true },
  { path: "/reports", label: "Reports", adminOnly: true },
] as const;

// Minimal, Tauri-only nav -- NOT a reuse of the real app's Layout.tsx/nav.ts,
// which also lists Settings (not wired in the Tauri build yet). Admin-only
// entries are filtered out for non-admin users, mirroring
// src/app/Layout.tsx's `NAV_ITEMS.filter((i) => !i.adminOnly || isAdmin)`
// exactly. Route-level enforcement (RequireRole, in TauriApp.tsx) is what
// actually blocks direct navigation to a hidden path -- this filter only
// controls what's visibly clickable.
function TauriNav() {
  const location = useLocation();
  const navigate = useNavigate();
  const { isAdmin } = useAuth();
  return (
    <nav style={{ display: "flex", gap: "0.5rem", padding: "0.5rem 0" }}>
      {TAURI_ROUTES.filter((route) => !route.adminOnly || isAdmin).map((route) => (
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

- [ ] **Step 2: Wrap admin-only routes in `RequireRole` and add `/reports`**

Full new contents of `src/app-tauri/TauriApp.tsx`:

```tsx
import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createHashRouter, Navigate, RouterProvider, type RouteObject } from "react-router-dom";
import { AuthProvider } from "@/auth-tauri/AuthProvider";
import { RequireRole } from "@/auth/RequireRole";
import LoginPage from "@/auth/LoginPage";
import { createSyncOrchestrator } from "@/data/repositories-tauri/syncOrchestrator";
import { TauriLayout } from "./TauriLayout";
import DashboardPage from "@/features/dashboard/DashboardPage";
import CategoriesPage from "@/features/categories/CategoriesPage";
import ProductsPage from "@/features/products/ProductsPage";
import CustomersPage from "@/features/customers/CustomersPage";
import PosPage from "@/features/pos/PosPage";
import InvoicesPage from "@/features/invoices/InvoicesPage";
import SuppliersPage from "@/features/suppliers/SuppliersPage";
import PurchasesPage from "@/features/purchases/PurchasesPage";
import ReportsPage from "@/features/reports/ReportsPage";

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

- [ ] **Step 3: Add `list_users` to the existing Invoices test's mock map**

`usersRepo.watchAll` is also called by `InvoiceFiltersBar.tsx` (already reachable via the existing `"navigates to POS and Invoices via real route changes"` test), and until now was always a no-op stub that never called `invoke`. Now that it's real (Task 3), that pre-existing test needs `list_users` added to its mock map, or `invoke("list_users")` resolves to `undefined` there and `usersRepo.watchAll`'s `.then((rows) => cb(rows.map(toDoc)))` throws inside the promise chain (caught by its own `.catch`, logged, harmless to the test's assertions, but noisy). In `src/app-tauri/TauriApp.test.tsx`, find the `"navigates to POS and Invoices via real route changes"` test's `invokeMock.mockImplementation` block and add one line:

```typescript
      if (cmd === "list_sales") return Promise.resolve([[], null]);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "list_users") return Promise.resolve([]);
      return Promise.resolve(undefined);
```

(The new `list_users` line goes right before the existing `return Promise.resolve(undefined);` fallback in that one test's mock block — the other tests in this file don't visit `/invoices` and don't need this line.)

- [ ] **Step 4: Add a role-gating test**

Add after the `"navigates to Suppliers and Purchases via real route changes"` test, at the end of the `describe` block. Add a `SEEDED_CASHIER` constant near the existing `SEEDED_USER` constant first:

```typescript
const SEEDED_CASHIER = {
  id: "22222222-2222-2222-2222-222222222222",
  name: "Cashier",
  role: "cashier" as const,
  active: true,
};
```

Then the test:

```typescript
  it("hides admin-only nav buttons and redirects direct navigation for a non-admin user", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_CASHIER.id, name: SEEDED_CASHIER.name, role: SEEDED_CASHIER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "cashier@novapos.test");
    await user.type(screen.getByLabelText("Password"), "cashier123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    // The nav filter hides admin-only buttons entirely for a non-admin user.
    expect(screen.queryByText("Reports")).not.toBeInTheDocument();
    expect(screen.queryByText("Categories")).not.toBeInTheDocument();
    expect(screen.queryByText("Suppliers")).not.toBeInTheDocument();
    expect(screen.queryByText("Purchases")).not.toBeInTheDocument();

    // Direct navigation (e.g. a stale bookmark) must still be blocked by
    // RequireRole at the route level, not just hidden from the nav.
    router.navigate("/reports");
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));
  });
```

- [ ] **Step 5: Add a Reports navigation test**

Add after the role-gating test:

```typescript
  it("navigates to Reports via a real route change", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "list_customers_with_dues") return Promise.resolve([]);
      if (cmd === "get_total_stock_value") return Promise.resolve(0);
      if (cmd === "list_users") return Promise.resolve([]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Reports"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/reports"));
    expect(await screen.findByRole("heading", { name: "Reports" })).toBeInTheDocument();
  });
```

- [ ] **Step 6: Run the frontend suite**

```bash
npx vitest run src/app-tauri
npx tsc -b --noEmit
npm test
```

Expected: all pass, including the two new tests and the updated Invoices test.

- [ ] **Step 7: Full verification sweep**

```bash
npx tsc -b --noEmit
npm test
cd src-tauri && cargo test --lib -- --test-threads=1
cd .. && npm run desktop:dev
```

Manually confirm the app boots cleanly and the Reports nav button appears for an admin session. Be honest in the report about what could and couldn't be click-through verified (no GUI-automation tool available), matching this project's established discipline.

- [ ] **Step 8: Commit**

```bash
git add src/app-tauri/TauriLayout.tsx src/app-tauri/TauriApp.tsx src/app-tauri/TauriApp.test.tsx
git commit -m "feat(desktop): role gating + wire Reports into the Tauri router"
```

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review before considering this phase complete. Specifically re-verify, across task boundaries:
- `pull_users` genuinely lands in `do_pull_and_apply`'s call chain and a full `cargo test --lib` run shows no regression in any other `pull_*`/`push_*` test (Task 1 only adds a new function; it must not have altered any existing pull's behavior or ordering).
- No `push_users_upsert` or `("users", "upsert")` dispatch arm was added anywhere (Global Constraints) — grep `do_drain_and_push`'s match statement to confirm.
- `list_users` truly has no pagination and returns inactive users too (design spec §5) — confirm by reading the final `do_list_users` SQL, not just trusting Task 2's own test.
- Every route `src/app/nav.ts` marks `adminOnly: true` that also exists in the Tauri build (`/categories`, `/suppliers`, `/purchases`, `/reports`) is wrapped in `RequireRole` in `TauriApp.tsx`, and `TAURI_ROUTES`' `adminOnly` flags in `TauriLayout.tsx` match `nav.ts`'s values exactly for every shared path.
- `ReportsPage.tsx` and its child components were not modified at all — `git diff` against `main`/the phase's base commit should show zero changes under `src/features/reports/`.
