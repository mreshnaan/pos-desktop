import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, createCategory, createProduct, removeProduct, removeCategory } from "../helpers";

test("an admin can create a product under a category and find it from the POS search", async () => {
  const page = await connectToApp();
  await login(page);

  // Self-contained -- doesn't depend on 02-categories.spec.ts having run.
  const categoryName = `E2E Category ${Date.now()}`;
  await createCategory(page, categoryName);

  const productName = `E2E Product ${Date.now()}`;
  const sku = `E2E-SKU-${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku,
    categoryName,
    retailPrice: "120.00",
    wholesalePrice: "100.00",
    openingStock: "50",
  });

  // Verify it's searchable from POS.
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await expect(page.getByRole("button", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
