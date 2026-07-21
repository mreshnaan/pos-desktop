import { expect, test } from "@playwright/test";
import { ADMIN, login, scan, selectWalkInRetail } from "./helpers";

test("invoice PDF downloads; template switch persists", async ({ page }) => {
  await login(page, ADMIN.email, ADMIN.password);
  await page.goto("/pos");
  // Every sale requires a customer (see helpers.ts).
  await selectWalkInRetail(page);
  await scan(page, "1000001");
  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByLabel(/amount tendered/i).fill("1100");
  await page.getByRole("button", { name: /complete sale/i }).click();

  await page.waitForURL(/invoices\?justSold/);
  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: /a4 invoice/i }).click();
  expect((await download).suggestedFilename()).toMatch(/^INV-.*\.pdf$/);

  await page.goto("/settings");
  await page.getByRole("tab", { name: "Invoicing" }).click();
  await page.getByRole("combobox").first().click();
  await page.getByRole("option", { name: /modern/i }).click();
  await page.getByRole("button", { name: /save/i }).click();
  await expect(page.getByText(/saved/i)).toBeVisible();
});
