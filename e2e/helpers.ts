import { chromium, type Locator, type Page } from "@playwright/test";

// 127.0.0.1, not "localhost" -- this machine's DNS resolves "localhost" to
// ::1 (IPv6) first, and WebView2's CDP server only ever binds the IPv4
// loopback. Node's fetch() silently falls back across both (Happy Eyeballs),
// masking the mismatch, but playwright-core's connectOverCDP does not --  it
// fails outright with ECONNREFUSED on ::1 whenever "localhost" resolves that
// way, which is far more likely to surface right after a reconnect (see
// 09-backup-restore.spec.ts) than at each spec's initial connect.
const CDP_URL = "http://127.0.0.1:9222";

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
//
// SearchCombobox's popover shows only its first unfiltered page of results
// until something is typed into its search input -- and this app's local
// Postgres accumulates "E2E ..." test rows across every e2e run (customers
// have no deactivate/delete UI at all, matching this plan's own Data
// Isolation section), so a freshly-created row can easily fall outside that
// default page. Pass `searchPlaceholder` (the combobox's own placeholder
// text, e.g. "Search customer…") for any SearchCombobox-backed trigger to
// type into its search input first, so the match is always findable
// regardless of how much prior test data has piled up. Omit it for Radix
// Select triggers (e.g. the Category field), which have no search input and
// always show their full fixed option list.
//
// `searchText` defaults to `optionText` but can be passed separately when
// they differ -- e.g. the customer combobox's listbox entries read
// "Name (retail)"/"Name (wholesale)" (SearchCombobox.tsx's getLabel), but
// the search itself is a server-side prefix match on the raw customer name
// alone (do_search_customers_by_name: `name LIKE '{prefix}%'`), so typing
// the full "Name (retail)" string would never match anything.
export async function pickFromCombobox(
  page: Page,
  trigger: Locator,
  optionText: string,
  searchPlaceholder?: string,
  searchText: string = optionText,
): Promise<void> {
  await trigger.click();
  if (searchPlaceholder) {
    await page.getByPlaceholder(searchPlaceholder).fill(searchText);
  }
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
