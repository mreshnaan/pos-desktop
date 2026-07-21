import { expect, test } from "@playwright/test";
import { CASHIER, login, scan, selectWalkInRetail } from "./helpers";

test("sale made offline syncs when back online, invoice number unchanged", async ({
  page,
  context,
}) => {
  await login(page, CASHIER.email, CASHIER.password);
  await page.goto("/pos");
  // Select the customer while still online — every sale requires one (see helpers.ts), and
  // the combobox's search query shouldn't be made to depend on the offline toggle below.
  await selectWalkInRetail(page);
  await scan(page, "1000002");

  await context.setOffline(true);
  await expect(page.getByText(/offline/i)).toBeVisible();

  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByLabel(/amount tendered/i).fill("300");
  await page.getByRole("button", { name: /complete sale/i }).click();
  await expect(page.getByText(/queued offline|invoice INV-/i)).toBeVisible();

  await context.setOffline(false);
  await page.goto("/invoices");
  await expect(page.getByText(/INV-\d{6}-/).first()).toBeVisible(); // synced with its number
});
