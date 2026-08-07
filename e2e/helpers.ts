import { chromium, expect, type Locator, type Page } from "@playwright/test";

// 127.0.0.1, not "localhost" -- this machine's DNS resolves "localhost" to
// ::1 (IPv6) first, and WebView2's CDP server only ever binds the IPv4
// loopback. Node's fetch() silently falls back across both (Happy Eyeballs),
// masking the mismatch, but playwright-core's connectOverCDP does not --  it
// fails outright with ECONNREFUSED on ::1 whenever "localhost" resolves that
// way, which is far more likely to surface right after a reconnect (see
// 10-backup-restore.spec.ts) than at each spec's initial connect.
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
//
// Locator.isVisible()'s `timeout` option is ignored (deprecated no-op in
// Playwright) -- it returns an instantaneous DOM snapshot, not a wait. Using
// it here previously meant a mid-render app (neither locator matching yet)
// silently fell through with nothing logged out, and the next line's
// #username.fill() blocked for the full test timeout instead of failing fast.
async function ensureLoggedOut(page: Page): Promise<void> {
  const loginUsername = page.locator("#username");
  const logoutButton = page.getByRole("button", { name: "Log out" });
  await loginUsername.or(logoutButton).first().waitFor({ state: "visible", timeout: 10_000 });
  if (await loginUsername.isVisible()) return;
  await logoutButton.click();
  await loginUsername.waitFor({ state: "visible", timeout: 5_000 });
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
// "Purchases" vs a hypothetical "Purchase Report"). Layout.tsx disables a
// route's own nav button while that route is active (`disabled={location.
// pathname === route.path}`), so navigating to the page a spec is already
// on -- e.g. a helper like removeProduct() that unconditionally navigates
// to Products, called right after the spec's own code already did the same
// -- would otherwise click a permanently-disabled button and hang for the
// full test timeout. Skip the click if we're already there.
export async function navigateTo(page: Page, label: string): Promise<void> {
  const button = page.getByRole("button", { name: label, exact: true });
  if (await button.isDisabled()) return;
  await button.click();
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
// default page, or sit far enough down a long list that a plain click needs
// to scroll it into view (a source of real 30s hangs -- see 04-pos-sale
// history). Pass `searchPlaceholder` (the combobox's own placeholder text,
// e.g. "Search customer…" or "Pick category") for any SearchCombobox-backed
// trigger to type into its search input first. Omit it only for a genuine
// Radix Select trigger (e.g. a page-level filter dropdown), which has no
// search input and always shows its full fixed option list.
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

// Shared setup used by every spec that needs a category/product/customer to
// exist -- factored out so the fix for a shared bug (e.g. the search-typed
// combobox selection in pickFromCombobox above) lands in one place instead
// of five near-identical copies, and so removeCategory/removeProduct below
// can be a one-line addition per spec rather than a second copy-paste.

export async function createCategory(page: Page, name: string): Promise<void> {
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(name);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(name) })).toBeVisible({ timeout: 10_000 });
}

// CategoriesPage loads the full list unpaginated (categoriesRepo.watchAll)
// and ProductFormDialog's Category picker filters that same in-memory list
// client-side -- deactivate() is a soft flag flip (categories.ts), safe to
// call even though the category may already have products/sales referencing
// it. Every spec that creates a category removes it here so this list stays
// bounded run over run instead of growing indefinitely (the growth that
// caused 04-pos-sale's combobox-click hangs before pickFromCombobox started
// searching instead of scrolling).
export async function removeCategory(page: Page, name: string): Promise<void> {
  await navigateTo(page, "Categories");
  const row = page.getByRole("row", { name: new RegExp(name) });
  await row.getByRole("button", { name: "Remove" }).click();
  await expect(row).not.toBeVisible({ timeout: 10_000 });
}

export async function createProduct(
  page: Page,
  opts: {
    name: string;
    sku: string;
    categoryName: string;
    retailPrice: string;
    wholesalePrice: string;
    openingStock: string;
    costPrice?: string;
  },
): Promise<void> {
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(opts.name);
  await page.getByLabel("Barcode / SKU").fill(opts.sku);
  await pickFromCombobox(
    page,
    page.getByRole("dialog", { name: "New product" }).getByRole("combobox").first(),
    opts.categoryName,
    "Pick category",
  );
  if (opts.costPrice) await fillMoneyField(page, "Cost price", opts.costPrice);
  await fillMoneyField(page, "Retail price", opts.retailPrice);
  await fillMoneyField(page, "Wholesale price", opts.wholesalePrice);
  await page.getByLabel("Opening stock").fill(opts.openingStock);
  await page.getByRole("button", { name: "Save" }).click();
  // Products' listPage is ordered by name, so accumulated "E2E ..." rows
  // from prior runs can push a fresh one off the first unfiltered page.
  await page.getByPlaceholder("Search name…").fill(opts.name);
  await expect(page.getByRole("row", { name: new RegExp(opts.name) })).toBeVisible({ timeout: 10_000 });
}

// Remove is a soft deactivate, admin-only, matching ProductsPage's own
// gating -- safe to call even after the product has stock movements or sale
// lines against it. Navigating here resets the page's own search filter, so
// it needs refilling before the row is findable again.
export async function removeProduct(page: Page, name: string): Promise<void> {
  await navigateTo(page, "Products");
  await page.getByPlaceholder("Search name…").fill(name);
  const row = page.getByRole("row", { name: new RegExp(name) });
  await row.getByRole("button", { name: "Remove" }).click();
  await expect(row).not.toBeVisible({ timeout: 10_000 });
}

// Customers have no deactivate/remove UI at all (matches this project's Data
// Isolation design decision), so unlike category/product there is no
// removeCustomer to pair with this.
export async function createCustomer(page: Page, name: string, phone: string): Promise<void> {
  await navigateTo(page, "Customers");
  await page.getByRole("button", { name: "New customer" }).click();
  await page.getByLabel("Name").fill(name);
  await page.getByLabel("Phone").fill(phone);
  await page.getByRole("button", { name: "Save" }).click();
  await page.getByPlaceholder("Search name…").fill(name);
  await expect(page.getByRole("row", { name: new RegExp(name) })).toBeVisible({ timeout: 10_000 });
}
