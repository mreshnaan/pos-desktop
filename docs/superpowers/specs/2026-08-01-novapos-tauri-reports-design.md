# NovaPOS Tauri Desktop — Reports Phase Design

## 1. Goal

Port the Reports page to the Tauri desktop app, reusing the real `src/features/reports/*` feature code unmodified, and close a pre-existing gap discovered while scoping this phase: the Tauri router currently has no role-based route gating at all, unlike the real Firebase app's `RequireRole`-gated admin routes. This phase adds that gating retroactively, applied to every route the real app already restricts to admins.

This is the first of a three-phase split covering the two remaining feature areas before Tauri reaches full parity with the Firebase app (see `project_firebase_deprecation` context): **Reports** (this phase, thin/low-risk), then **Settings: Business + Invoicing** (new low-risk settings storage), then **Settings: Users admin** (its own phase — genuinely new, password-hash-touching, auth-sensitive backend work, deliberately isolated from the low-risk work here so its review gets the scrutiny that risk profile warrants).

## 2. Scope

**In scope:**
- A local SQLite `users` mirror table + `pull_users` sync (read-only — no local writes to `users` exist in this phase; that's Users-admin phase scope).
- `list_users` Rust command, reading the new local mirror (matching every other Reports-feeding command's local-SQLite pattern, not `login`'s direct-Postgres pattern).
- `usersRepo.watchAll` in `repositories-tauri/users.ts`, replacing the current throwing stub.
- Role gating: `RequireRole`-equivalent enforcement in the Tauri router (`TauriApp.tsx`/`TauriLayout.tsx`), applied to every route the real app's `src/app/nav.ts` marks `adminOnly: true` — Categories, Suppliers, Purchases (existing, ungated until now), plus Reports (new).
- Wiring `/reports` into the Tauri router and nav.

**Out of scope (deferred to later phases):**
- Any write path for `users` (create, edit, deactivate, role change, password reset) — Users-admin phase.
- `/settings` route and its Business/Invoicing tabs — Settings phase.
- Any change to `email`/`password_hash` handling — `password_hash` is deliberately never mirrored to local SQLite (see §3).

## 3. Data model: local `users` mirror

New tables, Postgres side unchanged (already exists, `postgres/0001_init.sql`); SQLite gets a new additive migration:

```sql
-- sqlite/00XX_users.sql
CREATE TABLE users (
  id text PRIMARY KEY,
  name text NOT NULL,
  role text NOT NULL,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);
```

**Deliberately excluded from the local mirror:** `email` and `password_hash`. `password_hash` never belongs on a synced local SQLite file — Postgres remains the sole store for credentials, matching `login`'s existing direct-Postgres check. `email` isn't needed by anything in this phase's scope (Reports only displays `name`); the Users-admin phase can add it later via another additive migration if its own design needs it, rather than this phase mirroring a field nothing here reads.

**Why a mirror at all, instead of `list_users` reading Postgres directly:** every other Reports-feeding command (`get_daily_summaries`, `list_customers_with_dues`, `get_total_stock_value`) already reads local SQLite, so Reports works offline except for the sync lag itself. A Postgres-direct `list_users` would be the one exception, degrading only the cashier-name column specifically when offline. Since role/name/active are legitimately synced, mutable data that a future phase will need to read locally anyway (Users-admin), building the mirror now — even though only `pull_users` and no `push_users_*` exists yet — avoids that inconsistency and gives the next phase a head start rather than a redo.

## 4. `pull_users`

Mirrors `pull_suppliers`'s exact shape (last-write-wins by `updated_at`, self-healing on malformed timestamps): read the stored cursor (fall back to epoch on malformed), query Postgres `users` for rows with `updated_at > cursor`, upsert each into local SQLite (`INSERT ... ON CONFLICT(id) DO UPDATE ... WHERE excluded is newer`), advance the cursor to the latest `updated_at` seen. New cursor constant `USERS_CURSOR_KEY = "users_last_pulled_at"` alongside the existing ones in `sync.rs`. Added to `do_pull_and_apply`'s pull list.

**No `push_users_upsert`, no `("users", "upsert")` arm in `do_drain_and_push`.** Nothing in this phase enqueues a `users` outbox entry — that logic doesn't exist until Users-admin phase writes it. Adding a push path with no caller would be dead code.

## 5. `list_users`

```rust
#[tauri::command]
pub async fn list_users(pool: State<'_, SqlitePool>) -> Result<Vec<UserRow>, String>
```

Read-only, no pagination (this table is always small — a handful of staff accounts), returns every row (`id, name, role, active`) regardless of `active` status (Reports needs to label historical sales by cashiers who may since be deactivated — filtering them out would silently blank old report rows). No server-side role/auth enforcement, consistent with every other command in this codebase: authorization here is UI-level (`RequireRole`), not enforced in Rust.

## 6. `usersRepo.watchAll` (TypeScript)

Replaces the current throwing stub in `repositories-tauri/users.ts`. Mirrors `categories.ts`'s established `listeners` + `refreshListeners` pub-sub shim over the one-shot `invoke("list_users")` call, rather than a bare one-shot fetch:

- `watchAll(cb)` registers `cb` in a module-level `listeners` set, immediately fetches and calls back once, returns an unsubscribe that removes it from the set.
- A `refreshListeners()` helper re-fetches and re-broadcasts to every registered listener — present now for the Users-admin phase to call after its future `save`/`deactivate`, even though nothing calls it yet in this phase.

This exists because a stale-`watchAll`-after-mutation bug was already found once in this exact codebase (documented in `categories.ts`'s comments, caught by manual testing, not unit tests) — building the hook now means the future phase doesn't have to remember to add it when it adds writes.

`usersRepo.watch`, `.get`, `.save`, `.createWithAuth` remain the existing throwing stubs; only `.watchAll` changes in this phase.

## 7. Role gating

`RequireRole` (`src/auth/RequireRole.tsx`) already works unmodified in the Tauri build — its `useAuth` import resolves via the existing Vite alias (`./AuthProvider` → `src/auth-tauri/AuthProvider.tsx`), whose `CurrentUser.role` and `isAdmin` are already populated by `login`. No new auth logic; this is wiring.

- `TauriApp.tsx`: wrap the route `element` for `/categories`, `/suppliers`, `/purchases`, and the new `/reports` in `<RequireRole role="admin">...</RequireRole>`, matching `src/app/router.tsx`'s `admin()` helper exactly. `/dashboard`, `/products`, `/customers`, `/pos`, `/invoices` stay ungated, matching `src/app/nav.ts`.
- `TauriLayout.tsx`: `TAURI_ROUTES` entries gain an `adminOnly: boolean` field (`true` for the same four paths, `false` for the rest — copied from `src/app/nav.ts`'s existing `adminOnly` values verbatim). `TauriNav` filters rendered buttons via `useAuth().isAdmin` (already exposed by `auth-tauri/AuthProvider`), matching `src/app/Layout.tsx`'s `NAV_ITEMS.filter((i) => !i.adminOnly || isAdmin)`.
- `/settings` is not added to either list in this phase — it isn't wired yet.

## 8. Reports route wiring

`TauriApp.tsx` imports `ReportsPage` from `@/features/reports/ReportsPage` (real, unmodified) and adds `{ path: "/reports", element: <RequireRole role="admin"><ReportsPage /></RequireRole> }` to `tauriRoutes`'s children. `TauriLayout.tsx`'s `TAURI_ROUTES` gains `{ path: "/reports", label: "Reports", adminOnly: true }`.

## 9. Reused, no new backend work

- `SummaryCards`, `TopProductsTable`, `CashierBreakdownTable` (the non-cashier-name parts) → existing `get_daily_summaries` (Dashboard phase).
- `DuesTable` → existing `list_customers_with_dues`/`get_total_dues` (Dashboard phase).
- `StockValuationTable` → existing `get_total_stock_value`/`list_products` (Products phase).

## 10. Testing

- Rust: `pull_users` regression tests mirroring `pull_suppliers`'s (remote-only user lands locally; last-write-wins on a newer remote row; malformed local timestamp self-heals). `list_users` unit test (returns all rows including inactive ones, empty table returns empty vec, not an error).
- TypeScript: `usersRepo.watchAll` test mirroring `categories.test.ts` (invokes `list_users`, maps rows, calls back). `TauriApp.test.tsx`: a role-gating test (non-admin user navigating to an `adminOnly` route is redirected, matching `RequireRole`'s existing `<Navigate to="/" replace />` behavior — confirmed this resolves correctly in the Tauri router: `tauriRoutes`' `TauriLayout` wrapper route has no `path`, so it's a pathless layout matching at root, and its `{ index: true, element: <Navigate to="/dashboard" replace /> }` child matches "/" exactly, forwarding on to `/dashboard` — no dead redirect) and a Reports navigation test (mirroring the Suppliers/Purchases-phase pattern: admin user navigates to `/reports`, page renders with mocked empty-state data).
- Manual verify: same honest-account discipline as every prior phase (dev server boots cleanly; nav buttons' actual visibility/click-through in the native window is not verifiable without a GUI-automation tool).

## 11. Deferred scope, explicitly

- `/settings` route, Business/Invoicing tabs, and all Users-admin write paths are separate, later phases — not started here.
- No changes to `sales.rs`'s invoice-numbering (`invoice_no` is caller-supplied today, independent of Settings storage — confirmed during scoping, not something this phase touches).
