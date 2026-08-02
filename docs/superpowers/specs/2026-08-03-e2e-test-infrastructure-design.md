# E2E Test Infrastructure Design

## Context

novapos currently has zero end-to-end test coverage — only Rust unit/integration tests (`cargo test`) and frontend component tests (`vitest`). Neither exercises the real compiled Tauri desktop binary the way a user actually drives it. The sibling project `pool-management` (`apps/desktop`) has a proven Playwright + WebView2 CDP e2e setup; this design adapts that pattern to novapos.

The two projects differ structurally: pool-management is a pnpm monorepo with a separate Node API server (`apps/api`) and a web app (`apps/web`), so its e2e `global-setup.ts` builds and boots three processes. novapos is a single Vite+Tauri package whose Rust backend talks directly to a local Postgres via `sqlx` — there is no API server or web app to build/boot. The setup here is correspondingly simpler: build the frontend, build a debug Tauri binary with WebView2's CDP remote-debugging port enabled, connect Playwright to it.

## Goals

- Drive the real compiled `novapos-desktop.exe` (not a mocked frontend) through Playwright, connected via WebView2's Chrome DevTools Protocol.
- Cover novapos's actual feature set (categories, products, customers, POS/sales, purchases, reports, settings/users, backup-restore) with one spec file per area, matching the breadth of pool-management's suite.
- Isolate e2e runs from the developer's real dev data: a separate Tauri bundle identifier (separate local SQLite file), and self-cleaning specs against the shared local Postgres (no separate e2e Postgres instance — see Non-Goals).
- Fix a genuine pre-existing UI gap (no logout button) that e2e needs anyway.

## Non-Goals

- **No isolated e2e Postgres database.** novapos's Rust tests already run against the developer's local Postgres (`DATABASE_URL` in `src-tauri/.env`); e2e specs will do the same. Building a separate e2e Postgres/seed/cleanup pipeline (mirroring pool-management's `apps/api/scripts/e2e-seed.mjs` / `e2e-cleanup.mjs`) is out of scope — novapos has no Node API layer to host such scripts, and this is a single-developer-machine tool today, not a CI pipeline. Each spec is responsible for its own data hygiene (see Data Isolation below).
- **No CI integration.** This sets up local e2e tooling only; wiring it into a CI pipeline is a separate, later concern (novapos doesn't have CI configured at all yet).
- **No parity with pool-management's pool-business-specific specs** (session durations, table categories, offers/discounts, cross-app-sync) — those concepts don't exist in novapos. "Full parity" here means matching the *breadth* of coverage across novapos's own feature set, not literally porting pool-management's spec list.

## Architecture

```
e2e/
  global-setup.ts       -- builds + launches the app, returns a teardown fn
  playwright.config.ts  -- serial execution, points at global-setup
  helpers.ts            -- connectToApp, login, logout, navigateTo
  specs/
    01-auth.spec.ts
    02-categories.spec.ts
    03-products.spec.ts
    04-pos-sale.spec.ts
    05-customers-credit.spec.ts
    06-purchases.spec.ts
    07-reports.spec.ts
    08-roles.spec.ts
    09-backup-restore.spec.ts
```

**`global-setup.ts`** (runs once for the whole suite):
1. `npm run build` — production frontend build (matches how the real app is bundled).
2. Wipe any previous e2e run's AppData (`%APPDATA%/com.novapos.app.e2e` and the `%LOCALAPPDATA%` equivalent) for a clean local SQLite file.
3. `tauri build --debug --no-bundle --config src-tauri/tauri.e2e.conf.json` — compiles a debug binary under the isolated e2e identifier. `--no-bundle` skips installer packaging (e2e only needs the raw `.exe`).
4. Spawn the built binary with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` in its environment.
5. Poll `http://localhost:9222/json/version` until it responds (the app is up and CDP-attachable).
6. Return a teardown function: kill the app process (and its subprocess tree, since Windows doesn't propagate signals — same `taskkill /F /T` approach pool-management uses), then wipe AppData again.

**`playwright.config.ts`**: `testDir: './specs'`, `fullyParallel: false`, `workers: 1` (all specs share the one running app instance and one Postgres — parallel workers would race on both, same reasoning pool-management documents), `globalSetup: './global-setup.ts'`.

**`helpers.ts`**:
- `connectToApp()`: `chromium.connectOverCDP('http://localhost:9222')`, grab the first context/page, bring to front.
- `login(page, username, pin)`: fills `#username`/`#pin`, clicks "Sign in". Calls an `ensureLoggedOut` step first (checks whether the login form or the logged-in shell is currently showing; clicks the new Logout button if needed) so every spec can assume a clean login screen regardless of what the previous spec left behind.
- `logout(page)`: clicks the new Logout button, waits for the login form.
- `navigateTo(page, label)`: clicks the matching nav button in `Layout.tsx`'s `Nav` component (exact-match, since some labels are substrings of others, e.g. "Purchases" vs "Purchase" wouldn't collide here but exact-match is the safer default pool-management already established).

## Supporting App Changes

These are real, standalone improvements the e2e work depends on — not test-only hacks:

1. **`src-tauri/tauri.e2e.conf.json`** (new, mirrors pool-management's `tauri.e2e.conf.json`):
   ```json
   {
     "identifier": "com.novapos.app.e2e",
     "productName": "NovaPOS E2E",
     "bundle": { "active": false }
   }
   ```
   Merged over `tauri.conf.json` via `--config` at build time. The distinct identifier means Tauri's `app_data_dir()` resolves to a completely separate folder from the real dev app's, so e2e runs never touch the developer's real local SQLite file.

2. **Logout button in `src/app/Layout.tsx`**: `signOutUser()` (in `AuthProvider.tsx`) is fully implemented — it calls the `forget_user` command and clears in-memory user state — but nothing in the UI currently calls it. Add a visible "Log out" button to the `Nav` component that calls it. This closes a real product gap (there is currently no way to switch users without restarting the app) and gives e2e specs a stable way to reset session state between runs.

3. **`role="alert"` on the login error message in `src/auth/LoginPage.tsx`**: the wrong-PIN error is currently a plain `<p>`. Adding the ARIA role is a standard accessibility improvement (screen readers announce it immediately) that also gives the auth spec a real, semantic target instead of a brittle text/class selector.

4. **`package.json`**: add `@playwright/test` as a devDependency and a `"test:e2e": "playwright test --config e2e/playwright.config.ts"` script, matching pool-management's naming.

## Spec Coverage

Each spec assumes a clean login screen at the start (via `login()`'s internal `ensureLoggedOut`) and leaves the app at the login screen or a known state for the next spec.

1. **01-auth**: wrong PIN shows the alert and does not enter the app; correct username+PIN reaches the dashboard; logout returns to the login screen.
2. **02-categories**: admin creates a uniquely-named category, sees it in the list; deactivates it as cleanup (categories aren't hard-deleted in this schema — deactivation is the available "remove" action).
3. **03-products**: admin creates a uniquely-named product under an existing category, verifies it appears in the product list and is searchable from the POS screen.
4. **04-pos-sale**: cashier-or-admin completes a full sale — search/add a product to the cart, proceed through payment, confirm the sale completes and the cart clears. The core money-path flow, closest analog to pool-management's "cafe" spec.
5. **05-customers-credit**: admin creates a uniquely-named customer, records a credit sale against them (balance increases), then receives a payment (balance decreases) — exercises the same balance-delta sync path documented in `commands/sync/payments.rs`.
6. **06-purchases**: admin records a purchase from an existing supplier for an existing product, verifies the product's stock quantity increases by the purchased amount.
7. **07-reports**: makes its own sale first (rather than depending on spec 04's ordering), then opens Reports for today's date range and confirms the "Sales" count in `SummaryCards` increased by exactly 1 and "Revenue" increased by exactly the sale's total — the two figures the report page surfaces via `get_summary_range` (see `reports.rs`, `SummaryCards.tsx`).
8. **08-roles**: admin creates a uniquely-named cashier-role user via the Users tab (`UserFormDialog.tsx` already supports selecting role); logs in as that cashier; confirms admin-only nav items (Categories, Suppliers, Purchases, Reports, Settings — per `Layout.tsx`'s `adminOnly` flags) are hidden and their routes are blocked.
9. **09-backup-restore**: admin backs up now, confirms the backup appears in the list, restores from it, confirms the app auto-restarts (novapos's actual behavior, per the just-merged backup-restore feature — differs from pool-management's older "restore complete, close and reopen manually" copy). **Runs last**: `restore_backup` closes the app's SQLite pool and the process exits/relaunches, which would disrupt any spec running after it in the same app instance.

## Data Isolation

No separate e2e Postgres database or seed/cleanup scripts (see Non-Goals). Instead:
- Every spec that creates a named entity (category, product, customer, supplier, user) uses a distinctive, unique name — `` `E2E ${Date.now()}` `` or similar — so repeated runs never collide with each other or with real dev data, and are trivially identifiable if manual cleanup is ever needed.
- Where the UI supports removing/deactivating what a spec created (categories, products, and users all support deactivation), the spec does so at the end. Customers have no deactivate/delete action in the UI at all, so 05-customers-credit's test customer is left in place — its unique name makes it identifiable, and a handful of accumulating test customers is accepted as harmless (matches the accepted trade-off in Non-Goals).
- The existing seeded `admin`/`1234` account (from `src-tauri/src/bin/seed.rs`) is reused as the e2e admin login — no new seed data required for auth itself.
- This intentionally accepts that repeated e2e runs will leave a small amount of identifiable test data in the developer's local Postgres over time, in exchange for not building and maintaining a parallel seed/cleanup infrastructure that doesn't otherwise exist in this codebase yet.

## Testing (of the infrastructure itself)

- After each spec file is implemented, run it in isolation (`npx playwright test 0X-name.spec.ts`) before adding the next, so failures are attributable to the newest spec.
- After all 9 specs exist, run the full suite (`npm run test:e2e`) twice in a row to confirm specs correctly reset state for each other (the second run proves cleanup/isolation actually works, not just that a fresh-state first run passes).
- `npm run build`, `cargo test`, and `npm test` (the existing suites) must all stay green — this work only adds files and one nav button + one ARIA attribute, it doesn't change existing business logic.
