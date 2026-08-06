import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, pickFromCombobox } from "../helpers";

test("records a credit sale and verifies payment status", async () => {
  const page = await connectToApp();
  await login(page);

  // Self-contained setup: category, product, customer.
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
  await pickFromCombobox(page, page.getByRole("dialog").getByRole("combobox").first(), categoryName);
  // Use fillMoneyField pattern: walk from label text to next <input> sibling
  await page.getByText("Retail price", { exact: true }).locator("xpath=following-sibling::input[1]").fill("500.00");
  await page.getByText("Wholesale price", { exact: true }).locator("xpath=following-sibling::input[1]").fill("400.00");
  await page.getByLabel("Opening stock").fill("50");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const customerName = `E2E Credit Customer ${Date.now()}`;
  await navigateTo(page, "Customers");
  await page.getByRole("button", { name: "New customer" }).click();
  await page.getByLabel("Name").fill(customerName);
  await page.getByLabel("Phone").fill("555-0200");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(customerName) })).toBeVisible({ timeout: 10_000 });

  // Record a credit sale via POS.
  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  // Select customer from the POS page combobox (unfiltered, as the first combobox on the page).
  const customerCombobox = page.getByRole("combobox").first();
  await pickFromCombobox(page, customerCombobox, `${customerName} (retail)`);

  // Open payment dialog and select CREDIT payment method (no cash payment).
  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CREDIT" }).click();
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();

  // After successful credit sale, the page navigates to /invoices?justSold=<id>
  // and auto-opens the sale's detail dialog.
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });

  // Verify the invoice is showing with correct details (already visible in the dialog).
  // The dialog shows the invoice details including customer name, total, and paid/due amounts.
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading")).toBeVisible(); // Invoice heading

  // Verify the invoice shows the payment status and amount in the dialog.
  // For a credit sale: Total should be Rs 500.00, Paid should be Rs 0.00, Due should be Rs 500.00.
  await expect(dialog).toContainText(customerName); // Customer name
  await expect(dialog).toContainText("Rs 500.00"); // Total amount
  await expect(dialog).toContainText("CREDIT"); // Payment method/status
  await expect(dialog).toContainText("Due"); // Due label

  // Close the sale detail dialog.
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });
});
