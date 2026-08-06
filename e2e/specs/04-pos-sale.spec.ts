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
  await fillMoneyField(page, "Retail price", "100.00");
  await fillMoneyField(page, "Wholesale price", "80.00");
  await page.getByLabel("Opening stock").fill("20");
  await page.getByRole("button", { name: "Save" }).click();
  // Products' listPage is ordered by name, so accumulated "E2E ..." rows
  // from prior runs can push a fresh one off the first unfiltered page.
  await page.getByPlaceholder("Search name…").fill(productName);
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const customerName = `E2E Sale Customer ${Date.now()}`;
  await navigateTo(page, "Customers");
  await page.getByRole("button", { name: "New customer" }).click();
  await page.getByLabel("Name").fill(customerName);
  await page.getByLabel("Phone").fill("555-0100");
  await page.getByRole("button", { name: "Save" }).click();
  // Same accumulation risk as Products above.
  await page.getByPlaceholder("Search name…").fill(customerName);
  await expect(page.getByRole("row", { name: new RegExp(customerName) })).toBeVisible({ timeout: 10_000 });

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
  await expect(page.getByRole("heading", { name: "Invoices" })).toBeVisible();

  // Close the dialog -- specs run serially against one shared app instance,
  // and a left-open modal blocks the next spec's nav-bar clicks and other
  // interactions from the moment it starts.
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });
});
