import type { Page } from "@playwright/test";

export async function login(page: Page, email: string, password: string) {
  await page.goto("/login");
  await page.getByLabel("Email").fill(email);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL("**/");
}

export const ADMIN = { email: "admin@novapos.test", password: "admin123" };
export const CASHIER = { email: "cashier@novapos.test", password: "cashier123" };

export async function scan(page: Page, sku: string) {
  const box = page.getByPlaceholder(/scan barcode/i);
  await box.fill(sku);
  await box.press("Enter");
}

/** Every sale requires a customer (PaymentDialog/salesRepo.commitSale — see PosPage.test.tsx),
 * and Task 7's seed.mjs only seeds one customer: wholesale "Kamal Stores". Selecting it is a
 * required precondition for completing any POS sale in e2e, which puts every POS journey on
 * wholesale pricing (see task-23-report.md for the full analysis). */
export async function selectKamalStores(page: Page) {
  await page.getByRole("combobox").first().click();
  await page.getByRole("option", { name: /Kamal Stores/ }).click();
}

/** Retail counterpart to selectKamalStores, backed by the "Walk-in Retail" customer seeded
 * in scripts/seed.mjs. Use this for journeys that are meant to exercise retail pricing —
 * selecting Kamal Stores (wholesale) would silently shift unit prices and every downstream
 * total/discount/change figure. */
export async function selectWalkInRetail(page: Page) {
  await page.getByRole("combobox").first().click();
  await page.getByRole("option", { name: /Walk-in Retail/ }).click();
}
