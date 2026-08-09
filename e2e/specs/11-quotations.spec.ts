import { test, expect } from "@playwright/test";
import {
  connectToApp,
  login,
  navigateTo,
  pickFromCombobox,
  createCategory,
  createProduct,
  removeProduct,
  removeCategory,
} from "../helpers";

test("create a quotation, see it listed as Open, convert it to a sale via POS, see it Converted", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Quote Category ${Date.now()}`;
  await createCategory(page, categoryName);
  const productName = `E2E Quote Product ${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku: `E2E-QUO-${Date.now()}`,
    categoryName,
    retailPrice: "75.00",
    wholesalePrice: "60.00",
    openingStock: "10",
  });

  await navigateTo(page, "Quotations");
  await page.getByRole("button", { name: "New quotation" }).click();
  const quoteDialog = page.getByRole("dialog", { name: "New quotation" });
  await expect(quoteDialog).toBeVisible();
  // The dialog opens with zero lines (QuotationFormDialog resets lines: []
  // on open) -- a line must be added before its product SearchCombobox
  // exists. Only one combobox (Customer) exists in the dialog until then, so
  // the newly-added line's product picker is the last one once it appears --
  // same pattern as PurchaseFormDialog's own line editor (06-purchases.spec.ts).
  await quoteDialog.getByRole("button", { name: "+ Add line" }).click();
  await pickFromCombobox(page, quoteDialog.getByRole("combobox").last(), productName, "Search product…");
  await page.getByPlaceholder("Qty").fill("2");
  await page.getByRole("button", { name: "Save quotation" }).click();
  await expect(page.getByText("Quotation saved")).toBeVisible({ timeout: 10_000 });

  const row = page.getByRole("row", { name: /QUO-/ });
  await expect(row).toBeVisible({ timeout: 10_000 });
  await expect(row.getByText("Open")).toBeVisible();

  await row.getByRole("button", { name: "Convert to Sale" }).click();
  await expect(page).toHaveURL(/\/pos/);
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("150.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  // Specs (and, within this test, the next navigateTo() click below) run
  // against the sidebar nav, which a still-animating dialog overlay can
  // intercept -- mirrors 04-pos-sale.spec.ts's own wait after closing the
  // post-sale invoice dialog.
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  await navigateTo(page, "Quotations");
  const convertedRow = page.getByRole("row", { name: /QUO-/ });
  await expect(convertedRow.getByText("Converted")).toBeVisible({ timeout: 10_000 });

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
