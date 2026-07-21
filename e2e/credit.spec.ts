import { expect, test } from "@playwright/test";
import { ADMIN, login, scan, selectKamalStores } from "./helpers";

test("wholesale credit sale raises dues; payment clears them", async ({ page }) => {
  await login(page, ADMIN.email, ADMIN.password);
  await page.goto("/pos");
  await scan(page, "1000002"); // Cola
  await selectKamalStores(page);
  const cartRow = page.getByRole("row", { name: /Cola 1L/ });
  // Scoped to the Price cell (3rd <td>): with qty 1, the Total cell and the TotalsPanel
  // Subtotal row also read "Rs 250.00", so an unscoped getByText would match 3 elements.
  await expect(cartRow.locator("td").nth(2)).toHaveText("Rs 250.00"); // wholesale price applied

  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByRole("button", { name: "CREDIT" }).click();
  await page.getByRole("button", { name: /complete sale/i }).click();

  await page.goto("/customers");
  const row = page.getByRole("row", { name: /Kamal Stores/ });
  await expect(row.getByText("Rs 250.00")).toBeVisible(); // due

  await row.getByRole("button", { name: /receive payment/i }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("250");
  await page.getByRole("button", { name: /record payment/i }).click();
  await expect(row.getByText("Rs 0.00")).toBeVisible();
});
