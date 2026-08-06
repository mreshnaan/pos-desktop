import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox, fillMoneyField } from "../helpers";

test("a credit sale increases a customer's due balance and receiving payment reduces it", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Category ${Date.now()}`;
  await navigateTo(page, "Categories");
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(categoryName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(categoryName) })).toBeVisible({ timeout: 10_000 });

  const productName = `E2E Credit Product ${Date.now()}`;
  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await page.getByLabel("Name").fill(productName);
  await page.getByLabel("Barcode / SKU").fill(`E2E-CREDIT-${Date.now()}`);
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
  await fillMoneyField(page, "Retail price", "500.00");
  await fillMoneyField(page, "Wholesale price", "400.00");
  await page.getByLabel("Opening stock").fill("10");
  await page.getByRole("button", { name: "Save" }).click();
  // Products' listPage is ordered by name, so accumulated "E2E ..." rows
  // from prior runs can push a fresh one off the first unfiltered page.
  await page.getByPlaceholder("Search name…").fill(productName);
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const customerName = `E2E Credit Customer ${Date.now()}`;
  await navigateTo(page, "Customers");
  await page.getByRole("button", { name: "New customer" }).click();
  await page.getByLabel("Name").fill(customerName);
  await page.getByLabel("Phone").fill("555-0200");
  await page.getByRole("button", { name: "Save" }).click();
  // Same accumulation risk as Products above.
  await page.getByPlaceholder("Search name…").fill(customerName);
  await expect(page.getByRole("row", { name: new RegExp(customerName) })).toBeVisible({ timeout: 10_000 });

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
});
