import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox, fillMoneyField } from "../helpers";

test("recording a purchase adds stock and appears in the purchases list", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Purchase Category ${Date.now()}`;
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(categoryName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(categoryName) })).toBeVisible({
    timeout: 10_000,
  });

  const productName = `E2E Purchase Product ${Date.now()}`;
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(productName);
  await page.getByLabel("Barcode / SKU").fill(`E2E-PURCHASE-${Date.now()}`);
  // Type into the search box: the category list is unpaginated and
  // accumulates "E2E ..." rows across every prior run, so a plain click can
  // need to scroll a long popover into view -- typing narrows it to one
  // match and avoids that scroll/timing flakiness.
  await pickFromCombobox(
    page,
    page.getByRole("dialog", { name: "New product" }).getByRole("combobox").first(),
    categoryName,
    "Pick category",
  );
  await fillMoneyField(page, "Cost price", "300.00");
  await fillMoneyField(page, "Retail price", "500.00");
  await fillMoneyField(page, "Wholesale price", "400.00");
  await page.getByLabel("Opening stock").fill("0");
  await page.getByRole("button", { name: "Save" }).click();
  // Products' listPage is ordered alphabetically by name (not by creation time),
  // so accumulated "E2E ..." rows from prior runs can push a fresh one off the
  // first page -- filter by the (unique, timestamped) name first.
  await page.getByPlaceholder("Search name…").fill(productName);
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({
    timeout: 10_000,
  });

  const supplierName = `E2E Supplier ${Date.now()}`;
  await navigateTo(page, "Suppliers");
  await page.getByRole("button", { name: "New supplier" }).click();
  await page.getByLabel("Name").fill(supplierName);
  await page.getByLabel("Phone").fill("555-0300");
  await page.getByRole("button", { name: "Save" }).click();
  // Same ordered-by-name accumulation risk as Products above.
  await page.getByPlaceholder("Search name…").fill(supplierName);
  await expect(page.getByRole("row", { name: new RegExp(supplierName) })).toBeVisible({
    timeout: 10_000,
  });

  await navigateTo(page, "Purchases");
  await page.getByRole("button", { name: "New purchase" }).click();
  // Name-scoped: a closed SearchCombobox popover also carries role="dialog"
  // (data-state="closed", left in the DOM by Radix's exit animation), so an
  // unscoped getByRole("dialog") can match two elements once a combobox has
  // been opened and closed earlier in the flow.
  const purchaseDialog = page.getByRole("dialog", { name: "New purchase (stock-in)" });
  await expect(purchaseDialog).toBeVisible();
  // Only one combobox (Supplier) exists in the dialog until a line is added.
  await pickFromCombobox(
    page,
    purchaseDialog.getByRole("combobox").first(),
    supplierName,
    "Search supplier…",
  );
  await page.getByRole("button", { name: "+ Add line" }).click();
  // A second combobox (the line's product picker) now exists -- it's the last
  // one in the dialog. The product was just created, but its SearchCombobox
  // shows only the first unfiltered page of results, and this app's shared
  // Postgres accumulates many "E2E ..." product rows across runs, so search by
  // name first rather than relying on the default unfiltered page.
  await pickFromCombobox(
    page,
    purchaseDialog.getByRole("combobox").last(),
    productName,
    "Search product…",
  );
  await page.getByPlaceholder("Qty").fill("20");
  await page.getByRole("button", { name: "Record purchase" }).click();
  await expect(purchaseDialog).not.toBeVisible({ timeout: 10_000 });

  // Purchases' listPage is ordered by date DESC, so the just-recorded purchase
  // is always on the first page -- no search filter needed here.
  const purchaseRow = page.getByRole("row", { name: new RegExp(supplierName) });
  await expect(purchaseRow).toBeVisible({ timeout: 10_000 });
  // 20 * Rs 300.00 cost price = Rs 6,000.00 total.
  await expect(purchaseRow).toContainText("6,000.00");

  await navigateTo(page, "Products");
  await page.getByPlaceholder("Search name…").fill(productName);
  const productRow = page.getByRole("row", { name: new RegExp(productName) });
  // Scoped to the Stock cell specifically (columns: Name, SKU, Cost, Retail,
  // Wholesale, Stock, Actions -- index 5), not a row-wide text match. The
  // row's raw textContent concatenates adjacent cells with no separator
  // (e.g. "Rs 400.0020"), and productName/its SKU both embed a 13-digit
  // Unix-ms timestamp, so a row-wide substring or regex check for "20" could
  // coincidentally match digits elsewhere in the row even if stock were
  // actually wrong -- silently defeating the whole point of this assertion.
  await expect(productRow.getByRole("cell").nth(5)).toHaveText("20", { timeout: 10_000 });
});
