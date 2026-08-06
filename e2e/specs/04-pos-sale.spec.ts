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
  // InvoicesPage's own page-level "Invoices" <h1> is a sibling of this
  // dialog, and Radix's Dialog primitive marks siblings aria-hidden once
  // the dialog is open -- checking for that heading here can never
  // reliably pass while the dialog is still open (this isn't a timing
  // issue a longer wait fixes; two earlier attempts at exactly that both
  // still flaked). Assert something inside the dialog itself instead: its
  // own heading is the invoice number (InvoiceDetailDialog), which is both
  // unaffected by the aria-hidden background and stronger proof the right
  // sale actually opened.
  await expect(page.getByRole("dialog").getByRole("heading", { name: /^INV-/ })).toBeVisible();

  // Close the dialog -- specs run serially against one shared app instance,
  // and a left-open modal blocks the next spec's nav-bar clicks and other
  // interactions from the moment it starts.
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
