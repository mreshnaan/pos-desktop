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
  // Category's combobox trigger doesn't expose its selected text as an
  // accessible name in a real browser (role="combobox" isn't a "name from
  // content" ARIA role), so a name-filtered lookup finds nothing -- and an
  // unscoped page.getByRole("dialog") is ambiguous once the category picker
  // itself is open, since its Popover content also carries role="dialog".
  // Scope to the actual form dialog by its own accessible name instead.
  // Type into the search box too: the category list is unpaginated and
  // accumulates "E2E ..." rows across every prior run, so the freshly
  // created category can be far enough down the list that a plain click
  // needs to scroll a long popover into view -- typing narrows it to one
  // match and avoids that scroll/timing flakiness.
  await pickFromCombobox(
    page,
    page.getByRole("dialog", { name: "New product" }).getByRole("combobox").first(),
    categoryName,
    "Pick category",
  );
  await fillMoneyField(page, "Retail price", "120.00");
  await fillMoneyField(page, "Wholesale price", "100.00");
  await page.getByLabel("Opening stock").fill("50");
  await page.getByRole("button", { name: "Save" }).click();

  // Products' listPage is ordered by name (not creation time), so
  // accumulated "E2E ..." rows from prior runs can push a fresh one off the
  // first unfiltered page -- filter by the (unique, timestamped) name first.
  await page.getByPlaceholder("Search name…").fill(productName);
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  // Verify it's searchable from POS.
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await expect(page.getByRole("button", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  // Cleanup: deactivate the product (Remove is admin-only, matches the
  // page's own gating). Navigating away and back resets the page's own
  // search filter, so it needs refilling here too.
  await navigateTo(page, "Products");
  await page.getByPlaceholder("Search name…").fill(productName);
  await page.getByRole("row", { name: new RegExp(productName) }).getByRole("button", { name: "Remove" }).click();
});
