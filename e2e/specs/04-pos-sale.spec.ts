import { test, expect } from "@playwright/test";
import {
  connectToApp,
  login,
  navigateTo,
  pickFromCombobox,
  createCategory,
  createProduct,
  createCustomer,
  removeProduct,
  removeCategory,
} from "../helpers";

test("completes a full cash sale from product search through payment", async () => {
  const page = await connectToApp();
  await login(page);

  // Self-contained setup: category, product, customer.
  const categoryName = `E2E Category ${Date.now()}`;
  await createCategory(page, categoryName);

  const productName = `E2E Sale Product ${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku: `E2E-SALE-${Date.now()}`,
    categoryName,
    retailPrice: "100.00",
    wholesalePrice: "80.00",
    openingStock: "20",
  });

  const customerName = `E2E Sale Customer ${Date.now()}`;
  await createCustomer(page, customerName, "555-0100");

  // Make the sale.
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  // The customer combobox's placeholder text doesn't expose as an accessible
  // name in a real browser, so just get the combobox by role (should be the
  // only one on the POS page). Search by name -- accumulated E2E test
  // customers from prior runs can push a freshly-created one off the
  // combobox's default unfiltered first page.
  const customerCombobox = page.getByRole("combobox").first();
  await pickFromCombobox(page, customerCombobox, `${customerName} (retail)`, "Search customer…", customerName);

  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("100.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();

  // PosPage navigates to /invoices?justSold=<id> on success, and
  // InvoicesPage auto-opens the sale's detail dialog.
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  // The dialog renders via a Portal, so its visibility alone doesn't prove
  // InvoicesPage's own header has mounted (it can still be behind its own
  // data-loading state) -- no explicit timeout here previously meant this
  // used Playwright's 5s default, tight enough to flake under ordinary
  // timing variance even after the sale genuinely succeeded.
  await expect(page.getByRole("heading", { name: "Invoices" })).toBeVisible({ timeout: 10_000 });

  // Close the dialog -- specs run serially against one shared app instance,
  // and a left-open modal blocks the next spec's nav-bar clicks and other
  // interactions from the moment it starts.
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
