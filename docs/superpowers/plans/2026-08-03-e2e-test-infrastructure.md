# E2E Test Infrastructure Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Status: implementation complete, plan text not fully re-synced.** The code
> in `e2e/` is authoritative over this document. In particular: Category's
> field became a `SearchCombobox` after this plan was written, so any snippet
> below still showing `page.getByRole("dialog")` unscoped (without
> `{ name: "New product" }`) or a `pickFromCombobox` call with no
> `searchPlaceholder` for Category is stale — see `e2e/helpers.ts`'s
> `pickFromCombobox` doc comment and `e2e/specs/03-products.spec.ts` through
> `07-reports.spec.ts` for the current pattern. Setup/cleanup for
> category+product now goes through `createCategory`/`removeCategory`/
> `createProduct`/`removeProduct`/`createCustomer` in `e2e/helpers.ts` rather
> than the inline blocks shown in the per-task snippets below.

**Goal:** Give novapos a working Playwright + WebView2 CDP end-to-end test suite that drives the real compiled Tauri binary, covering login/logout, categories, products, POS sales, customer credit, purchases, reports, roles, and backup/restore.

**Architecture:** `e2e/global-setup.ts` builds the frontend and a debug Tauri binary under an isolated bundle identifier, launches it with WebView2's CDP remote-debugging port open, and returns a teardown function. `e2e/playwright.config.ts` runs specs serially against that one running instance. `e2e/helpers.ts` provides `connectToApp`/`login`/`logout`/`navigateTo`/`pickFromCombobox`. Each spec in `e2e/specs/` drives one feature area through the real UI, using uniquely-named data it creates and (where possible) cleans up itself.

**Tech Stack:** Playwright (`@playwright/test`), WebView2 CDP remote debugging, the existing Tauri v2 + React + Vite stack, the developer's local Postgres (same one `cargo test` already uses).

## Global Constraints

- No separate e2e Postgres database, seed script, or cleanup script — every spec uses uniquely-named data (`` `E2E ${Date.now()}` `` or similar) and self-cleans where the UI supports it (see design doc's Data Isolation section).
- The e2e Tauri build uses a separate bundle identifier (`com.novapos.app.e2e`) so it never touches the real dev app's local SQLite file.
- Specs run serially (`workers: 1`, `fullyParallel: false`) against one shared running app instance — never assume isolation between spec files within a run.
- Every spec assumes a clean login screen at the start (`login()` handles this) and should leave the app logged out or in a state the next spec's `login()` can recover from.
- Running any spec (`npm run test:e2e -- e2e/specs/0N-name.spec.ts`) triggers `global-setup.ts`, which rebuilds the frontend and the debug Tauri binary from scratch every time — this takes real minutes, not seconds. This is expected, not a bug.
- The 09-backup-restore spec MUST run last — `restore_backup` force-restarts the whole app process.
- Existing suites (`cargo test`, `npm test`, `npm run build`) must stay green throughout — this plan only adds new files plus one nav button and one ARIA attribute.
- `role="combobox"` is NOT a "name from content" role per the ARIA accname spec, so `page.getByRole("combobox", { name: "..." })` matches ZERO elements in a real browser against every combobox trigger in this app — both Radix `Select` (e.g. `ProductFormDialog`'s Category field) AND this app's own `SearchCombobox` (customer/supplier/product search), confirmed empirically for both. This app's own vitest/jsdom tests never hit this because they only ever query by role with no name filter. Always target comboboxes unfiltered-by-name — `page.getByRole("combobox")` (optionally `.first()`/`.last()`, or scoped to `page.getByRole("dialog")` first) — and disambiguate multiple comboboxes on the same screen by DOM order/position, never by an expected accessible name.
- `remember_user`/`get_remembered_user` moved off the OS keyring onto local SQLite's `sync_state` table (fixed during this plan's execution — see the "fix(desktop): store remembered-user id in local SQLite" commit) — no action needed in later tasks, just don't be surprised if you see this in `git log`.
- If a spec's login fails with "Invalid username or PIN" unexpectedly, check whether `cargo test` was run since the last seed — `auth::tests::*`'s cleanup does `DELETE FROM users` against the same shared local Postgres this app uses, wiping the seeded `admin` user as a side effect. Fix: `cd src-tauri && cargo run --bin seed` from the main checkout.

---

### Task 1: Fix pre-existing UI gaps — logout button and login error accessibility

**Files:**
- Modify: `src/app/Layout.tsx`
- Modify: `src/auth/LoginPage.tsx`
- Modify: `src/app/App.test.tsx`

**Interfaces:**
- Consumes: `useAuth()`'s existing `signOutUser(): Promise<void>` (from `src/auth/AuthProvider.tsx`, already implemented, not modified by this task).
- Produces: a "Log out" button reachable via `getByRole('button', { name: 'Log out' })`, and a `role="alert"` login-error paragraph reachable via `getByRole('alert')`. Both are used by `e2e/helpers.ts` in Task 2 and by `e2e/specs/01-auth.spec.ts`.

- [ ] **Step 1: Write the failing tests**

Add these two tests inside the existing `describe("App routing", ...)` block in `src/app/App.test.tsx` (add them right after the last existing test, before the closing `});` of the describe block):

```tsx
  it("shows an alert and stays on the login screen for a wrong PIN", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") return Promise.reject(new Error("Invalid credentials"));
      return Promise.resolve(undefined);
    });

    renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Username"), "admin");
    await user.type(screen.getByLabelText("PIN"), "9999");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Invalid username or PIN");
  });

  it("logs out via the Log out button and returns to the login screen", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "forget_user") return Promise.resolve(undefined);
      if (cmd === "get_summary_range")
        return Promise.resolve({
          salesCount: 0,
          revenueCents: 0,
          netCents: 0,
          costCents: 0,
          profitCents: 0,
          discountCents: 0,
          taxCents: 0,
          topProducts: [],
          byCashier: [],
        });
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Username"), "admin");
    await user.type(screen.getByLabelText("PIN"), "1234");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByRole("button", { name: "Log out" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/login"));
    expect(invokeMock).toHaveBeenCalledWith("forget_user");
  });
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `npx vitest run src/app/App.test.tsx`
Expected: FAIL — the wrong-PIN test fails because there is no element with `role="alert"`; the logout test fails because no button named "Log out" exists.

- [ ] **Step 3: Add the logout button**

In `src/app/Layout.tsx`, change the `Nav` function and its `useAuth()` destructure:

```tsx
function Nav() {
  const location = useLocation();
  const navigate = useNavigate();
  const { isAdmin, signOutUser } = useAuth();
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
      <button onClick={() => void signOutUser()}>Log out</button>
    </nav>
  );
}
```

(Only the `useAuth()` destructure and the new trailing `<button>` are new — everything else in the file is unchanged.)

- [ ] **Step 4: Add the login error's ARIA role**

In `src/auth/LoginPage.tsx`, change:

```tsx
        {error && <p className="text-sm text-red-600">{error}</p>}
```

to:

```tsx
        {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `npx vitest run src/app/App.test.tsx`
Expected: PASS — all tests in the file, including the two new ones.

- [ ] **Step 6: Run the full frontend suite and typecheck**

Run: `npm test -- --run` and `npx tsc --noEmit -p tsconfig.app.json`
Expected: both clean (no regressions elsewhere).

- [ ] **Step 7: Commit**

```bash
git add src/app/Layout.tsx src/auth/LoginPage.tsx src/app/App.test.tsx
git commit -m "feat(desktop): add logout button and login error alert role"
```

---

### Task 2: E2E infrastructure — build/launch pipeline, Playwright config, helpers, and the auth smoke spec

**Files:**
- Create: `src-tauri/tauri.e2e.conf.json`
- Modify: `package.json`
- Create: `e2e/global-setup.ts`
- Create: `e2e/playwright.config.ts`
- Create: `e2e/helpers.ts`
- Create: `e2e/specs/01-auth.spec.ts`
- Create: `.gitignore` entry for `test-results/` (Playwright's report output)

**Interfaces:**
- Produces: `connectToApp(): Promise<Page>`, `login(page, username?, pin?): Promise<void>`, `logout(page): Promise<void>`, `navigateTo(page, label): Promise<void>`, `pickFromCombobox(page, trigger: Locator, optionText: string): Promise<void>`, `fillMoneyField(page, labelText: string, value: string): Promise<void>`, and the constants `E2E_ADMIN_USERNAME = 'admin'`, `E2E_ADMIN_PIN = '1234'` — all exported from `e2e/helpers.ts` and used by every later task's spec file.
- Consumes: the seeded `admin`/`1234` account from `src-tauri/src/bin/seed.rs` (already exists, not modified by this plan) and `src-tauri/.env`'s `DATABASE_URL` (already exists on this machine per `project_rust_build_environment` — if `src-tauri/.env` is missing, copy it from `src-tauri/.env.example` and fill in real credentials before running this task).

This task has no isolated "unit test" of its own — its deliverable (the build/launch pipeline) is only provable by successfully running a real spec against it, so Step 6 below (writing and running 01-auth.spec.ts) is this task's test.

- [ ] **Step 1: Create the e2e Tauri config**

Create `src-tauri/tauri.e2e.conf.json`:

```json
{
  "identifier": "com.novapos.app.e2e",
  "productName": "NovaPOS E2E",
  "bundle": {
    "active": false
  }
}
```

- [ ] **Step 2: Add the Playwright devDependency and e2e script**

In `package.json`, add `"@playwright/test": "^1.48.0"` to `devDependencies` (alphabetical position: right after `"@testing-library/user-event"` and before `"@types/node"` — actually alphabetically `@playwright/test` sorts before `@tauri-apps/cli`; insert it as the first entry in `devDependencies`), and add a new script:

```json
    "test:e2e": "playwright test --config e2e/playwright.config.ts"
```

(placed alongside the other `test*` scripts, i.e. after `"test:watch": "vitest"`).

Then install it:

Run: `npm install`
Expected: `@playwright/test` added to `node_modules` and `package-lock.json`.

Run: `npx playwright install chromium`
Expected: downloads a Chromium build Playwright uses internally for its test runner APIs (not for driving the app itself — the app is driven via CDP over the real WebView2 process — but `@playwright/test`'s `chromium.connectOverCDP` still requires the Playwright-managed browser package to be present locally).

- [ ] **Step 3: Write global-setup.ts**

Create `e2e/global-setup.ts`:

```ts
import { spawn, execFileSync, type ChildProcess } from "node:child_process";
import { existsSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..");
const SRC_TAURI_DIR = path.join(REPO_ROOT, "src-tauri");
const CDP_PORT = 9222;

async function waitFor(url: string, timeoutMs: number, label: string): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.ok) return;
    } catch {
      // Not up yet -- keep polling.
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error(`Timed out waiting for ${label} at ${url}`);
}

function killTree(pid: number | undefined) {
  if (!pid) return;
  try {
    execFileSync("taskkill", ["/F", "/T", "/PID", String(pid)], { stdio: "ignore" });
  } catch {
    // Already dead -- fine.
  }
}

// tauri.e2e.conf.json's isolated bundle id keeps this from ever touching the
// real dev app's local SQLite file / AppData folder.
function wipeE2eAppData() {
  const roaming = process.env.APPDATA;
  const local = process.env.LOCALAPPDATA;
  for (const base of [roaming, local]) {
    if (!base) continue;
    const dir = path.join(base, "com.novapos.app.e2e");
    if (existsSync(dir)) rmSync(dir, { recursive: true, force: true });
  }
}

export default async function globalSetup() {
  // 1. Build the frontend (matches the real production build exactly).
  execFileSync("npm", ["run", "build"], { cwd: REPO_ROOT, stdio: "inherit", shell: true });

  // 2. Build a debug Tauri binary under the isolated e2e identifier.
  //    --no-bundle: e2e only needs the raw .exe, not installer packaging.
  wipeE2eAppData();
  execFileSync(
    "npm",
    ["run", "tauri", "--", "build", "--debug", "--no-bundle", "--config", "src-tauri/tauri.e2e.conf.json"],
    { cwd: REPO_ROOT, stdio: "inherit", shell: true },
  );

  const exePath = path.join(SRC_TAURI_DIR, "target/debug/novapos-desktop.exe");
  if (!existsSync(exePath)) {
    throw new Error(`${exePath} not found after tauri build`);
  }

  // 3. Launch the binary with WebView2's CDP port enabled so Playwright can
  //    drive it. cwd is src-tauri/ (not REPO_ROOT) because config.rs's
  //    dotenvy::dotenv() call looks for .env in the process's current
  //    directory, and DATABASE_URL lives at src-tauri/.env.
  const appProcess: ChildProcess = spawn(exePath, [], {
    cwd: SRC_TAURI_DIR,
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${CDP_PORT}` },
    stdio: "inherit",
  });

  await waitFor(`http://localhost:${CDP_PORT}/json/version`, 30_000, "the desktop app (CDP)");

  return async function globalTeardown() {
    killTree(appProcess.pid);
    wipeE2eAppData();
  };
}
```

- [ ] **Step 4: Write playwright.config.ts**

Create `e2e/playwright.config.ts`:

```ts
import { defineConfig } from "@playwright/test";

// No `use.baseURL` / `webServer` here -- there's no dev server to point at.
// global-setup.ts builds and launches the real compiled Tauri binary with
// WebView2's CDP remote-debugging port enabled, and every spec connects to
// it via chromium.connectOverCDP() (see helpers.ts). Specs run serially:
// they share one live local Postgres + one running desktop app instance, so
// parallel workers would race on both.
export default defineConfig({
  testDir: "./specs",
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 30_000,
  globalSetup: "./global-setup.ts",
});
```

- [ ] **Step 5: Write helpers.ts**

Create `e2e/helpers.ts`:

```ts
import { chromium, type Locator, type Page } from "@playwright/test";

const CDP_URL = "http://localhost:9222";

export const E2E_ADMIN_USERNAME = "admin";
export const E2E_ADMIN_PIN = "1234";

// Connects to the already-running desktop app over WebView2's CDP port
// (started by global-setup.ts) -- drives the real compiled binary.
export async function connectToApp(): Promise<Page> {
  const browser = await chromium.connectOverCDP(CDP_URL);
  const context = browser.contexts()[0];
  const page = context.pages()[0] ?? (await context.waitForEvent("page"));
  await page.bringToFront();
  return page;
}

// A previous spec may have failed before its own logout() -- log out first
// so every spec can assume a clean login screen.
async function ensureLoggedOut(page: Page): Promise<void> {
  const loginUsername = page.locator("#username");
  if (await loginUsername.isVisible({ timeout: 1_000 }).catch(() => false)) return;
  const logoutButton = page.getByRole("button", { name: "Log out" });
  if (await logoutButton.isVisible({ timeout: 1_000 }).catch(() => false)) {
    await logoutButton.click();
    await loginUsername.waitFor({ state: "visible", timeout: 5_000 });
  }
}

export async function login(
  page: Page,
  username: string = E2E_ADMIN_USERNAME,
  pin: string = E2E_ADMIN_PIN,
): Promise<void> {
  await ensureLoggedOut(page);
  await page.locator("#username").fill(username);
  await page.locator("#pin").fill(pin);
  await page.getByRole("button", { name: "Sign in" }).click();
}

export async function logout(page: Page): Promise<void> {
  await page.getByRole("button", { name: "Log out" }).click();
  await page.locator("#username").waitFor({ state: "visible", timeout: 5_000 });
}

// Nav items render as <button>, not <a> -- exact: true avoids matching an
// unrelated button whose label contains this one as a substring (e.g.
// "Purchases" vs a hypothetical "Purchase Report").
export async function navigateTo(page: Page, label: string): Promise<void> {
  await page.getByRole("button", { name: label, exact: true }).click();
}

// Both the shadcn Select and the app's SearchCombobox render a trigger with
// role="combobox" and, once opened, a role="listbox" popover containing
// role-less text items -- clicking the option's visible text is the proven
// pattern this app's own vitest suite already uses (see
// ProductFormDialog.test.tsx / PurchaseFormDialog.test.tsx).
export async function pickFromCombobox(page: Page, trigger: Locator, optionText: string): Promise<void> {
  await trigger.click();
  await page.getByRole("listbox").getByText(optionText, { exact: true }).click();
}

// Several money fields in this app (ProductFormDialog's Cost/Retail/Wholesale
// price, ReceivePaymentDialog's Amount) render as <Label>{text}</Label>
// immediately followed by a Controller-rendered <input>, with no
// htmlFor/id pairing between them -- so getByLabel() can't find the input.
// The label and input are direct DOM siblings, so this walks from the
// label's text to the very next <input> sibling instead.
export async function fillMoneyField(page: Page, labelText: string, value: string): Promise<void> {
  await page.getByText(labelText, { exact: true }).locator("xpath=following-sibling::input[1]").fill(value);
}
```

- [ ] **Step 6: Write and run the auth smoke spec**

Create `e2e/specs/01-auth.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login } from "../helpers";

// Runs the failure case first (no session to leak in), then logs in and back
// out, leaving the app at the login screen for the next spec.
test("rejects a wrong PIN with an inline alert and does not enter the app", async () => {
  const page = await connectToApp();

  await login(page, "admin", "9999");

  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Dashboard" })).not.toBeVisible();
});

test("logs in with username + PIN, reaches the dashboard, and logs out cleanly", async () => {
  const page = await connectToApp();

  await login(page);
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible({ timeout: 15_000 });

  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page.locator("#username")).toBeVisible();
});
```

Run: `npm run test:e2e -- e2e/specs/01-auth.spec.ts`
Expected: PASS — 2 passed. This proves the whole build/launch/CDP pipeline works end to end. If it fails, diagnose in this order: (a) does `src-tauri/.env` exist with a valid `DATABASE_URL`? (b) did `npm run build` / the tauri build step succeed with no errors printed to the console (both run with `stdio: "inherit"`, so failures are visible)? (c) is port 9222 already in use by another process?

- [ ] **Step 7: Ignore Playwright's report output**

Add a line to the repo's root `.gitignore` (check it doesn't already exist first):

```
test-results/
playwright-report/
```

- [ ] **Step 8: Commit**

```bash
git add src-tauri/tauri.e2e.conf.json package.json package-lock.json e2e/ .gitignore
git commit -m "feat(desktop): add e2e test infrastructure and auth smoke spec"
```

---

### Task 3: 02-categories.spec.ts

**Files:**
- Create: `e2e/specs/02-categories.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `navigateTo` from `e2e/helpers.ts` (Task 2).

- [ ] **Step 1: Write the spec**

Create `e2e/specs/02-categories.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo } from "../helpers";

test("an admin can create a category, see it listed, and remove it", async () => {
  const page = await connectToApp();
  await login(page);

  await navigateTo(page, "Categories");
  await expect(page.getByRole("heading", { name: "Categories" })).toBeVisible();

  const name = `E2E Category ${Date.now()}`;
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(name);
  await page.getByRole("button", { name: "Save" }).click();

  const row = page.getByRole("row", { name: new RegExp(name) });
  await expect(row).toBeVisible({ timeout: 10_000 });

  await row.getByRole("button", { name: "Remove" }).click();
  await expect(row).not.toBeVisible({ timeout: 10_000 });
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/02-categories.spec.ts`
Expected: PASS — 1 passed.

- [ ] **Step 3: Commit**

```bash
git add e2e/specs/02-categories.spec.ts
git commit -m "test(e2e): add categories spec"
```

---

### Task 4: 03-products.spec.ts

**Files:**
- Create: `e2e/specs/03-products.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `navigateTo`, `pickFromCombobox` from `e2e/helpers.ts` (Task 2).

This spec creates its own category first (products require an existing category, and depending on 02-categories' data would violate spec independence).

- [ ] **Step 1: Write the spec**

Create `e2e/specs/03-products.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox, fillMoneyField } from "../helpers";

test("an admin can create a product under a category and find it from the POS search", async () => {
  const page = await connectToApp();
  await login(page);

  // Create a category for this product (self-contained -- doesn't depend on
  // 02-categories.spec.ts having run).
  const categoryName = `E2E Category ${Date.now()}`;
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(categoryName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(categoryName) })).toBeVisible({ timeout: 10_000 });

  // Create the product.
  const productName = `E2E Product ${Date.now()}`;
  const sku = `E2E-SKU-${Date.now()}`;
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(productName);
  await page.getByLabel("Barcode / SKU").fill(sku);
  await pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").first(), categoryName);
  await fillMoneyField(page, "Retail price", "120.00");
  await fillMoneyField(page, "Wholesale price", "100.00");
  await page.getByLabel("Opening stock").fill("50");
  await page.getByRole("button", { name: "Save" }).click();

  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  // Verify it's searchable from POS.
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await expect(page.getByRole("button", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  // Cleanup: deactivate the product (Remove is admin-only, matches the
  // page's own gating).
  await navigateTo(page, "Products");
  await page.getByRole("row", { name: new RegExp(productName) }).getByRole("button", { name: "Remove" }).click();
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/03-products.spec.ts`
Expected: PASS — 1 passed.

- [ ] **Step 3: Commit**

```bash
git add e2e/specs/03-products.spec.ts
git commit -m "test(e2e): add products spec"
```

---

### Task 5: 04-pos-sale.spec.ts

**Files:**
- Create: `e2e/specs/04-pos-sale.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `navigateTo`, `pickFromCombobox` from `e2e/helpers.ts` (Task 2).

A sale always requires a customer selected (`PaymentDialog.tsx`'s `canConfirm = hasCustomer && ...` — true even for a cash sale), so this spec creates its own product and its own customer, then completes a full checkout.

- [ ] **Step 1: Write the spec**

Create `e2e/specs/04-pos-sale.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox, fillMoneyField } from "../helpers";

test("completes a full cash sale from product search through payment", async () => {
  const page = await connectToApp();
  await login(page);

  // Self-contained setup: category, product, customer.
  const categoryName = `E2E Category ${Date.now()}`;
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(categoryName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(categoryName) })).toBeVisible({ timeout: 10_000 });

  const productName = `E2E Sale Product ${Date.now()}`;
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(productName);
  await page.getByLabel("Barcode / SKU").fill(`E2E-SALE-${Date.now()}`);
  await pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").first(), categoryName);
  await fillMoneyField(page, "Retail price", "100.00");
  await fillMoneyField(page, "Wholesale price", "80.00");
  await page.getByLabel("Opening stock").fill("20");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const customerName = `E2E Sale Customer ${Date.now()}`;
  await navigateTo(page, "Customers");
  await page.getByRole("button", { name: "New customer" }).click();
  await page.getByLabel("Name").fill(customerName);
  await page.getByLabel("Phone").fill("555-0100");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(customerName) })).toBeVisible({ timeout: 10_000 });

  // Make the sale.
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();

  await pickFromCombobox(page, page.getByRole("combobox").first(), `${customerName} (retail)`, "Search customer…", customerName);

  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("100.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();

  // PosPage navigates to /invoices?justSold=<id> on success, and
  // InvoicesPage auto-opens the sale's detail dialog.
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  await expect(page.getByRole("heading", { name: "Invoices" })).toBeVisible();

  // Close it -- specs run serially against one shared app instance, and a
  // left-open modal blocks the next spec's nav-bar clicks and other
  // interactions from the moment it starts.
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/04-pos-sale.spec.ts`
Expected: PASS — 1 passed.

- [ ] **Step 3: Commit**

```bash
git add e2e/specs/04-pos-sale.spec.ts
git commit -m "test(e2e): add pos sale spec"
```

---

### Task 6: 05-customers-credit.spec.ts

**Files:**
- Create: `e2e/specs/05-customers-credit.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `navigateTo`, `pickFromCombobox` from `e2e/helpers.ts` (Task 2).

Exercises a credit sale (balance increases) followed by receiving a payment (balance decreases) — the balance-delta sync path.

- [ ] **Step 1: Write the spec**

Create `e2e/specs/05-customers-credit.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox, fillMoneyField } from "../helpers";

test("a credit sale increases a customer's due balance and receiving payment reduces it", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Category ${Date.now()}`;
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(categoryName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(categoryName) })).toBeVisible({ timeout: 10_000 });

  const productName = `E2E Credit Product ${Date.now()}`;
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(productName);
  await page.getByLabel("Barcode / SKU").fill(`E2E-CREDIT-${Date.now()}`);
  await pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").first(), categoryName);
  await fillMoneyField(page, "Retail price", "500.00");
  await fillMoneyField(page, "Wholesale price", "400.00");
  await page.getByLabel("Opening stock").fill("10");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const customerName = `E2E Credit Customer ${Date.now()}`;
  await navigateTo(page, "Customers");
  await page.getByRole("button", { name: "New customer" }).click();
  await page.getByLabel("Name").fill(customerName);
  await page.getByLabel("Phone").fill("555-0200");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(customerName) })).toBeVisible({ timeout: 10_000 });

  // Full-credit sale: pay via CREDIT (no cash tendered).
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await pickFromCombobox(page, page.getByRole("combobox").first(), `${customerName} (retail)`, "Search customer…", customerName);
  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CREDIT" }).click();
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  // Close it -- it's a modal blocking the nav bar (and the next spec's
  // clicks, since specs share one running app instance).
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  // Balance now shows Rs 500.00 due. Search by the (unique, timestamped)
  // name -- accumulated E2E test customers from prior runs mean the
  // unfiltered default page may not include this one.
  await navigateTo(page, "Customers");
  await page.getByPlaceholder("Search name…").fill(customerName);
  const row = page.getByRole("row", { name: new RegExp(customerName) });
  await expect(row).toContainText("500.00", { timeout: 10_000 });

  // Receive a partial payment and confirm the due amount drops.
  await row.getByRole("button", { name: "Receive payment" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await fillMoneyField(page, "Amount", "200.00");
  await page.getByRole("button", { name: "Record payment" }).click();

  await expect(row).toContainText("300.00", { timeout: 10_000 });
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/05-customers-credit.spec.ts`
Expected: PASS — 1 passed. If the balance text assertion fails on exact formatting, check `formatMoney`'s actual output (`src/domain/money.ts`) — it may render as "Rs 500.00" or with thousands separators; `toContainText("500.00")` is a substring match so it should tolerate a currency prefix, but adjust the expected substring if the real format differs (e.g. no decimal point, different grouping).

- [ ] **Step 3: Commit**

```bash
git add e2e/specs/05-customers-credit.spec.ts
git commit -m "test(e2e): add customer credit sale and payment spec"
```

---

### Task 7: 06-purchases.spec.ts

**Files:**
- Create: `e2e/specs/06-purchases.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `navigateTo`, `pickFromCombobox` from `e2e/helpers.ts` (Task 2).

Supplier is optional in the purchase form (`PurchaseFormDialog.tsx`), so this spec doesn't need to create one.

- [ ] **Step 1: Write the spec**

Create `e2e/specs/06-purchases.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox, fillMoneyField } from "../helpers";

test("recording a purchase increases the product's stock quantity", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Category ${Date.now()}`;
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(categoryName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(categoryName) })).toBeVisible({ timeout: 10_000 });

  const productName = `E2E Purchase Product ${Date.now()}`;
  const openingStock = 10;
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(productName);
  await page.getByLabel("Barcode / SKU").fill(`E2E-PURCHASE-${Date.now()}`);
  await pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").first(), categoryName);
  await fillMoneyField(page, "Retail price", "50.00");
  await fillMoneyField(page, "Wholesale price", "40.00");
  await page.getByLabel("Opening stock").fill(String(openingStock));
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const purchasedQty = 15;
  await navigateTo(page, "Purchases");
  await page.getByRole("button", { name: "New purchase" }).click();
  await page.getByRole("button", { name: "+ Add line" }).click();
  await pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").last(), productName);
  await page.getByPlaceholder("Qty").fill(String(purchasedQty));
  await page.getByRole("button", { name: "Record purchase" }).click();

  await expect(page.getByText("Purchase recorded — stock updated")).toBeVisible({ timeout: 10_000 });

  await navigateTo(page, "Products");
  const expectedStock = openingStock + purchasedQty;
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toContainText(
    String(expectedStock),
    { timeout: 10_000 },
  );
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/06-purchases.spec.ts`
Expected: PASS — 1 passed.

- [ ] **Step 3: Commit**

```bash
git add e2e/specs/06-purchases.spec.ts
git commit -m "test(e2e): add purchases spec"
```

---

### Task 8: 07-reports.spec.ts

**Files:**
- Create: `e2e/specs/07-reports.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `navigateTo`, `pickFromCombobox` from `e2e/helpers.ts` (Task 2).

Self-contained (makes its own sale, doesn't depend on 04-pos-sale's ordering), then verifies `SummaryCards`'s Sales count and Revenue figure reflect it.

- [ ] **Step 1: Write the spec**

Create `e2e/specs/07-reports.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox, fillMoneyField } from "../helpers";

test("a completed sale increases today's Sales count and Revenue on the Reports page", async () => {
  const page = await connectToApp();
  await login(page);

  // SummaryCards.tsx nests each card as Card > CardHeader > CardTitle (the
  // label) and Card > CardContent > p (the value) -- CardTitle and the
  // value are siblings' children two levels up from the label, so two ".."
  // hops (CardTitle -> CardHeader -> Card) reach the Card that also
  // contains the value. "Sales" also appears as a column header further
  // down the page (CashierBreakdownTable), but SummaryCards renders first
  // in document order, so .first() picks the summary card's label.
  await navigateTo(page, "Reports");
  const salesCard = page.getByText("Sales", { exact: true }).first().locator("..").locator("..");
  const salesCountBefore = Number((await salesCard.getByText(/^\d+$/).innerText()).trim());

  const categoryName = `E2E Category ${Date.now()}`;
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(categoryName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(categoryName) })).toBeVisible({ timeout: 10_000 });

  const productName = `E2E Report Product ${Date.now()}`;
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(productName);
  await page.getByLabel("Barcode / SKU").fill(`E2E-REPORT-${Date.now()}`);
  await pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").first(), categoryName);
  await fillMoneyField(page, "Retail price", "250.00");
  await fillMoneyField(page, "Wholesale price", "200.00");
  await page.getByLabel("Opening stock").fill("5");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const customerName = `E2E Report Customer ${Date.now()}`;
  await navigateTo(page, "Customers");
  await page.getByRole("button", { name: "New customer" }).click();
  await page.getByLabel("Name").fill(customerName);
  await page.getByLabel("Phone").fill("555-0300");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(customerName) })).toBeVisible({ timeout: 10_000 });

  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await pickFromCombobox(page, page.getByRole("combobox").first(), `${customerName} (retail)`, "Search customer…", customerName);
  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("250.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  // Close it -- it's a modal blocking the nav bar (and the next spec's
  // clicks, since specs share one running app instance).
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  await navigateTo(page, "Reports");
  await expect(async () => {
    const text = await salesCard.getByText(/^\d+$/).innerText();
    expect(Number(text.trim())).toBe(salesCountBefore + 1);
  }).toPass({ timeout: 15_000 });

  // Same reasoning as salesCard: "Revenue" also appears as a column header
  // in CashierBreakdownTable and TopProductsTable, both of which render
  // after SummaryCards, so .first() picks the summary card's label.
  const revenueCard = page.getByText("Revenue", { exact: true }).first().locator("..").locator("..");
  await expect(revenueCard).toContainText("250.00");
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/07-reports.spec.ts`
Expected: PASS — 1 passed.

- [ ] **Step 3: Commit**

```bash
git add e2e/specs/07-reports.spec.ts
git commit -m "test(e2e): add reports spec"
```

---

### Task 9: 08-roles.spec.ts

**Files:**
- Create: `e2e/specs/08-roles.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `logout`, `navigateTo` from `e2e/helpers.ts` (Task 2).

Self-provisions a cashier user via the UI (no seed script changes) and confirms admin-only nav is both hidden and blocked at the route level for that user, mirroring the existing vitest coverage in `App.test.tsx` but against the real backend.

- [ ] **Step 1: Write the spec**

Create `e2e/specs/08-roles.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, logout, navigateTo } from "../helpers";

test("a cashier cannot see or directly navigate to admin-only areas", async () => {
  const page = await connectToApp();
  await login(page);

  // Deactivated users still show up in the Users table (UsersTab.tsx lists
  // every user regardless of active state), so a static name would collide
  // with a previous run's now-inactive row and break the row locator below
  // -- give this run's cashier a unique name too, not just a unique username.
  const name = `E2E Cashier ${Date.now()}`;
  const username = `e2e-cashier-${Date.now()}`;
  const pin = "4321";
  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Users" }).click();
  await page.getByRole("button", { name: "New user" }).click();
  await page.getByLabel("Name").fill(name);
  await page.getByLabel("Username").fill(username);
  await page.locator("#newUserPin").fill(pin);
  // Role defaults to "cashier" -- no combobox interaction needed.
  await page.getByRole("button", { name: "Create user" }).click();
  await expect(page.getByText(name)).toBeVisible({ timeout: 10_000 });

  await logout(page);
  await login(page, username, pin);
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible({ timeout: 15_000 });

  for (const label of ["Categories", "Suppliers", "Purchases", "Reports", "Settings"]) {
    await expect(page.getByRole("button", { name: label, exact: true })).not.toBeVisible();
  }

  // Direct navigation via the hash router must also be blocked at the route
  // level (RequireRole), not just hidden from the nav.
  await page.evaluate(() => {
    location.hash = "#/reports";
  });
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible({ timeout: 10_000 });
  expect(page.url()).toContain("#/dashboard");

  // Cleanup: log back in as admin and deactivate the cashier this spec
  // created (UsersTab.tsx supports deactivation; a user can't deactivate
  // their own account, so this must happen as admin, not as the cashier).
  await logout(page);
  await login(page);
  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Users" }).click();
  await page
    .getByRole("row", { name })
    .getByRole("button", { name: "Deactivate" })
    .click();
  await expect(page.getByRole("row", { name })).toContainText("Inactive", { timeout: 10_000 });
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/08-roles.spec.ts`
Expected: PASS — 1 passed.

- [ ] **Step 3: Commit**

```bash
git add e2e/specs/08-roles.spec.ts
git commit -m "test(e2e): add roles spec"
```

---

### Task 10: 09-backup-restore.spec.ts

**Files:**
- Create: `e2e/specs/09-backup-restore.spec.ts`

**Interfaces:**
- Consumes: `connectToApp`, `login`, `navigateTo` from `e2e/helpers.ts` (Task 2).

**MUST be the last spec file** (alphabetically `09-` already sorts last among the ten files) — `restore_backup` force-restarts the whole app process (`restart_app()` in `src-tauri/src/commands/backup.rs`), which would disrupt any spec running after it in the same launched instance.

- [ ] **Step 1: Write the spec**

Create `e2e/specs/09-backup-restore.spec.ts`:

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo } from "../helpers";

// Runs last -- restore_backup force-restarts the whole app process
// (restart_app() in backup.rs), which would break any spec after this one.
test("an admin can back up the database and then restore from that backup", async () => {
  const page = await connectToApp();
  await login(page);

  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Backup" }).click();

  await page.getByRole("button", { name: "Back up now" }).click();
  await expect(page.getByText(/Backup created: novapos-backup-/)).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText(/novapos-backup-.*\.sqlite/).first()).toBeVisible();

  await page.getByRole("button", { name: "Restore", exact: true }).first().click();
  await expect(page.getByRole("dialog", { name: /Restore from/ })).toBeVisible();
  await page.getByRole("button", { name: "Confirm restore" }).click();

  await expect(page.getByRole("heading", { name: "Restoring…" })).toBeVisible({ timeout: 10_000 });

  // The app process exits and relaunches itself (restart_app()) -- wait for
  // the CDP endpoint to drop and come back, then reconnect.
  await expect(async () => {
    const res = await fetch("http://localhost:9222/json/version").catch(() => null);
    expect(res?.ok).toBeTruthy();
  }).toPass({ timeout: 30_000, intervals: [500] });

  const reconnected = await connectToApp();
  await expect(reconnected.locator("#username")).toBeVisible({ timeout: 15_000 });
});
```

- [ ] **Step 2: Run it**

Run: `npm run test:e2e -- e2e/specs/09-backup-restore.spec.ts`
Expected: PASS — 1 passed. If the reconnect-after-restart step is flaky (the old CDP connection may briefly still respond while the process is exiting, then genuinely drop, then come back on relaunch), the `toPass` retry loop should absorb this, but if it doesn't, widen `intervals` or add a short fixed delay (`await page.waitForTimeout(2_000)`) before starting the polling loop to let the exit fully complete first.

- [ ] **Step 3: Run the whole e2e suite twice in a row**

Run: `npm run test:e2e` (all 9 spec files, twice back to back)
Expected: PASS both times — 10 passed each run (01-auth has 2 tests, the other 8 specs have 1 each). Running twice proves specs correctly reset state for each other and aren't relying on a fresh-database first run to pass.

- [ ] **Step 4: Run the existing suites once more to confirm no regressions**

Run: `cd src-tauri && cargo test -- --test-threads=1`, `npm test -- --run`, `npm run build`
Expected: all three clean.

- [ ] **Step 5: Commit**

```bash
git add e2e/specs/09-backup-restore.spec.ts
git commit -m "test(e2e): add backup/restore spec"
```
