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
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  // The customer combobox placeholder text doesn't expose as an accessible name
  // in Radix, so just get the combobox by role (should be the only one on POS page).
  const customerCombobox = page.getByRole("combobox").first();
  await pickFromCombobox(page, customerCombobox, `${customerName} (retail)`);

  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("100.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();

  // PosPage navigates to /invoices?justSold=<id> on success, and
  // InvoicesPage auto-opens the sale's detail dialog.
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  await expect(page.getByRole("heading", { name: "Invoices" })).toBeVisible();
});
