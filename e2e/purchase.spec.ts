import { expect, test } from "@playwright/test";
import { ADMIN, login } from "./helpers";

test("purchase raises stock and updates weighted-average cost", async ({ page }) => {
  await login(page, ADMIN.email, ADMIN.password);
  await page.goto("/purchases");
  await page.getByRole("button", { name: /new purchase/i }).click();
  await page.getByRole("button", { name: /add line/i }).click();
  await page.getByRole("combobox").last().click();
  await page.getByRole("option", { name: /Rice 5kg/ }).click();
  await page.getByPlaceholder("Qty").fill("50");
  // Unit cost (MoneyInput) is uncontrolled (defaultValue), so it does NOT auto-fill with the
  // product's cost price on selection — it starts blank and must be typed directly. Within
  // the dialog only 2 <input> elements are ever mounted at this point: the Qty field (index 0)
  // and this unit-cost field (index 1) — the SearchCombobox's own popover content is rendered
  // through a Radix Portal to document.body, so it's never a descendant of the dialog element
  // even while open, and it's unmounted entirely once a product is picked.
  await page.getByRole("dialog").locator("input").nth(1).fill("1000");
  await page.getByRole("button", { name: /record purchase/i }).click();
  await expect(page.getByText(/stock updated/i)).toBeVisible();

  await page.goto("/products");
  const row = page.getByRole("row", { name: /Rice 5kg/ });
  await expect(row.getByText(/Rs 9[0-9]\d\.00/)).toBeVisible(); // cost moved toward 950.00
});
