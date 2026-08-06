import { test, expect } from "@playwright/test";
import {
  connectToApp,
  login,
  navigateTo,
  pickFromCombobox,
  fillMoneyField,
  createCategory,
  createProduct,
  createCustomer,
  removeProduct,
  removeCategory,
} from "../helpers";

test("a credit sale increases a customer's due balance and receiving payment reduces it", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Category ${Date.now()}`;
  await createCategory(page, categoryName);

  const productName = `E2E Credit Product ${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku: `E2E-CREDIT-${Date.now()}`,
    categoryName,
    retailPrice: "500.00",
    wholesalePrice: "400.00",
    openingStock: "10",
  });

  const customerName = `E2E Credit Customer ${Date.now()}`;
  await createCustomer(page, customerName, "555-0200");

  // Full-credit sale: pay via CREDIT (no cash tendered).
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  // Search by name -- accumulated E2E test customers from prior runs can push
  // a freshly-created one off the combobox's default unfiltered first page.
  await pickFromCombobox(
    page,
    page.getByRole("combobox").first(),
    `${customerName} (retail)`,
    "Search customer…",
    customerName,
  );
  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CREDIT" }).click();
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });

  // Close the invoice detail dialog -- it's a modal that blocks the nav bar.
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  // Balance now shows Rs 500.00 due. Search by the (unique, timestamped) name
  // so the row is found regardless of how many other customers/pages exist.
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

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
