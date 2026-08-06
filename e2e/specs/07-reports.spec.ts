import { test, expect } from "@playwright/test";
import {
  connectToApp,
  login,
  navigateTo,
  pickFromCombobox,
  createCategory,
  createProduct,
  createCustomer,
  removeProduct,
  removeCategory,
} from "../helpers";

test("a completed sale increases today's Sales count and Revenue on the Reports page", async () => {
  const page = await connectToApp();
  await login(page);

  // SummaryCards.tsx nests each card as Card > CardHeader > CardTitle (the
  // label) and Card > CardContent > p (the value) -- CardTitle and the
  // value are siblings' children two levels up from the label, so two ".."
  // hops (CardTitle -> CardHeader -> Card) reach the Card that also
  // contains the value. "Sales" also appears as a column header further
  // down the page (CashierBreakdownTable), but SummaryCards renders first
  // in document order, so .first() picks the summary card's label.
  await navigateTo(page, "Reports");
  const salesCard = page.getByText("Sales", { exact: true }).first().locator("..").locator("..");
  const salesCountBefore = Number((await salesCard.getByText(/^\d+$/).innerText()).trim());

  // Same reasoning as salesCard: "Revenue" also appears as a column header
  // in CashierBreakdownTable and TopProductsTable, both of which render
  // after SummaryCards, so .first() picks the summary card's label. Its
  // value is the CardContent's lone <p> (CardTitle -- the "Revenue" label
  // itself -- renders as a <div>, so there's no ambiguity).
  //
  // This app's shared Postgres accumulates "E2E ..." sales from every prior
  // e2e run dated today (same accumulation risk documented on
  // pickFromCombobox in helpers.ts), so today's Revenue card is never
  // reliably 0 before this test's own sale -- read it as a baseline and
  // assert the delta this sale adds, rather than asserting a fixed
  // substring of the total.
  const revenueCard = page.getByText("Revenue", { exact: true }).first().locator("..").locator("..");
  function parseMoneyCents(text: string): number {
    return Math.round(Number(text.replace(/[^0-9.]/g, "")) * 100);
  }
  const revenueCentsBefore = parseMoneyCents(await revenueCard.locator("p").innerText());

  const categoryName = `E2E Category ${Date.now()}`;
  await createCategory(page, categoryName);

  const productName = `E2E Report Product ${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku: `E2E-REPORT-${Date.now()}`,
    categoryName,
    retailPrice: "250.00",
    wholesalePrice: "200.00",
    openingStock: "5",
  });

  const customerName = `E2E Report Customer ${Date.now()}`;
  await createCustomer(page, customerName, "555-0300");

  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await pickFromCombobox(page, page.getByRole("combobox").first(), `${customerName} (retail)`, "Search customer…", customerName);
  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("250.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  // Close it -- it's a modal blocking the nav bar (and the next spec's
  // clicks, since specs share one running app instance).
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  await navigateTo(page, "Reports");
  await expect(async () => {
    const text = await salesCard.getByText(/^\d+$/).innerText();
    expect(Number(text.trim())).toBe(salesCountBefore + 1);
  }).toPass({ timeout: 15_000 });

  await expect(async () => {
    const text = await revenueCard.locator("p").innerText();
    expect(parseMoneyCents(text)).toBe(revenueCentsBefore + 25_000);
  }).toPass({ timeout: 15_000 });

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
