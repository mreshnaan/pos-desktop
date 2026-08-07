# Invoice Template Customization — Design

## Context

novapos already has a logo-upload field (`BusinessSettings.logoDataUrl`, in Settings → Business) and a fixed choice between two A4 PDF invoice layouts (`InvoicingSettings.template`: `"classic" | "modern"`, in Settings → Invoicing), rendered client-side with `pdfmake` (`src/invoicing/templates/classic.ts`, `modern.ts`). This was verified working end-to-end during this design's own discovery phase: a logo was uploaded, a real sale was completed, and the generated A4 PDF correctly showed the logo, business name, address, and phone.

What's missing is real customization beyond that fixed choice: no accent color, no font choice, no control over which fields appear, only two layouts, and no way to preview a change before generating a real invoice. This spec adds those, scoped to what was actually requested — it is not a general-purpose template editor.

A parallel rendering path exists for narrow 80mm thermal receipts (`src/invoicing/receipt.ts`, plain HTML/CSS, printed via `window.print()`). Most thermal printers are monochrome with a fixed font, so this spec's color/font/template controls apply to the **A4 PDF only**; the receipt keeps its current compact layout, but gains the same field show/hide controls where applicable (business address & phone, footer note; tax and cashier already conditionally appear on it or don't apply).

## Goals

1. An accent color (used for headings, table header row, and totals) on the A4 PDF invoice, chosen via a native color picker.
2. A font choice between the current sans-serif (Roboto, already bundled) and a newly-bundled serif font, on the A4 PDF invoice.
3. A third A4 template layout ("Formal"), alongside the existing Classic and Modern.
4. Four independent show/hide toggles for the A4 PDF invoice: business address & phone, footer note, tax breakdown, cashier name. The thermal receipt gets the address/phone and footer-note toggles (its layout has no distinct tax-breakdown or cashier line to toggle today).
5. A live preview in Settings → Invoicing that re-renders as any of the above are changed — including changes not yet saved — using fixed sample invoice data, shown inline (no download/print dialog needed to see it).
6. All of the above sync exactly like the rest of `InvoicingSettings` already does (local SQLite first, outbox push to Postgres) — no new sync mechanism.

## Non-goals

- No drag-and-drop or free-form layout editing. The three templates remain fixed TypeScript layout definitions; only color/font/field-visibility are settings-driven.
- No per-invoice overrides — these are global settings, same as today.
- No color/font/template customization on the thermal receipt (rationale in Context).
- No arbitrary font upload — exactly one new bundled serif font is added; "font choice" is a two-way toggle, not an open font library.
- Not addressing the pre-existing `window.novapos.printReceipt` bridge (`src/types/global.d.ts`), which appears to be a non-functional legacy hook unrelated to this feature.

## Design

### 1. Data model

`InvoicingSettings` (`src/data/schemas.ts:142-148`) gains six fields:

```ts
export const invoicingSettingsSchema = z.object({
  template: z.enum(["classic", "modern", "formal"]),
  prefix: z.string().min(1).max(6),
  taxEnabled: z.boolean(),
  taxRatePct: z.number().min(0).max(100),
  currency: z.literal("LKR"),
  accentColor: z.string().regex(/^#[0-9a-fA-F]{6}$/),
  fontFamily: z.enum(["sans", "serif"]),
  showBusinessContact: z.boolean(),
  showFooterNote: z.boolean(),
  showTaxBreakdown: z.boolean(),
  showCashierName: z.boolean(),
});
```

`DEFAULT_INVOICING` (`schemas.ts:173-179`) gains matching defaults chosen to reproduce today's exact appearance: `accentColor: "#000000"`, `fontFamily: "sans"`, all four `show*` flags `true`. This matters for migration: every existing installation's invoices must look identical immediately after upgrading, until an admin deliberately changes a setting.

### 2. Backend: schema, struct, commands

**SQLite migration** `src-tauri/migrations/sqlite/0015_invoicing_customization.sql`:
```sql
ALTER TABLE invoicing_settings ADD COLUMN accent_color text NOT NULL DEFAULT '#000000';
ALTER TABLE invoicing_settings ADD COLUMN font_family text NOT NULL DEFAULT 'sans';
ALTER TABLE invoicing_settings ADD COLUMN show_business_contact integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_footer_note integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_tax_breakdown integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_cashier_name integer NOT NULL DEFAULT 1;
```

**Postgres migration** `src-tauri/migrations/postgres/0012_invoicing_customization.sql`:
```sql
ALTER TABLE invoicing_settings ADD COLUMN accent_color text NOT NULL DEFAULT '#000000';
ALTER TABLE invoicing_settings ADD COLUMN font_family text NOT NULL DEFAULT 'sans' CHECK (font_family IN ('sans', 'serif'));
ALTER TABLE invoicing_settings ADD COLUMN show_business_contact boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_footer_note boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_tax_breakdown boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_cashier_name boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings DROP CONSTRAINT invoicing_settings_template_check;
ALTER TABLE invoicing_settings ADD CONSTRAINT invoicing_settings_template_check CHECK (template IN ('classic', 'modern', 'formal'));
```
(Constraint name verified directly against the running dev database via `pg_constraint`: `invoicing_settings_template_check`, definition `CHECK ((template = ANY (ARRAY['classic'::text, 'modern'::text])))` — matches Postgres's standard auto-naming for an inline column `CHECK`, confirmed rather than assumed.)

**`src-tauri/src/models.rs`**: `InvoicingSettings` struct (currently line 223-229) gains the six matching fields (`accent_color: String`, `font_family: String`, `show_business_contact: bool`, `show_footer_note: bool`, `show_tax_breakdown: bool`, `show_cashier_name: bool`).

**`src-tauri/src/commands/settings.rs`**: `do_get_invoicing_settings`'s `SELECT` and `do_save_invoicing_settings`'s `INSERT ... ON CONFLICT` (and its 5 new function parameters), plus the `save_invoicing_settings` `#[tauri::command]` wrapper's parameter list, all extend the same way `logo_data_url`/`footer_note` already do on the business-settings sibling. The outbox `payload` JSON gains the six matching camelCase keys.

**`src-tauri/src/commands/sync/settings.rs`**: `push_invoicing_settings_upsert` (line 36) extends its payload extraction and `INSERT` the same way; `InvoicingSettingsPullRow` (line 155) and its `SELECT`/local `INSERT` gain the six fields, matching the pattern used for every other extended settings column in this codebase.

### 3. Frontend: templates

**`src/invoicing/templates/types.ts`**: `InvoiceTemplate`'s signature changes from `(sale, business) => TDocumentDefinitions` to `(sale, business, invoicing, cashierName) => TDocumentDefinitions` — `invoicing: InvoicingSettings` carries color/font/visibility, `cashierName: string | undefined` is the already-resolved display name (resolution happens at the call site, not inside a template — templates have no access to the users list).

**`src/invoicing/templates/shared.ts`** (new) — style-builder helpers used by all three templates, so color/font/visibility logic exists once:
```ts
export function pdfFontName(fontFamily: InvoicingSettings["fontFamily"]): string {
  return fontFamily === "serif" ? "Serif" : "Roboto";
}
export function accentHeading(color: string, fontSize: number) { /* returns a pdfmake style fragment */ }
export function businessContactLines(business: BusinessSettings, show: boolean) { /* [] if !show */ }
export function footerNoteBlock(business: BusinessSettings, show: boolean) { /* {} if !show */ }
export function taxBreakdownRow(sale: SaleDoc, show: boolean) { /* [] if !show, else existing tax-row logic from classic.ts */ }
export function cashierLine(cashierName: string | undefined, show: boolean) { /* [] if !show or no name */ }
```

**`src/invoicing/templates/classic.ts`** / **`modern.ts`**: updated to call these helpers instead of their current inline logic (e.g. classic.ts's inline address/phone lines at lines 13-14, its inline tax-row conditional at lines 57-64) and to read `invoicing.accentColor`/`fontFamily` where they currently hardcode black/`h1`/`h2` styles.

**`src/invoicing/templates/formal.ts`** (new): a third layout — bordered header block containing the logo and business identity, an itemized line-by-line tax column (rather than one summary tax line), and a signature line/area at the bottom. Built with the same `shared.ts` helpers as the other two, so it automatically respects color/font/visibility settings.

**`src/invoicing/templates/index.ts`**: `TEMPLATES` gains `formal`.

**`src/invoicing/pdf.ts`**: registers the new serif font's `.ttf` files (added under e.g. `src/invoicing/fonts/`) into pdfmake's virtual filesystem via `addVirtualFileSystem`, alongside the existing Roboto load, and declares both font families via pdfmake's `fonts` table so `font: "Serif"` / `font: "Roboto"` resolve in a document definition.

### 4. Frontend: receipt (field visibility only)

**`src/invoicing/receipt.ts`**: `receiptHtml(sale, business)` signature gains `invoicing: InvoicingSettings`; its existing address/phone and footer-note lines become conditional on `showBusinessContact`/`showFooterNote`.

### 5. Frontend: call sites

**`src/invoicing/printService.ts`**: `downloadInvoicePdf`/`printInvoicePdf` gain `invoicing: InvoicingSettings` and `cashierName: string | undefined` parameters (replacing the current bare `template: TemplateId`), passed through to `TEMPLATES[invoicing.template](...)`. `printReceipt` gains `invoicing: InvoicingSettings`, passed to `receiptHtml`.

**`src/features/invoices/InvoicesPage.tsx`**: already loads `usersRepo`-sourced cashier data for its filter bar (`InvoiceFiltersBar.tsx:40-50` is the existing precedent) — reuse the same `usersRepo.watchAll` result to resolve the sale's `cashierUid` to a display name before calling `downloadInvoicePdf`/`printInvoicePdf`/`printReceipt`.

**`src/features/pos/PosPage.tsx`**: its direct `printReceipt(sale, business)` call after checkout gains the `invoicing` argument (already loaded there, same as `business` is today).

### 6. Frontend: Settings UI + live preview

**`src/features/settings/InvoicingTab.tsx`**: gains, alongside the existing template `Select`/prefix/tax controls:
- `SelectItem value="formal"` in the template dropdown, with a matching `TEMPLATE_DESCRIPTIONS` entry.
- A native `<input type="color">` bound to `accentColor` via `Controller` (react-hook-form), same wiring pattern the existing `taxEnabled` `Switch` uses.
- A `Select` for `fontFamily` (Sans / Serif).
- Four `Switch` controls for the `show*` fields, same pattern as the existing `invTaxEnabled` switch.
- A live preview pane: a `<InvoicePreview>` component (new, `src/features/settings/InvoicePreview.tsx`) that takes the form's **current in-progress values** (via `form.watch()`, not the saved `settings` state) plus a fixed `SAMPLE_SALE`/`SAMPLE_BUSINESS`-like constant (new, `src/invoicing/sampleData.ts`, built once from realistic placeholder values — a couple of line items, a sample customer, a nonzero tax line so the tax-breakdown toggle is visible in preview), calls `TEMPLATES[template](...)`, and renders the resulting PDF via `pdfMake.createPdf(def).getDataUrl(callback)` into an `<iframe>`. Debounced (~300ms) on any watched field changing, so rapid edits (e.g. dragging the color picker) don't thrash PDF generation.
- If `getDataUrl` ever fails (should be rare — the same document-definition code path already used for real invoices), the preview pane shows "Preview unavailable" text instead of an empty/broken iframe, and does not block the rest of the form.

### 7. Sample data for preview

`src/invoicing/sampleData.ts` exports one fixed `SAMPLE_SALE: SaleDoc` (e.g. two line items, a named sample customer, `taxCents > 0` so the tax row is visible, a `cashierUid` paired with a fixed `"Sample Cashier"` display string passed directly rather than resolved through `usersRepo`).

For the business identity (name/address/phone/logo) shown in the preview, `InvoicingTab` reads the **real, already-saved** `BusinessSettings` via the same `settingsRepo.watchBusiness` used elsewhere (e.g. `InvoicesPage.tsx`), not a fixed sample — this is a deliberate, simple choice: it means the preview shows the admin's actual logo and business name (the part they most want to see reflected accurately), and it avoids coupling `InvoicingTab` to `BusinessTab`'s in-progress, unsaved form state, which would need new cross-tab state plumbing for no real benefit (an admin customizing invoice style already has their business identity saved from setting it up initially).

## Testing

- **Backend**: extend `settings.rs`'s existing `get_invoicing_settings`/`save_invoicing_settings` round-trip tests to cover the six new fields (default values, non-default round-trip). Extend `sync/settings_test.rs`'s existing push/pull tests the same way.
- **Frontend unit**: `src/invoicing/templates/templates.test.ts` already exercises `TEMPLATES[id](sale, business)` structurally for `classic`/`modern` — extend it for `formal` and for the new `invoicing`/`cashierName` parameters (each show/hide flag, both `fontFamily` values, a non-default `accentColor`). `shared.ts` helpers get their own direct unit tests, one per show/hide combination. `InvoicingTab.test.tsx` (new or extended) covers the new controls and asserts the preview `<iframe>`'s `src` changes when a watched field changes (mocking `pdfMake.createPdf(...).getDataUrl`).
- **Manual** (same bar as this design's own discovery-phase verification): generate a real A4 PDF for each of the 3 templates × 2 fonts, with the accent color changed from default, and with each show/hide flag individually toggled off — confirm each renders as expected and that the thermal receipt's two new toggles work on an actual receipt print.

## Migration / rollout notes

- Both migrations' `DEFAULT` values are chosen so a fresh `cargo test`/existing install sees **zero visual change** until an admin opens Settings → Invoicing and changes something.
- The Postgres `CHECK` constraint's name and current definition were confirmed directly against the running dev database (section 2) before writing this spec, not assumed from convention.
