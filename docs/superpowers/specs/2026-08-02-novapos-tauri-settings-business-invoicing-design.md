# NovaPOS Tauri Desktop — Settings: Business + Invoicing Phase Design

## 1. Goal

Port the Business and Invoicing tabs of the Settings page to the Tauri desktop app, reusing `src/features/settings/{SettingsPage,BusinessTab,InvoicingTab}.tsx` unmodified, and wire `/settings` into the Tauri router now. The Users tab (`UsersTab.tsx`/`UserFormDialog.tsx`, also rendered by the same shared `SettingsPage.tsx`) is left as-is: it already renders and lists real users (`usersRepo.watchAll` became real in the Reports phase), and its write actions (`New user`, `Deactivate`/`Activate`) will throw a caught, toasted error until a separate future Users-admin phase implements `save`/`createWithAuth` — a deliberate, user-approved choice to ship Business+Invoicing now rather than block on Users-admin, matching this codebase's established "real errors, not silent no-ops" philosophy already used by every current `usersRepo` stub method.

This is the second of three phases in the final split before Tauri reaches full parity with the Firebase app (Reports done; this phase; then Users-admin). Once Users-admin also ships, the Firebase/API-server code becomes eligible for deletion per the project's standing end-state (`project_firebase_deprecation` memory).

## 2. Scope

**In scope:**
- The first "singleton settings" data-model pattern in this project: two dedicated tables, `business_settings` and `invoicing_settings`, each holding exactly one row at a fixed, hardcoded id.
- `save_business_settings`/`get_business_settings` and `save_invoicing_settings`/`get_invoicing_settings` Rust commands.
- Sync: `push_business_settings_upsert`/`pull_business_settings` and `push_invoicing_settings_upsert`/`pull_invoicing_settings`, full-row upserts (no deltas — these are plain overwrites, not aggregates).
- A real `settingsRepo` in `repositories-tauri/settings.ts` for `watchBusiness`/`saveBusiness`/`watchInvoicing`/`saveInvoicing` — `watch*` methods need the same `listeners`/`refreshListeners`-after-mutation pub-sub shim as `categories.ts`, actively used this time (not dormant scaffolding), since `BusinessTab`/`InvoicingTab` rely on their subscription re-firing after a successful save rather than updating their own local form state.
- Wiring `/settings` into `TauriApp.tsx`/`TauriLayout.tsx`, wrapped in `RequireRole role="admin"` (already `adminOnly: true` in `TAURI_ROUTES` since the Reports phase added the flag infrastructure, but no `/settings` entry yet).

**Out of scope:**
- Any change to `UsersTab.tsx`/`UserFormDialog.tsx`/`usersRepo`'s `save`/`get`/`createWithAuth` — Users-admin phase.
- Any change to `sales.rs` — confirmed during scoping that `PosPage.tsx` already sources `taxRatePct`/`prefix`/business info entirely client-side from `settingsRepo` and computes totals/invoice numbers itself (`cartTotals`, `nextInvoiceNo`); `do_commit_sale` only ever receives already-computed values. Making `settingsRepo` real requires zero backend changes to sales — POS will automatically start using real admin-configured values instead of `DEFAULT_INVOICING`'s hardcoded `prefix: "INV"`/`taxEnabled: false` the moment this phase ships.
- No size cap or special handling for `logoDataUrl` — the existing client-side 128px downscale (`BusinessTab.tsx`'s `fileToDownscaledDataUrl`) already keeps it small (a few KB at most); plain `text` columns handle that trivially, same as the outbox's existing `payload_json` column.

## 3. Data model

New tables, Postgres + SQLite, dual-migration pattern. Each table has exactly one row, at a hardcoded id matching the Firestore doc-id it replaces (`settings/business` → id `'business'`; `settings/invoicing` → id `'invoicing'`):

```sql
-- Postgres
CREATE TABLE business_settings (
  id text PRIMARY KEY,
  name text NOT NULL,
  address text,
  phone text,
  logo_data_url text,
  footer_note text,
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE invoicing_settings (
  id text PRIMARY KEY,
  template text NOT NULL CHECK (template IN ('classic', 'modern')),
  prefix text NOT NULL,
  tax_enabled boolean NOT NULL DEFAULT false,
  tax_rate_pct double precision NOT NULL DEFAULT 0,
  currency text NOT NULL DEFAULT 'LKR',
  updated_at timestamptz NOT NULL DEFAULT now()
);
```

SQLite mirrors this with text ids/timestamps, integer booleans, no CHECK constraint (matching every other table's established SQLite-vs-Postgres convention in this project — constraints enforced only where Postgres already does, SQLite stays permissive).

**Non-obvious detail:** the SQL `id` column is an internal implementation detail only (always the literal `'business'`/`'invoicing'`) — it must NOT appear on the Rust model struct returned to the frontend or the TS `BusinessSettings`/`InvoicingSettings` types, since neither `businessSettingsSchema` nor `invoicingSettingsSchema` (in `src/data/schemas.ts`) has an `id` field. This is the one entity type in this whole project that isn't wrapped in `WithId<T>` — every model/struct here should match that (no `id` in the returned JSON), unlike every other entity (categories, suppliers, users, etc.) which always includes it.

## 4. Rust commands

`save_business_settings`/`save_invoicing_settings`: unlike every other `save`-style command in this codebase, there's no id-branching between create and update — it's always an unconditional local UPSERT at the fixed id (`INSERT ... ON CONFLICT(id) DO UPDATE SET ...`) inside one transaction, plus the outbox enqueue, matching the real repo's `saveBusiness(data)`/`saveInvoicing(data)` shape exactly (always a full-doc write, no partial-field API).

`get_business_settings`/`get_invoicing_settings`: return `Option<BusinessSettings>`/`Option<InvoicingSettings>` — `None` when the row has never been saved locally. The TS layer supplies `DEFAULT_BUSINESS`/`DEFAULT_INVOICING` on `null`, exactly matching the real Firestore repo's own `cb(d.exists() ? d.data() : DEFAULT_BUSINESS)` fallback and the current Tauri stub's existing fallback behavior.

## 5. Sync

`push_business_settings_upsert`/`push_invoicing_settings_upsert`: plain full-row `INSERT ... ON CONFLICT(id) DO UPDATE`, mirroring `push_supplier_upsert`'s shape exactly, at the fixed id.

`pull_business_settings`/`pull_invoicing_settings`: last-write-wins by `updated_at`, same self-healing shape as `pull_suppliers` (malformed cursor/local timestamp falls back gracefully) — written as the same per-row loop shape as every other `pull_*` for consistency and reviewability, even though there is provably ever at most one row to iterate. New cursor constants `BUSINESS_SETTINGS_CURSOR_KEY`/`INVOICING_SETTINGS_CURSOR_KEY`.

Two independent outbox op pairs (`("business_settings", "upsert")`, `("invoicing_settings", "upsert")`) — never combined into one, matching the real app's two independent Firestore docs and two independent save buttons/forms.

## 6. `settingsRepo` (TypeScript)

Replaces the current always-default stub in `repositories-tauri/settings.ts`. `watchBusiness`/`watchInvoicing` each get their own `listeners` Set + `refreshListeners`-equivalent, following `categories.ts`'s established shape:

- `watchBusiness(cb)`: registers `cb`, immediately `invoke("get_business_settings")` and calls back with the result mapped through `toDoc` (or `DEFAULT_BUSINESS` if `null`), returns an unsubscribe.
- `saveBusiness(data)`: `invoke("save_business_settings", {...})`, then refreshes all registered `watchBusiness` listeners with fresh data (the actively-needed part — `BusinessTab.tsx` has no other way to see its own successful save reflected).
- `watchInvoicing`/`saveInvoicing` mirror this exactly for the invoicing table.

## 7. Route wiring

`TauriLayout.tsx`: add `{ path: "/settings", label: "Settings", adminOnly: true }` to `TAURI_ROUTES` (the `adminOnly` filtering/`RequireRole` wrapping mechanism itself already exists from the Reports phase — this phase only adds the one new entry, no changes to the gating mechanism).

`TauriApp.tsx`: import `SettingsPage` from `@/features/settings/SettingsPage` (real, unmodified — renders `BusinessTab`/`InvoicingTab`/`UsersTab` together, per §1), add `{ path: "/settings", element: <RequireRole role="admin"><SettingsPage /></RequireRole> }`.

## 8. Testing

- Rust: `save_business_settings`/`get_business_settings` round-trip tests (save then get returns the saved data; get on an empty table returns `None`), same for invoicing. Sync: one push round-trip test and one pull-remote-update test per settings type (4 total), mirroring the established `push_supplier_upsert`/`pull_suppliers`-test shape.
- TypeScript: `settingsRepo` tests mirroring `categories.test.ts`'s shape — `watchBusiness`/`watchInvoicing` initial-fetch tests, and (unlike `users.ts`'s currently-dormant `refreshListeners`) a genuine re-broadcast-after-`saveBusiness`/`saveInvoicing` test proving the pub-sub shim is actually exercised end-to-end, not just present.
- Frontend: a `TauriApp.test.tsx` navigation test to `/settings` — mirroring the established pattern (admin signs in, clicks the Settings nav button, asserts the route changed and the `<h1>Settings</h1>` heading rendered), with mocks for `get_business_settings`, `get_invoicing_settings`, and `list_users` (since `SettingsPage` also renders `UsersTab`, which calls `usersRepo.watchAll` → `list_users`, same as the Reports-phase Invoices test needed).
- Manual verify: same honest-account discipline as every prior phase.

## 9. Deferred scope, explicitly

- `UsersTab`'s write paths (`save`, `createWithAuth`) — Users-admin phase.
- No change to `sales.rs`, `PosPage.tsx`, or any other feature file beyond what's needed to make `settingsRepo` real.
