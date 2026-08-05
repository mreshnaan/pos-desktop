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
