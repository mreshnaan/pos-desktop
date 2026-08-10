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

test("POS caps cart additions at available stock and disables an out-of-stock product", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Stock Category ${Date.now()}`;
  await createCategory(page, categoryName);

  const productName = `E2E Stock Cap Product ${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku: `E2E-STOCK-${Date.now()}`,
    categoryName,
    retailPrice: "50.00",
    wholesalePrice: "40.00",
    openingStock: "2",
  });

  const outOfStockName = `E2E Out Of Stock Product ${Date.now()}`;
  await createProduct(page, {
    name: outOfStockName,
    sku: `E2E-OOS-${Date.now()}`,
    categoryName,
    retailPrice: "30.00",
    wholesalePrice: "25.00",
    openingStock: "0",
  });

  const customerName = `E2E Stock Customer ${Date.now()}`;
  await createCustomer(page, customerName, "555-0177");

  await navigateTo(page, "POS");
  const search = page.getByPlaceholder("Scan barcode or type product name… (F2)");
  const row = page.getByRole("row", { name: new RegExp(productName) });

  // Add the only 2 units in stock, one click at a time.
  await search.fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await expect(row).toBeVisible({ timeout: 10_000 });
  await search.fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await expect(row.locator("input[type='number']").first()).toHaveValue("2");

  // A 3rd add attempt must be refused -- cart stays capped at 2, not 3.
  await search.fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await expect(page.getByText(`${productName}: only 2 in stock`)).toBeVisible();
  await expect(row.locator("input[type='number']").first()).toHaveValue("2");

  // A genuinely out-of-stock product can't even be picked from search.
  await search.fill(outOfStockName);
  await expect(page.getByRole("button", { name: new RegExp(outOfStockName) })).toBeDisabled();
  await search.fill("");

  // Selling exactly what's in stock (2) must still succeed -- the cap isn't off-by-one.
  const customerCombobox = page.getByRole("combobox").first();
  await pickFromCombobox(page, customerCombobox, `${customerName} (retail)`, "Search customer…", customerName);
  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("100.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();
  await expect(page.getByRole("dialog").getByRole("heading", { name: /^INV-/ })).toBeVisible({ timeout: 15_000 });
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  await removeProduct(page, productName);
  await removeProduct(page, outOfStockName);
  await removeCategory(page, categoryName);
});
