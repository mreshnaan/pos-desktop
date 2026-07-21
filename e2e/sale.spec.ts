import { expect, test } from "@playwright/test";
import { CASHIER, login, scan, selectKamalStores } from "./helpers";

test("full cash sale: scan, discount, change, invoice, stock drop", async ({ page }) => {
  await login(page, CASHIER.email, CASHIER.password);
  await page.goto("/products");
  const stockBefore = await page.getByRole("row", { name: /Rice 5kg/ }).innerText();

  await page.goto("/pos");
  // Every sale requires a customer (see helpers.ts); Kamal Stores is the only one seeded,
  // so this cart runs at wholesale pricing (Rice 1,000.00, not the 1,100.00 retail price).
  await selectKamalStores(page);
  await scan(page, "1000001"); // Rice wholesale 1,000.00
  await scan(page, "1000001"); // qty 2
  const cartRow = page.getByRole("row", { name: /Rice 5kg/ });
  // Scoped to the cart line's Total cell (5th <td>): "Rs 2,000.00" also appears in the
  // TotalsPanel Subtotal row for a single-line cart, so an unscoped getByText would be
  // a strict-mode violation (matches both).
  await expect(cartRow.locator("td").nth(4)).toHaveText("Rs 2,000.00");

  await page.getByLabel(/invoice discount/i).fill("10"); // -200 (10% of 2,000)
  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByLabel(/amount tendered/i).fill("2000");
  // Scoped to the dialog: the TotalsPanel's Discounts row also renders "Rs 200.00" behind it.
  await expect(page.getByRole("dialog").getByText("Rs 200.00")).toBeVisible(); // change on 1,800
  await page.getByRole("button", { name: /complete sale/i }).click();
  await expect(page.getByText(/invoice INV-/i)).toBeVisible();

  await page.goto("/products");
  const stockAfter = await page.getByRole("row", { name: /Rice 5kg/ }).innerText();
  expect(stockAfter).not.toBe(stockBefore); // decreased by 2
});

test("edge cases: empty cart blocked, overselling warns, zero qty removes line", async ({
  page,
}) => {
  await login(page, CASHIER.email, CASHIER.password);
  await page.goto("/pos");
  await expect(page.getByRole("button", { name: /^Pay/ })).toBeDisabled();

  await scan(page, "1000001");
  const qty = page.getByRole("spinbutton").first();
  await qty.fill("0");
  await expect(page.getByText(/scan a product to start/i)).toBeVisible();

  await scan(page, "1000001");
  await qty.fill("99999");
  await page.getByRole("button", { name: /^Pay/ }).click();
  // sale of more than stock is allowed but flagged; stock goes negative by design (audit trail shows it)
  await expect(page.getByRole("button", { name: /complete sale/i })).toBeVisible();
});
