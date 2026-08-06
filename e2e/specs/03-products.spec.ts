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
  // Radix Select's trigger doesn't expose its rendered SelectValue text as
  // its accessible name in a real browser (confirmed empirically -- a
  // name-filtered getByRole("combobox", { name: "Pick category" }) matches
  // zero elements here, unlike jsdom/vitest where this component is only
  // ever queried by role with no name filter). Scope to the open dialog's
  // one combobox instead, matching the plan's own established pattern.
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
