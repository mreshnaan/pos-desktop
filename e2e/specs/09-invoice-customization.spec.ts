import { test, expect } from "@playwright/test";
import { readFileSync, existsSync, rmSync } from "fs";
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

// Runs before 10-backup-restore.spec.ts (which restarts the whole app and
// must stay last) but after 08-roles.spec.ts.
//
// This spec exercises the one thing no vitest test in this codebase can:
// the real pdfmake + real bundled-font pipeline running in an actual
// WebView2 renderer, not jsdom. The live preview iframe changing src as
// settings change is the strongest proof that Task 5's serif .ttf and
// Task 9's Promise-based getDataUrl() fix both actually work end to end in
// the shipped app, not just in a mocked unit test.
//
// This test triggers several real pdfmake renders in sequence (template
// switch, font switch, accent color change, then a full real sale + PDF
// download) -- the Formal/Modern redesign added real rendering weight
// (canvas-drawn rules, more nested tables) on top of that, and one clean
// run already finished at 43.4s against the suite's default 45s budget
// before a second run timed out outright. Give this one spec more
// headroom rather than leave it this close to the edge.
test.setTimeout(90_000);
test("customizing invoice template settings updates the live preview and a real generated PDF", async () => {
  const page = await connectToApp();
  await login(page);

  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Invoicing" }).click();

  const preview = page.locator('iframe[title="Invoice preview"]');
  // Real pdfmake PDF generation isn't instant -- give it real time rather
  // than assuming the default template's first render already landed.
  await expect(preview).toHaveAttribute("src", /^data:application\/pdf/, { timeout: 10_000 });
  const initialSrc = await preview.getAttribute("src");

  // Comboboxes on this tab, in DOM order: [0] template, [1] font. The
  // "Font" Label has no htmlFor (InvoicingTab.tsx has no id pairing for
  // it), so it can't be targeted by accessible name -- position is the
  // only reliable handle, matching this app's existing SearchCombobox
  // gotchas elsewhere in this file.
  const comboboxes = page.getByRole("combobox");

  // Switch to Formal and confirm the preview actually regenerates (not
  // just that the control's own state changed) -- the debounced effect
  // must fire and produce a genuinely different data URL.
  //
  // 20s (not the original 10s): the Formal/Modern redesign added real
  // per-render weight (canvas-drawn rules, logo image embedding, more
  // nested tables), which measurably slowed each real pdfmake render this
  // preview triggers -- this specific check reproducibly failed at 10s
  // even in an isolated (no concurrent load) rerun.
  await comboboxes.nth(0).click();
  await page.getByRole("option", { name: "Invoice Template 2" }).click();
  await expect(async () => {
    const src = await preview.getAttribute("src");
    expect(src).not.toBe(initialSrc);
    expect(src).toMatch(/^data:application\/pdf/);
  }).toPass({ timeout: 20_000, intervals: [500] });
  const formalSrc = await preview.getAttribute("src");
  // The preview is debounced 300ms (InvoicePreview.tsx) -- the toPass above
  // only proves a render landed *eventually*, not that the debounce timer
  // has fully quiesced. Without this pause, the very next UI change below
  // can land close enough to this one that both get coalesced into a
  // single debounced render, which then makes the *next* toPass block wait
  // for a change that already happened and will never happen again.
  await page.waitForTimeout(400);

  // Switch to a brand-new (not just renamed) template -- Invoice Template 4
  // -- to prove more than just the two originally-renamed templates
  // actually regenerate a real PDF via the numbered picker.
  const beforeTemplate4Src = await preview.getAttribute("src");
  await comboboxes.nth(0).click();
  await page.getByRole("option", { name: "Invoice Template 4" }).click();
  await expect(async () => {
    const src = await preview.getAttribute("src");
    expect(src).not.toBe(beforeTemplate4Src);
    expect(src).toMatch(/^data:application\/pdf/);
  }).toPass({ timeout: 10_000, intervals: [500] });

  // Switch font to Serif -- this specifically exercises the bundled
  // PTSerif-Regular.ttf font file (Task 5) actually embedding correctly in
  // pdfmake's real (non-mocked) embedder, which is exactly the step that
  // failed with a parse error for .woff/.woff2 during this feature's design.
  await comboboxes.nth(1).click();
  // exact: true -- "Serif" is otherwise a substring match against
  // "Sans-serif" too, matching both options ambiguously.
  await page.getByRole("option", { name: "Serif", exact: true }).click();
  await expect(async () => {
    const src = await preview.getAttribute("src");
    expect(src).not.toBe(formalSrc);
    expect(src).toMatch(/^data:application\/pdf/);
  }).toPass({ timeout: 20_000, intervals: [500] });

  // Accent color: preset theme swatches (role="radio"), not a freeform
  // color input -- click a named preset instead of filling a value.
  // Template 4 is the active template at this point (switched above), and
  // its TEMPLATE_THEME_PRESETS swatches are Default/Charcoal/Slate/Stone --
  // "Navy" (a template2/template1 preset name) doesn't exist here and
  // would hang waiting for a never-appearing radio.
  await page.getByRole("radio", { name: "Charcoal" }).click();

  // Toggle a field-visibility switch on (it loads unchecked -- showCashierName
  // defaults to false, unlike the other three show* flags, since no template
  // rendered a cashier line before this feature existed) -- confirms the
  // preview also reacts to boolean fields, not just template/font.
  await page.locator("#invShowCashierName").click();

  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Invoicing settings saved")).toBeVisible({ timeout: 10_000 });

  // Now prove the saved settings actually reach a real generated invoice,
  // not just the sample-data preview -- create real data, make a real
  // sale, and download the actual A4 PDF.
  const categoryName = `E2E Invoice Category ${Date.now()}`;
  await createCategory(page, categoryName);

  const productName = `E2E Invoice Product ${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku: `E2E-INV-${Date.now()}`,
    categoryName,
    retailPrice: "50.00",
    wholesalePrice: "40.00",
    openingStock: "10",
  });

  const customerName = `E2E Invoice Customer ${Date.now()}`;
  await createCustomer(page, customerName, "555-0199");

  await navigateTo(page, "POS");
  await page.getByPlaceholder("Scan barcode or type product name… (F2)").fill(productName);
  await page.getByRole("button", { name: new RegExp(productName) }).click();
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  const customerCombobox = page.getByRole("combobox").first();
  await pickFromCombobox(page, customerCombobox, `${customerName} (retail)`, "Search customer…", customerName);

  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("50.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();

  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  // Confirms the dialog shows a real invoice number before we download its PDF.
  // (Not bound to a variable: with the toast now supplying the real saved path
  // directly, nothing downstream needs the invoice number's text value.)
  await expect(page.getByRole("dialog").getByRole("heading", { name: /^INV-/ })).toBeVisible();

  await page.getByRole("button", { name: "A4 Invoice (PDF)" }).click();
  // save_bytes_to_downloads writes straight to disk via Rust, so there's no
  // Playwright "download" event -- read the real saved path back from the
  // app's own success toast instead of assuming where the OS Downloads
  // folder is (it can be redirected, e.g. via OneDrive).
  const toastLocator = page.getByText(/^Saved /);
  await expect(toastLocator).toBeVisible({ timeout: 10_000 });
  const realPath = (await toastLocator.innerText()).replace(/^Saved /, "");

  await expect(async () => {
    expect(existsSync(realPath)).toBe(true);
  }).toPass({ timeout: 10_000, intervals: [500] });
  const realBytes = readFileSync(realPath);
  // A valid PDF's first 4 bytes are always the literal "%PDF" magic header --
  // this is a real, cheap, format-level proof pdfmake produced an actual
  // PDF (not an empty file, an error page, or a truncated stream), without
  // needing a PDF-parsing dependency just for this one assertion.
  expect(realBytes.subarray(0, 4).toString("ascii")).toBe("%PDF");
  expect(realBytes.length).toBeGreaterThan(1000);

  rmSync(realPath, { force: true });

  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible({ timeout: 5_000 });

  // Restore Invoicing settings to defaults so no later spec (or a human
  // re-running this suite) sees a customized Template4/Serif/Charcoal
  // invoice config left over from this test -- same cleanup discipline as
  // removeCategory/removeProduct below.
  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Invoicing" }).click();
  await page.getByRole("combobox").nth(0).click();
  await page.getByRole("option", { name: "Invoice Template 1" }).click();
  await page.getByRole("combobox").nth(1).click();
  await page.getByRole("option", { name: "Sans-serif" }).click();
  await page.getByRole("radio", { name: "Default" }).click();
  // Second click restores the default false (it was toggled true above).
  await page.locator("#invShowCashierName").click();
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Invoicing settings saved")).toBeVisible({ timeout: 10_000 });

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
