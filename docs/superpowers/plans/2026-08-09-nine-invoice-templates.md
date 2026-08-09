# Nine Invoice Templates Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Expand novapos from 3 invoice templates (Classic/Formal/Modern) to 9, renamed to a numbered scheme (`template1`–`template9`), with 6 new templates matching user-provided reference designs and their real source fonts.

**Architecture:** The 3 existing template files get renamed (content unchanged except a color update, see below) to match the numbered scheme; 6 new template files are added following the exact same `InvoiceTemplate` function-per-file pattern. Five new font families are embedded via the same base64-in-`.ts`-file technique already used for PT Serif. A migration renames stored `template` values in both databases before Postgres's CHECK constraint is updated, so no existing saved settings ever break. Every one of the 9 templates has its own native accent color and its own curated set of Theme swatches, replacing the single shared color/swatch list used today.

**Tech Stack:** TypeScript/React, pdfmake, Zod, Rust/sqlx (SQLite + Postgres migrations).

## Global Constraints

- 9 templates total, numbered `template1`–`template9`, both internal IDs and UI display labels ("Invoice Template 1" ... "Invoice Template 9") — no descriptive names anywhere (spec Naming & IDs).
- Mapping is fixed: `template1`=Classic, `template2`=Formal, `template3`=Modern (unchanged layouts), `template4`=Black/Gray wavy minimal (Garet), `template5`=Black/White circular monogram (Open Sans), `template6`=Blue wavy banner (Garet), `template7`=Red/black triangular (Montserrat + PT Serif + Brittany), `template8`=Simple letter-spaced line (Open Sans), `template9`=White chevron corporate (a fixed body font + The Bigmaker for one decorative accent) (spec Scope).
- `template1`–`3` keep the existing sans/serif font toggle unchanged; `template4`–`9` have fixed, non-user-selectable fonts (spec Scope, Non-Goals).
- **Every one of the 9 templates has its own native accent color** (not one color shared globally) — `shared.ts`'s `templateAccent(currentAccentColor, nativeColor)` resolves to the template's own native color unless the admin has explicitly picked something else. `deriveAccentPalette` is always called on that *resolved* color, never the raw `invoicing.accentColor`, so tint/contrast-text stay coordinated with whichever color is actually in effect.
- **Every template offers its own curated set of Theme swatches** in Settings (`TEMPLATE_THEME_PRESETS`, keyed by template id) instead of one shared list — each list's non-"Default" entries are colors suited to that template, and its "Default" entry always equals `DEFAULT_INVOICING.accentColor` so selecting it correctly falls back to that template's native color via `templateAccent`.
- **Switching the selected template resets `accentColor` back to `DEFAULT_INVOICING.accentColor`** (Task 3), so the newly-selected template shows its own native color immediately rather than inheriting a color picked for a different template — there is only one stored `accentColor` field, not one per template.
- **Every template renders a logo placeholder when no real logo is set** (`shared.ts`'s `businessLogoOrPlaceholder`, a vector gray box + "LOGO" text — no binary asset needed) instead of rendering nothing; switches to the real uploaded logo automatically once `business.logoDataUrl` is set, same as every other business-settings-driven field already does.
- Every template must satisfy `templates.test.ts`'s existing parametrized contract: include `sale.invoiceNo` and the formatted grand total literally, include `business.name`, hide address/phone when `showBusinessContact` is false, show the cashier name when `showCashierName` is true and provided, use `invoicing.accentColor` literally somewhere in its output, and render `business.logoDataUrl` literally when set (spec Testing; existing `src/invoicing/templates/templates.test.ts`).
- Migration must never leave an existing stored row failing a new constraint — rewrite data before adding/replacing any constraint (spec Data Model & Migration; same defect class already found and fixed on the category-hierarchy branch).

---

### Task 1: Backend migration — rename stored template values

**Files:**
- Create: `src-tauri/migrations/postgres/0016_invoice_templates_rename.sql`
- Create: `src-tauri/migrations/sqlite/0019_invoice_templates_rename.sql`
- Modify: `src-tauri/src/commands/settings_test.rs`

**Interfaces:**
- Produces: no new Rust functions — `template` stays a plain `String` column with zero backend-side enum validation (confirmed: `do_save_invoicing_settings`/`do_get_invoicing_settings` in `src-tauri/src/commands/settings.rs` never validate its value beyond binding it as text). Only the stored *data* and the Postgres CHECK constraint change.

- [ ] **Step 1: Write the migrations**

Create `src-tauri/migrations/postgres/0016_invoice_templates_rename.sql`:
```sql
UPDATE invoicing_settings SET template = CASE template
  WHEN 'classic' THEN 'template1'
  WHEN 'formal' THEN 'template2'
  WHEN 'modern' THEN 'template3'
  ELSE template
END;

ALTER TABLE invoicing_settings DROP CONSTRAINT invoicing_settings_template_check;
ALTER TABLE invoicing_settings ADD CONSTRAINT invoicing_settings_template_check
  CHECK (template IN ('template1', 'template2', 'template3', 'template4', 'template5', 'template6', 'template7', 'template8', 'template9'));
```

Create `src-tauri/migrations/sqlite/0019_invoice_templates_rename.sql`:
```sql
UPDATE invoicing_settings SET template = CASE template
  WHEN 'classic' THEN 'template1'
  WHEN 'formal' THEN 'template2'
  WHEN 'modern' THEN 'template3'
  ELSE template
END;
```
(SQLite's `invoicing_settings.template` column has no CHECK constraint — only the Postgres migration needs one.)

- [ ] **Step 2: Update the existing settings test's literal values**

In `src-tauri/src/commands/settings_test.rs`, find the test that round-trips invoicing settings (it calls `do_save_invoicing_settings` twice, first with a template value, then again with `"formal"` to prove an update). Change every literal `"classic"`/`"formal"`/`"modern"` string argument in that test to `"template1"`/`"template2"`/`"template3"` respectively, and update the matching `assert_eq!(saved.template, ...)` / `assert_eq!(resaved.template, ...)` lines to expect the new values. This is a values-only change — the test's structure and assertions otherwise stay identical.

- [ ] **Step 3: Run the backend suite**

Run: `cd src-tauri && cargo test --lib commands::settings -- --test-threads=1`
Expected: PASS (this exercises `do_save_invoicing_settings`/`do_get_invoicing_settings` with the updated literals; the migrations themselves are exercised implicitly by every test that calls `setup_test_db()`, since `sqlx::migrate!` runs all pending migrations including the two new ones against a fresh database each time).

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all pass (this also proves the new Postgres migration applies cleanly against the shared dev database via any Postgres-touching test). If unrelated `commands::sync::categories_test::*` tests fail with a Postgres-state mismatch, that's a known pre-existing shared-database flake — rerun once, it self-heals.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/migrations/postgres/0016_invoice_templates_rename.sql src-tauri/migrations/sqlite/0019_invoice_templates_rename.sql src-tauri/src/commands/settings_test.rs
git commit -m "feat(desktop): migrate invoicing_settings.template to the numbered template scheme"
```

---

### Task 2: Embed the five new font families

**Files:**
- Create: `src/invoicing/fonts/montserratRegularBase64.ts`
- Create: `src/invoicing/fonts/montserratBoldBase64.ts`
- Create: `src/invoicing/fonts/openSansRegularBase64.ts`
- Create: `src/invoicing/fonts/openSansBoldBase64.ts`
- Create: `src/invoicing/fonts/garetRegularBase64.ts`
- Create: `src/invoicing/fonts/garetBoldBase64.ts`
- Create: `src/invoicing/fonts/brittanyBase64.ts`
- Create: `src/invoicing/fonts/theBigmakerBase64.ts`
- Modify: `src/invoicing/pdf.ts`

**Interfaces:**
- Consumes: 8 real TTF files already downloaded and verified (valid `sfnt` magic bytes) at `C:\Users\mresh\AppData\Local\Temp\claude\c--Users-mresh-novapos\8e2a2e30-3fff-4fe9-bb3e-86cf1945058c\scratchpad\fonts\`: `Montserrat-Regular.ttf`, `Montserrat-Bold.ttf`, `OpenSans-Regular.ttf`, `OpenSans-Bold.ttf`, `garet_extract\Garet-Book.ttf`, `garet_extract\Garet-Heavy.ttf`, `brittany_extract\BrittanySignature.ttf`, `thebigmaker_extract\The Bigmaker PersonalUseOnly.ttf`.
- Produces: pdfmake font family names `"Montserrat"`, `"OpenSans"`, `"Garet"`, `"Brittany"`, `"TheBigmaker"` registered and usable as `font:` values in any template's styles, exactly like `"Roboto"`/`"Serif"` already are. Tasks 4–9 consume these names directly.

- [ ] **Step 1: Convert the TTF files to base64 `.ts` files**

Run this Node script from the repo root (`novapos/`) to generate all 8 files in one pass:
```bash
node -e '
const fs = require("fs");
const SRC = "C:\\Users\\mresh\\AppData\\Local\\Temp\\claude\\c--Users-mresh-novapos\\8e2a2e30-3fff-4fe9-bb3e-86cf1945058c\\scratchpad\\fonts";
const files = [
  [`${SRC}\\Montserrat-Regular.ttf`, "src/invoicing/fonts/montserratRegularBase64.ts", "MONTSERRAT_REGULAR_BASE64"],
  [`${SRC}\\Montserrat-Bold.ttf`, "src/invoicing/fonts/montserratBoldBase64.ts", "MONTSERRAT_BOLD_BASE64"],
  [`${SRC}\\OpenSans-Regular.ttf`, "src/invoicing/fonts/openSansRegularBase64.ts", "OPEN_SANS_REGULAR_BASE64"],
  [`${SRC}\\OpenSans-Bold.ttf`, "src/invoicing/fonts/openSansBoldBase64.ts", "OPEN_SANS_BOLD_BASE64"],
  [`${SRC}\\garet_extract\\Garet-Book.ttf`, "src/invoicing/fonts/garetRegularBase64.ts", "GARET_REGULAR_BASE64"],
  [`${SRC}\\garet_extract\\Garet-Heavy.ttf`, "src/invoicing/fonts/garetBoldBase64.ts", "GARET_BOLD_BASE64"],
  [`${SRC}\\brittany_extract\\BrittanySignature.ttf`, "src/invoicing/fonts/brittanyBase64.ts", "BRITTANY_BASE64"],
  [`${SRC}\\thebigmaker_extract\\The Bigmaker PersonalUseOnly.ttf`, "src/invoicing/fonts/theBigmakerBase64.ts", "THE_BIGMAKER_BASE64"],
];
for (const [src, dest, name] of files) {
  const b64 = fs.readFileSync(src).toString("base64");
  fs.writeFileSync(dest, `export const ${name} = "${b64}";\n`);
  console.log(`wrote ${dest} (${b64.length} chars)`);
}
'
```
Expected output: 8 lines of `wrote src/invoicing/fonts/....ts (N chars)`, each N in the hundreds of thousands (base64 is ~33% larger than the raw binary — e.g. Montserrat-Bold.ttf is 181028 bytes, so its base64 file is a single ~241K-character string).

- [ ] **Step 2: Verify each generated file**

Run: `node -e 'for (const f of ["montserratRegularBase64","montserratBoldBase64","openSansRegularBase64","openSansBoldBase64","garetRegularBase64","garetBoldBase64","brittanyBase64","theBigmakerBase64"]) { const s = require("fs").readFileSync(`src/invoicing/fonts/${f}.ts`, "utf8"); if (!/^export const [A-Z_]+ = "[A-Za-z0-9+/=]+";\n$/.test(s)) throw new Error(`${f} looks malformed`); } console.log("all 8 files well-formed")'`
Expected: `all 8 files well-formed`

- [ ] **Step 3: Register the new font families**

In `src/invoicing/pdf.ts`, add these imports after the existing PT Serif imports:
```ts
import { MONTSERRAT_REGULAR_BASE64 } from "./fonts/montserratRegularBase64";
import { MONTSERRAT_BOLD_BASE64 } from "./fonts/montserratBoldBase64";
import { OPEN_SANS_REGULAR_BASE64 } from "./fonts/openSansRegularBase64";
import { OPEN_SANS_BOLD_BASE64 } from "./fonts/openSansBoldBase64";
import { GARET_REGULAR_BASE64 } from "./fonts/garetRegularBase64";
import { GARET_BOLD_BASE64 } from "./fonts/garetBoldBase64";
import { BRITTANY_BASE64 } from "./fonts/brittanyBase64";
import { THE_BIGMAKER_BASE64 } from "./fonts/theBigmakerBase64";
```

Change the `pdfMake.addVirtualFileSystem({...})` call from:
```ts
pdfMake.addVirtualFileSystem({
  ...vfs,
  "PTSerif-Regular.ttf": PT_SERIF_REGULAR_BASE64,
  "PTSerif-Bold.ttf": PT_SERIF_BOLD_BASE64,
});
```
to:
```ts
pdfMake.addVirtualFileSystem({
  ...vfs,
  "PTSerif-Regular.ttf": PT_SERIF_REGULAR_BASE64,
  "PTSerif-Bold.ttf": PT_SERIF_BOLD_BASE64,
  "Montserrat-Regular.ttf": MONTSERRAT_REGULAR_BASE64,
  "Montserrat-Bold.ttf": MONTSERRAT_BOLD_BASE64,
  "OpenSans-Regular.ttf": OPEN_SANS_REGULAR_BASE64,
  "OpenSans-Bold.ttf": OPEN_SANS_BOLD_BASE64,
  "Garet-Regular.ttf": GARET_REGULAR_BASE64,
  "Garet-Bold.ttf": GARET_BOLD_BASE64,
  "Brittany.ttf": BRITTANY_BASE64,
  "TheBigmaker.ttf": THE_BIGMAKER_BASE64,
});
```

Change the `pdfMake.addFonts({...})` call from:
```ts
pdfMake.addFonts({
  Roboto: {
    normal: "Roboto-Regular.ttf",
    bold: "Roboto-Medium.ttf",
    italics: "Roboto-Italic.ttf",
    bolditalics: "Roboto-MediumItalic.ttf",
  },
  Serif: {
    normal: "PTSerif-Regular.ttf",
    bold: "PTSerif-Bold.ttf",
    italics: "PTSerif-Regular.ttf",
    bolditalics: "PTSerif-Bold.ttf",
  },
});
```
to:
```ts
pdfMake.addFonts({
  Roboto: {
    normal: "Roboto-Regular.ttf",
    bold: "Roboto-Medium.ttf",
    italics: "Roboto-Italic.ttf",
    bolditalics: "Roboto-MediumItalic.ttf",
  },
  Serif: {
    normal: "PTSerif-Regular.ttf",
    bold: "PTSerif-Bold.ttf",
    italics: "PTSerif-Regular.ttf",
    bolditalics: "PTSerif-Bold.ttf",
  },
  // No italic .ttf files bundled for any of the five fonts below (none of
  // this app's templates render italic text) -- mapped to the closest
  // weight instead, same convention as Serif above.
  Montserrat: {
    normal: "Montserrat-Regular.ttf",
    bold: "Montserrat-Bold.ttf",
    italics: "Montserrat-Regular.ttf",
    bolditalics: "Montserrat-Bold.ttf",
  },
  OpenSans: {
    normal: "OpenSans-Regular.ttf",
    bold: "OpenSans-Bold.ttf",
    italics: "OpenSans-Regular.ttf",
    bolditalics: "OpenSans-Bold.ttf",
  },
  Garet: {
    normal: "Garet-Regular.ttf",
    bold: "Garet-Bold.ttf",
    italics: "Garet-Regular.ttf",
    bolditalics: "Garet-Bold.ttf",
  },
  // Brittany/TheBigmaker are single-weight script fonts (no separate bold
  // file exists) -- all four style slots map to the one file, same
  // fallback convention as Serif's missing italics above.
  Brittany: {
    normal: "Brittany.ttf",
    bold: "Brittany.ttf",
    italics: "Brittany.ttf",
    bolditalics: "Brittany.ttf",
  },
  TheBigmaker: {
    normal: "TheBigmaker.ttf",
    bold: "TheBigmaker.ttf",
    italics: "TheBigmaker.ttf",
    bolditalics: "TheBigmaker.ttf",
  },
});
```

- [ ] **Step 4: Write a smoke test proving the fonts are usable**

Create `src/invoicing/pdf.test.ts`:
```ts
import { describe, expect, it } from "vitest";
import pdfMake from "pdfmake/build/pdfmake";
import "./pdf"; // side-effect import: registers all fonts

describe("font registration", () => {
  it("registers all nine template fonts so pdfmake can generate a PDF with each", async () => {
    for (const font of ["Roboto", "Serif", "Montserrat", "OpenSans", "Garet", "Brittany", "TheBigmaker"]) {
      const buffer = await pdfMake
        .createPdf({ content: [{ text: "Test", font }] })
        .getBuffer();
      expect(buffer.length).toBeGreaterThan(0);
    }
  });
});
```

- [ ] **Step 5: Run the test**

Run: `npx vitest run src/invoicing/pdf.test.ts`
Expected: PASS — 1 test, and it must not throw (a missing/malformed font registration makes pdfmake's `getBuffer()` reject, which would fail this test).

- [ ] **Step 6: Run the full frontend suite and type-check**

Run: `npx vitest run`
Expected: all pass (183 or more pre-existing, plus this task's 1 new test).

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 7: Commit**

```bash
git add src/invoicing/fonts/montserratRegularBase64.ts src/invoicing/fonts/montserratBoldBase64.ts src/invoicing/fonts/openSansRegularBase64.ts src/invoicing/fonts/openSansBoldBase64.ts src/invoicing/fonts/garetRegularBase64.ts src/invoicing/fonts/garetBoldBase64.ts src/invoicing/fonts/brittanyBase64.ts src/invoicing/fonts/theBigmakerBase64.ts src/invoicing/pdf.ts src/invoicing/pdf.test.ts
git commit -m "feat(desktop): embed Montserrat, Open Sans, Garet, Brittany, and The Bigmaker fonts"
```

---

### Task 3: Rename the 3 existing templates to the numbered scheme

**Files:**
- Create: `src/invoicing/templates/template1.ts` (moved from `classic.ts`, content unchanged)
- Create: `src/invoicing/templates/template2.ts` (moved from `formal.ts`, content unchanged)
- Create: `src/invoicing/templates/template3.ts` (moved from `modern.ts`, content unchanged)
- Delete: `src/invoicing/templates/classic.ts`, `src/invoicing/templates/formal.ts`, `src/invoicing/templates/modern.ts`
- Modify: `src/invoicing/templates/index.ts`
- Modify: `src/data/schemas.ts`
- Modify: `src/features/settings/InvoicingTab.tsx`
- Modify: `src/features/settings/InvoicingTab.test.tsx`

**Interfaces:**
- Produces: `TemplateId = "template1" | ... | "template9"` (the type only has `template1`–`3` as valid `TEMPLATES` keys until Tasks 4–9 add the rest — TypeScript will correctly flag the type as wider than the map until then, which is expected mid-plan and resolves once all 9 exist). `InvoicingSettings["template"]` is `z.enum(["template1", ..., "template9"])`. `DEFAULT_INVOICING.template` is `"template1"`.

- [ ] **Step 1: Rename the template files**

```bash
git mv src/invoicing/templates/classic.ts src/invoicing/templates/template1.ts
git mv src/invoicing/templates/formal.ts src/invoicing/templates/template2.ts
git mv src/invoicing/templates/modern.ts src/invoicing/templates/template3.ts
```

In `src/invoicing/templates/template1.ts`, change `export const classic: InvoiceTemplate = ` to `export const template1: InvoiceTemplate = `.
In `src/invoicing/templates/template2.ts`, change `export const formal: InvoiceTemplate = ` to `export const template2: InvoiceTemplate = `.
In `src/invoicing/templates/template3.ts`, change `export const modern: InvoiceTemplate = ` to `export const template3: InvoiceTemplate = `.
No other content in these three files changes.

- [ ] **Step 2: Update the schema**

In `src/data/schemas.ts`, find `template: z.enum(["classic", "modern", "formal"]),` (in `invoicingSettingsSchema`) and change it to:
```ts
  template: z.enum([
    "template1", "template2", "template3", "template4", "template5",
    "template6", "template7", "template8", "template9",
  ]),
```
Find `template: "classic",` (in `DEFAULT_INVOICING`) and change it to `template: "template1",`.

- [ ] **Step 3: Update the template registry**

Replace `src/invoicing/templates/index.ts` in full:
```ts
import type { InvoiceTemplate } from "./types";
import { template1 } from "./template1";
import { template2 } from "./template2";
import { template3 } from "./template3";

export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3 };
export type TemplateId = keyof typeof TEMPLATES;
```
(The `Record<string, InvoiceTemplate>` type — not a literal union of the 9 keys — is deliberate mid-plan: Tasks 4–9 each add one key at a time, and a literal-union `Record` would make the map's own declaration a type error until all 9 keys exist. Tightening it back to the full 9-key union happens implicitly once Task 9 lands: `TemplateId` is still derived via `keyof typeof TEMPLATES`, which will correctly widen as each task adds its key — no further change needed at the end.)

- [ ] **Step 4: Update the Settings picker**

In `src/features/settings/InvoicingTab.tsx`, replace the `TEMPLATE_DESCRIPTIONS` constant and the `<SelectContent>` block.

Change:
```tsx
const TEMPLATE_DESCRIPTIONS: Record<InvoicingSettings["template"], string> = {
  classic: "Simple, compact layout — best for narrow thermal receipt printers.",
  modern: "Colored header band with a logo — best for A4/letter printing.",
  formal: "Letterhead, a ruled invoice banner, and a signature area — best for formal/business invoices.",
};
```
to:
```tsx
const TEMPLATE_DESCRIPTIONS: Record<InvoicingSettings["template"], string> = {
  template1: "Simple, compact layout — best for narrow thermal receipt printers.",
  template2: "Letterhead, a ruled invoice banner, and a signature area — best for formal/business invoices.",
  template3: "Colored header band with a logo — best for A4/letter printing.",
  template4: "Bold wordmark with an organic wave footer — best for a modern minimal look.",
  template5: "Ultra-minimal with a circular monogram mark — best for a personal/freelance look.",
  template6: "Curved color banner header with a colored totals bar — best for a bold corporate look.",
  template7: "Geometric corner accent with a handwritten thank-you — best for a bold branded look.",
  template8: "Letter-spaced heading with a single rule — best for a clean minimal look.",
  template9: "Chevron logo mark with dotted table rows — best for a clean corporate look.",
};
```

Change:
```tsx
              <SelectContent>
                <SelectItem value="classic">Classic</SelectItem>
                <SelectItem value="modern">Modern</SelectItem>
                <SelectItem value="formal">Formal</SelectItem>
              </SelectContent>
```
to:
```tsx
              <SelectContent>
                <SelectItem value="template1">Invoice Template 1</SelectItem>
                <SelectItem value="template2">Invoice Template 2</SelectItem>
                <SelectItem value="template3">Invoice Template 3</SelectItem>
                <SelectItem value="template4">Invoice Template 4</SelectItem>
                <SelectItem value="template5">Invoice Template 5</SelectItem>
                <SelectItem value="template6">Invoice Template 6</SelectItem>
                <SelectItem value="template7">Invoice Template 7</SelectItem>
                <SelectItem value="template8">Invoice Template 8</SelectItem>
                <SelectItem value="template9">Invoice Template 9</SelectItem>
              </SelectContent>
```

There is only one stored `accentColor` field (not one per template) — switching templates without this reset would carry over whatever color the previous template had saved, even though the new template's own curated swatches (Step 5) are a completely different color family. Change the template `<Select>`'s `onValueChange` from:
```tsx
            <Select value={field.value} onValueChange={field.onChange}>
```
to:
```tsx
            <Select
              value={field.value}
              onValueChange={(value) => {
                field.onChange(value);
                // Switching templates resets the color back to that
                // template's own default look, instead of carrying over a
                // color chosen for a completely different template.
                form.setValue("accentColor", DEFAULT_INVOICING.accentColor);
              }}
            >
```
(`form` is already in scope in this component; `DEFAULT_INVOICING` is already imported at the top of the file.)

- [ ] **Step 5: Give each template its own curated Theme swatch set**

Today's `THEME_PRESETS` is one fixed list shared by every template. Replace it with a per-template lookup so the swatches offered actually suit whichever template is selected — each list's second entry (after "Default") uses the same hex each template will use as its own native color in Tasks 4–9's `templateAccent` calls, so "Default" and that first named swatch always look identical for a given template.

In `src/features/settings/InvoicingTab.tsx`, change:
```tsx
const THEME_PRESETS: { name: string; color: string }[] = [
  { name: "Default", color: DEFAULT_INVOICING.accentColor },
  { name: "Theme 1", color: "#1f3a93" },
  { name: "Theme 2", color: "#1e7145" },
  { name: "Theme 3", color: "#7a2048" },
  { name: "Theme 4", color: "#374151" },
  { name: "Theme 5", color: "#c0392b" },
];
```
to:
```tsx
const TEMPLATE_THEME_PRESETS: Record<InvoicingSettings["template"], { name: string; color: string }[]> = {
  template1: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Slate", color: "#1f2937" },
    { name: "Navy", color: "#1f3a93" },
    { name: "Forest", color: "#1e7145" },
  ],
  template2: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Navy", color: "#1e3a5f" },
    { name: "Burgundy", color: "#7a2048" },
    { name: "Slate", color: "#374151" },
  ],
  template3: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Sky", color: "#2563eb" },
    { name: "Teal", color: "#0f766e" },
    { name: "Indigo", color: "#4338ca" },
  ],
  template4: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Charcoal", color: "#2b2b2b" },
    { name: "Slate", color: "#334155" },
    { name: "Stone", color: "#57534e" },
  ],
  template5: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Ink", color: "#1a1a1a" },
    { name: "Espresso", color: "#3f2e25" },
    { name: "Midnight", color: "#1e293b" },
  ],
  template6: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Deep Blue", color: "#1e3a8a" },
    { name: "Sky", color: "#2563eb" },
    { name: "Teal", color: "#0f766e" },
  ],
  template7: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Crimson", color: "#9c1c3c" },
    { name: "Rose", color: "#be123c" },
    { name: "Burgundy", color: "#7f1d1d" },
  ],
  template8: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Graphite", color: "#1a1a1a" },
    { name: "Sand", color: "#78716c" },
    { name: "Navy", color: "#1e3a5f" },
  ],
  template9: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Ink", color: "#1a1a1a" },
    { name: "Steel", color: "#475569" },
    { name: "Sky", color: "#0284c7" },
  ],
};
```

Then change the swatch-rendering `Controller` (still in `InvoicingTab.tsx`) from:
```tsx
            <div role="radiogroup" aria-labelledby="invAccentColorLabel" className="mt-1 flex flex-wrap gap-3">
              {THEME_PRESETS.map((preset) => (
```
to:
```tsx
            <div role="radiogroup" aria-labelledby="invAccentColorLabel" className="mt-1 flex flex-wrap gap-3">
              {TEMPLATE_THEME_PRESETS[template].map((preset) => (
```
(`template` is already in scope here — it's derived a few lines above from `liveInvoicing.template`, and this block already re-renders on every form change since it reads `field.value` from the same `Controller`.)

- [ ] **Step 6: Update the existing picker test**

In `src/features/settings/InvoicingTab.test.tsx`, change:
```tsx
  it("offers Formal as a template option", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();
    const comboboxes = screen.getAllByRole("combobox");
    await user.click(comboboxes[0]); // First combobox is the template selector
    expect(screen.getByRole("option", { name: "Formal" })).toBeInTheDocument();
  });
```
to:
```tsx
  it("offers all 9 numbered templates as options", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();
    const comboboxes = screen.getAllByRole("combobox");
    await user.click(comboboxes[0]); // First combobox is the template selector
    for (let n = 1; n <= 9; n++) {
      expect(screen.getByRole("option", { name: `Invoice Template ${n}` })).toBeInTheDocument();
    }
  });
```

- [ ] **Step 7: Update the swatch-name reference in the other existing test**

`InvoicingTab.test.tsx`'s `"saves the accent color, font, and visibility toggles"` test clicks a swatch named `"Theme 1"` (the old shared list's name for `#1f3a93`). `template1`'s new curated list (Step 5) renames that same color to `"Navy"` — the hex value is unchanged, so only the button name changes. Change:
```tsx
    await user.click(screen.getByRole("radio", { name: "Theme 1" }));
```
to:
```tsx
    await user.click(screen.getByRole("radio", { name: "Navy" }));
```
The test's existing assertion (`expect(invokeMock).toHaveBeenCalledWith("save_invoicing_settings", expect.objectContaining({ accentColor: "#1f3a93", ... }))`) needs no change — `"Navy"` still saves `"#1f3a93"`.

Add this new test to the same `describe("InvoicingTab", ...)` block, proving the reset-on-template-switch behavior just added:
```tsx
  it("resets the accent color back to Default when the template is changed", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();

    await user.click(screen.getByRole("radio", { name: "Navy" }));
    expect(screen.getByRole("radio", { name: "Navy" })).toHaveAttribute("aria-checked", "true");

    const comboboxes = screen.getAllByRole("combobox");
    await user.click(comboboxes[0]);
    await user.click(screen.getByRole("option", { name: "Invoice Template 4" }));

    expect(screen.getByRole("radio", { name: "Default" })).toHaveAttribute("aria-checked", "true");
  });
```

- [ ] **Step 8: Run the frontend suite and type-check**

Run: `npx vitest run`
Expected: all pass. `templates.test.ts`'s parametrized loop now runs against `template1`/`template2`/`template3` (renamed, same underlying implementations) instead of `classic`/`formal`/`modern` — same assertions, same pass/fail outcome.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 9: Run the backend suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all pass (this task makes no backend changes, but re-confirms Task 1's migration + this task's frontend default value agree: a fresh `DEFAULT_INVOICING.template` of `"template1"` is what a new install's first save would send, and `settings_test.rs` already exercises arbitrary string values).

- [ ] **Step 10: Commit**

```bash
git add src/invoicing/templates/template1.ts src/invoicing/templates/template2.ts src/invoicing/templates/template3.ts src/invoicing/templates/classic.ts src/invoicing/templates/formal.ts src/invoicing/templates/modern.ts src/invoicing/templates/index.ts src/data/schemas.ts src/features/settings/InvoicingTab.tsx src/features/settings/InvoicingTab.test.tsx
git commit -m "refactor(desktop): rename invoice templates to the numbered scheme and give each its own curated Theme swatch set"
```

---

### Task 4: Template 4 — Black/Gray wavy minimal (Garet)

**Files:**
- Modify: `src/invoicing/templates/shared.ts`
- Modify: `src/invoicing/templates/shared.test.ts`
- Create: `src/invoicing/templates/template4.ts`
- Modify: `src/invoicing/templates/template1.ts`
- Modify: `src/invoicing/templates/template2.ts`
- Modify: `src/invoicing/templates/template3.ts`
- Modify: `src/invoicing/templates/index.ts`

**Interfaces:**
- Consumes: `InvoiceTemplate` type (`./types`), `shared.ts` helpers, `"Garet"` font family (Task 2).
- Produces: a new `templateAccent(currentAccentColor: string, nativeColor: string): string` helper in `shared.ts`, consumed by this task and Tasks 5–9. `template4` added to the `TEMPLATES` map, making `templates.test.ts`'s existing parametrized tests run against it automatically (no new test file needed for this task — see Global Constraints).

Templates 1–3 (the original Classic/Formal/Modern) always use `invoicing.accentColor` directly — a single shared color for the whole app, which is correct for them since they were never designed around one "native" color. Templates 4–9 are each modeled on a real reference design with its own distinct native color (e.g. deep blue for the Blue Banner template, deep red for the Red Triangular template) — defaulting all six to the same generic black (`DEFAULT_INVOICING.accentColor`) would flatten that distinctiveness away. `templateAccent` keeps each new template's own native color as its true default, and only switches to the admin's picked color once they've actually chosen a Theme swatch other than "Default" (which is `DEFAULT_INVOICING.accentColor` itself, by construction — see `THEME_PRESETS` in `InvoicingTab.tsx`).

- [ ] **Step 1: Write the failing tests**

Add this to `src/invoicing/templates/shared.test.ts` (two new `describe` blocks, alongside the existing ones):
```ts
describe("templateAccent", () => {
  it("returns the template's native color when accentColor is still the untouched default", () => {
    expect(templateAccent(DEFAULT_INVOICING.accentColor, "#1e3a8a")).toBe("#1e3a8a");
  });

  it("returns the admin's picked color once it differs from the default", () => {
    expect(templateAccent("#ff5500", "#1e3a8a")).toBe("#ff5500");
  });
});

describe("businessLogoOrPlaceholder", () => {
  it("renders the real logo image when logoDataUrl is set", () => {
    const withLogo = { ...business, logoDataUrl: "data:image/png;base64,FAKE" };
    const node = businessLogoOrPlaceholder(withLogo, 40);
    expect(JSON.stringify(node)).toContain("FAKE");
  });

  it("renders a placeholder box (not a real image) when no logo is set", () => {
    const node = businessLogoOrPlaceholder(business, 40);
    const json = JSON.stringify(node);
    expect(json).not.toContain('"image"');
    expect(json).toContain("LOGO");
  });
});
```
This needs two new imports at the top of `shared.test.ts`: add `templateAccent, businessLogoOrPlaceholder` to the existing `import { ... } from "./shared";` list, and add `import { DEFAULT_INVOICING } from "@/data/schemas";` alongside the existing `import type { BusinessSettings, SaleDoc } from "@/data/schemas";` line (keep that line as-is, add the new one below it).

- [ ] **Step 2: Run the tests to verify they fail**

Run: `npx vitest run src/invoicing/templates/shared.test.ts`
Expected: FAIL — `templateAccent`/`businessLogoOrPlaceholder` aren't exported from `./shared` yet.

- [ ] **Step 3: Implement `templateAccent` and `businessLogoOrPlaceholder`**

In `src/invoicing/templates/shared.ts`, change the top-of-file import from:
```ts
import type { Style, Content, ContentText, TableCell } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import { formatMoney } from "@/domain/money";
```
to:
```ts
import type { Style, Content, ContentText, TableCell } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import { DEFAULT_INVOICING } from "@/data/schemas";
import { formatMoney } from "@/domain/money";
```
Add these two functions anywhere after `deriveAccentPalette` (e.g. right after it):
```ts
// Each template has a native color matching its reference design -- stays
// the default until the admin picks a different Theme swatch ("Default" IS
// DEFAULT_INVOICING.accentColor, see TEMPLATE_THEME_PRESETS in InvoicingTab.tsx).
export function templateAccent(currentAccentColor: string, nativeColor: string): string {
  return currentAccentColor === DEFAULT_INVOICING.accentColor ? nativeColor : currentAccentColor;
}

// Real logo when set; otherwise a vector placeholder box (no binary asset
// needed) so templates 4-9 never render blank space where a logo goes.
// Switches to the real logo automatically once the user uploads one.
export function businessLogoOrPlaceholder(business: BusinessSettings, size: number): Content {
  if (business.logoDataUrl) {
    return { image: business.logoDataUrl, width: size };
  }
  return {
    stack: [
      { canvas: [{ type: "rect", x: 0, y: 0, w: size, h: size, r: 4, color: "#e5e5e5" }] },
      {
        text: "LOGO",
        fontSize: size / 5,
        color: "#999999",
        alignment: "center" as const,
        relativePosition: { x: 0, y: -(size / 2 + size / 10) },
      },
    ],
  };
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `npx vitest run src/invoicing/templates/shared.test.ts`
Expected: PASS — all existing tests plus the 4 new ones.

- [ ] **Step 5: Implement the template**

Create `src/invoicing/templates/template4.ts`:
```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Bold wordmark, light-gray table header, dark wave footer. Native color:
// charcoal, matching the reference's fixed dark gray.
export const template4: InvoiceTemplate = (sale, business, invoicing, cashierName) => {
  const accent = templateAccent(invoicing.accentColor, "#2b2b2b");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [40, 40, 40, 110],
    content: [
      {
        columns: [
          businessLogoOrPlaceholder(business, 50),
          { text: `NO. ${sale.invoiceNo}`, alignment: "right" as const, fontSize: 9, bold: true },
        ],
      },
      { text: "INVOICE", fontSize: 44, bold: true, margin: [0, 16, 0, 20] },
      { text: `Date: ${sale.date.slice(0, 10)}`, bold: true, margin: [0, 0, 0, 18] },
      {
        columns: [
          [
            { text: "Billed to:", bold: true },
            { text: sale.customerName ?? "Walk-in customer" },
            ...businessContactLines(business, false),
          ],
          [
            { text: "From:", bold: true, alignment: "right" as const },
            { text: business.name, alignment: "right" as const },
            ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
              ...c,
              alignment: "right" as const,
            })),
          ],
        ],
        margin: [0, 0, 0, 20] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 50, 70, 80],
          headerRows: 1,
          body: [
            [
              { text: "Item", bold: true, fillColor: palette.tint },
              { text: "Quantity", bold: true, fillColor: palette.tint },
              { text: "Price", bold: true, alignment: "right" as const, fillColor: palette.tint },
              { text: "Amount", bold: true, alignment: "right" as const, fillColor: palette.tint },
            ],
            ...sale.lines.map((l) => [
              l.name,
              String(l.qty),
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: (i: number, node: { table: { body: unknown[] } }) => (i === 1 || i === node.table.body.length ? 1 : 0),
          vLineWidth: () => 0,
          hLineColor: () => "#cccccc",
          paddingTop: () => 6,
          paddingBottom: () => 6,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 8, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
            ["Discounts", { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const }],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "Total", bold: true },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
            ],
          ],
        },
        layout: {
          hLineWidth: (i: number, node: { table: { body: unknown[] } }) => (i === node.table.body.length - 1 ? 1 : 0),
          vLineWidth: () => 0,
          paddingLeft: () => 6,
          paddingRight: () => 6,
          paddingTop: () => 3,
          paddingBottom: () => 3,
        },
      },
      {
        margin: [0, 24, 0, 0] as [number, number, number, number],
        stack: [
          { text: "Payment method: Cash", bold: true },
          ...cashierLine(cashierName, invoicing.showCashierName),
          footerNoteBlock(business, invoicing.showFooterNote),
        ],
      },
      {
        absolutePosition: { x: 0, y: 762 },
        canvas: [
          {
            type: "polyline",
            points: [
              { x: 0, y: 20 },
              { x: 150, y: 0 },
              { x: 320, y: 35 },
              { x: 480, y: 5 },
              { x: 595, y: 25 },
              { x: 595, y: 80 },
              { x: 0, y: 80 },
            ],
            closePath: true,
            color: accent,
          },
        ],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Garet" },
  };
};
```

- [ ] **Step 6: Register the template**

In `src/invoicing/templates/index.ts`, add the import and registry entry:
```ts
import { template4 } from "./template4";
```
Change `export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3 };` to:
```ts
export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3, template4 };
```

- [ ] **Step 7: Add the Settings picker entry**

`template4`'s `<SelectItem>` and `TEMPLATE_DESCRIPTIONS` entry were already added in Task 3, Step 4 (all 9 were written together) — no change needed here. Confirm by checking `src/features/settings/InvoicingTab.tsx` already contains `<SelectItem value="template4">Invoice Template 4</SelectItem>`.

- [ ] **Step 8: Give templates 1–3 the logo placeholder and their own native color too**

Templates 1–3 (renamed from Classic/Formal/Modern in Task 3) render nothing when no logo is set, and always use `invoicing.accentColor` directly with no native default of their own — apply the same two helpers used by templates 4–9, now that both exist. Native colors: `template1` (Classic) gets a neutral dark slate, `template2` (Formal) gets a formal navy, `template3` (Modern) gets a vivid modern blue — a plain black full-bleed header band reads harsh for a "Modern" template, so this is a genuine default-look improvement, not just a mechanical pass.

In `src/invoicing/templates/template1.ts`, change the import from:
```ts
import { accentHeading, businessContactLines, cashierLine, deriveAccentPalette, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";
```
to:
```ts
import { accentHeading, businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, pdfFontName, taxBreakdownRow, templateAccent } from "./shared";
```
Add `const accent = templateAccent(invoicing.accentColor, "#1f2937");` as the first line inside the function body (right after `export const template1: InvoiceTemplate = (sale, business, invoicing, cashierName) => {`), then replace every remaining `invoicing.accentColor` in the file with `accent` (the `deriveAccentPalette(invoicing.accentColor)` call, the two `accentHeading(invoicing.accentColor, ...)` calls, the table header `hLineColor`, and the TOTAL row's `color`). Change:
```ts
          business.logoDataUrl ? { image: business.logoDataUrl, width: 70 } : { text: "" },
```
to:
```ts
          businessLogoOrPlaceholder(business, 70),
```

In `src/invoicing/templates/template2.ts`, change the import from:
```ts
import { businessContactLines, cashierLine, deriveAccentPalette, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";
```
to:
```ts
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, pdfFontName, taxBreakdownRow, templateAccent } from "./shared";
```
Add `const accent = templateAccent(invoicing.accentColor, "#1e3a5f");` as the first line inside the function body, then replace every remaining `invoicing.accentColor` in the file with `accent` (the rule-line `lineColor`, the "I N V O I C E" text `color`, the table header/footer-rule `hLineColor`, and the "Total Due" amount's `color`). Change:
```ts
          business.logoDataUrl
            ? {
                image: business.logoDataUrl,
                width: 48,
                alignment: "center" as const,
                margin: [0, 0, 0, 10] as [number, number, number, number],
              }
            : { text: "" },
```
to:
```ts
          {
            ...businessLogoOrPlaceholder(business, 48),
            alignment: "center" as const,
            margin: [0, 0, 0, 10] as [number, number, number, number],
          },
```

In `src/invoicing/templates/template3.ts`, change the import from:
```ts
import { businessContactLines, cashierLine, deriveAccentPalette, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";
```
to:
```ts
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, pdfFontName, taxBreakdownRow, templateAccent } from "./shared";
```
Add `const accent = templateAccent(invoicing.accentColor, "#2563eb");` as the first line inside the function body, then replace every remaining `invoicing.accentColor` in the file with `accent` (the full-bleed header band's `canvas` `color`, the "BILLED TO"/"DETAILS" labels, the table header text colors, and the "Total due" bar's `fillColor`). Change:
```ts
          business.logoDataUrl
            ? { image: business.logoDataUrl, width: 44, fit: [44, 44] as [number, number] }
            : { text: "" },
```
to:
```ts
          businessLogoOrPlaceholder(business, 44),
```

- [ ] **Step 9: Run the tests**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS, now including 5 new `template4 ...` test cases from the existing parametrized loop (renders invoice number/totals, respects showBusinessContact, respects showCashierName, uses the accent color, renders the logo). The "uses the accent color" case sets `accentColor: "#ff5500"` (not the default), so `templateAccent` returns `"#ff5500"` unchanged — same pass condition as templates 1–3. The "renders the business logo when set" case still passes for templates 1–3 too (`businessLogoOrPlaceholder` renders the real image whenever `logoDataUrl` is set, same as their old inline conditionals did).

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 10: Commit**

```bash
git add src/invoicing/templates/shared.ts src/invoicing/templates/shared.test.ts src/invoicing/templates/template1.ts src/invoicing/templates/template2.ts src/invoicing/templates/template3.ts src/invoicing/templates/template4.ts src/invoicing/templates/index.ts
git commit -m "feat(desktop): add Invoice Template 4 (black/gray wavy minimal, Garet) and per-template native accent colors"
```

---

### Task 5: Template 5 — Black/White circular monogram (Open Sans)

**Files:**
- Create: `src/invoicing/templates/template5.ts`
- Modify: `src/invoicing/templates/index.ts`

**Interfaces:**
- Consumes: same as Task 4, using `"OpenSans"` font family.
- Produces: `template5` added to `TEMPLATES`.

- [ ] **Step 1: Implement the template**

Create `src/invoicing/templates/template5.ts`:
```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Ultra-minimal circular monogram, matching the "Black and White Simple
// Minimalist Invoice A4" reference (hand-drawn circle simplified to a
// plain vector circle). Native color: near-black.
export const template5: InvoiceTemplate = (sale, business, invoicing, cashierName) => {
  const accent = templateAccent(invoicing.accentColor, "#1a1a1a");
  const initial = business.name.trim().charAt(0).toUpperCase() || "?";
  return {
    pageSize: "A4",
    pageMargins: [50, 50, 50, 50],
    content: [
      { ...businessLogoOrPlaceholder(business, 40), margin: [0, 0, 0, 10] as [number, number, number, number] },
      {
        columns: [
          { text: "I N V O I C E", fontSize: 30, bold: true, width: "*" },
          {
            width: 90,
            stack: [
              {
                canvas: [
                  { type: "ellipse", x: 40, y: 40, r1: 38, r2: 38, lineColor: accent, lineWidth: 1.5 },
                ],
              },
              {
                text: initial,
                fontSize: 26,
                bold: true,
                alignment: "center" as const,
                relativePosition: { x: 0, y: -68 },
              },
              {
                text: business.name.toUpperCase(),
                fontSize: 6.5,
                bold: true,
                alignment: "center" as const,
                relativePosition: { x: 0, y: -8 },
              },
            ],
          },
        ],
        margin: [0, 0, 0, 40] as [number, number, number, number],
      },
      {
        columns: [
          [
            { text: "ISSUED TO:", fontSize: 8.5, bold: true },
            { text: sale.customerName ?? "Walk-in customer", margin: [0, 4, 0, 0] as [number, number, number, number] },
            ...businessContactLines(business, invoicing.showBusinessContact),
          ],
          [
            {
              columns: [
                { text: "INVOICE NO:", fontSize: 9, alignment: "right" as const, width: "*" },
                { text: sale.invoiceNo, fontSize: 9, bold: true, alignment: "right" as const, width: "auto" },
              ],
            },
            {
              columns: [
                { text: "DATE:", fontSize: 9, alignment: "right" as const, width: "*" },
                { text: sale.date.slice(0, 10), fontSize: 9, alignment: "right" as const, width: "auto" },
              ],
            },
          ],
        ],
        margin: [0, 0, 0, 30] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 70, 45, 80],
          headerRows: 1,
          body: [
            [
              { text: "DESCRIPTION", fontSize: 8.5, bold: true },
              { text: "RATE", fontSize: 8.5, bold: true, alignment: "right" as const },
              { text: "QTY", fontSize: 8.5, bold: true, alignment: "right" as const },
              { text: "TOTAL", fontSize: 8.5, bold: true, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: String(l.qty), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: (i: number) => (i === 1 ? 1 : 0.5),
          vLineWidth: () => 0,
          hLineColor: () => "#c8c8c8",
          paddingTop: () => 7,
          paddingBottom: () => 7,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 12, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 80],
          body: [
            [
              { text: "SUBTOTAL", bold: true, fontSize: 9 },
              { text: formatMoney(sale.subtotalCents), bold: true, alignment: "right" as const },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "TOTAL", bold: true, color: accent },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const, color: accent },
            ],
          ],
        },
        layout: "noBorders",
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({ ...l, margin: [0, 20, 0, 0] as [number, number, number, number] })),
      footerNoteBlock(business, invoicing.showFooterNote),
    ],
    defaultStyle: { fontSize: 10, font: "OpenSans", color: "#1a1a1a" },
  };
};
```

- [ ] **Step 2: Register the template**

In `src/invoicing/templates/index.ts`, add:
```ts
import { template5 } from "./template5";
```
Change the `TEMPLATES` object to include `template5`:
```ts
export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3, template4, template5 };
```

- [ ] **Step 3: Run the tests**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS, including 5 new `template5 ...` cases.

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 4: Commit**

```bash
git add src/invoicing/templates/template5.ts src/invoicing/templates/index.ts
git commit -m "feat(desktop): add Invoice Template 5 (black/white circular monogram, Open Sans)"
```

---

### Task 6: Template 6 — Blue wavy banner (Garet)

**Files:**
- Create: `src/invoicing/templates/template6.ts`
- Modify: `src/invoicing/templates/index.ts`

**Interfaces:**
- Consumes: same as Task 4, using `"Garet"`.
- Produces: `template6` added to `TEMPLATES`.

- [ ] **Step 1: Implement the template**

Create `src/invoicing/templates/template6.ts`:
```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import type { Content } from "pdfmake/interfaces";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Curved banner header matching "Blue Modern Creative Professional
// Company Invoice". Native color: deep blue.
export const template6: InvoiceTemplate = (sale, business, invoicing, cashierName) => {
  const accent = templateAccent(invoicing.accentColor, "#1e3a8a");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [0, 0, 0, 50],
    content: [
      {
        canvas: [
          {
            type: "polyline",
            points: [
              { x: 0, y: 0 },
              { x: 595, y: 0 },
              { x: 595, y: 110 },
              { x: 300, y: 130 },
              { x: 0, y: 95 },
            ],
            closePath: true,
            color: accent,
          },
        ],
      },
      {
        absolutePosition: { x: 44, y: 34 },
        columns: [
          { ...(businessLogoOrPlaceholder(business, 32) as object), width: 32 } as Content,
          { text: "INVOICE", fontSize: 30, bold: true, color: palette.onAccent, width: "*", margin: [12, 0, 0, 0] as [number, number, number, number] },
          { text: `NO: ${sale.invoiceNo}`, fontSize: 10, bold: true, color: palette.onAccent, alignment: "right" as const, width: "auto" },
          { text: "", width: 44 },
        ],
      },
      {
        margin: [44, 150, 44, 0] as [number, number, number, number],
        columns: [
          [
            { text: "Bill To:", bold: true },
            { text: sale.customerName ?? "Walk-in customer" },
          ],
          [
            { text: "From:", bold: true, alignment: "right" as const },
            { text: business.name, alignment: "right" as const },
            ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
              ...c,
              alignment: "right" as const,
            })),
          ],
        ],
        margin: [44, 30, 44, 0] as [number, number, number, number],
      },
      {
        margin: [44, 18, 44, 0] as [number, number, number, number],
        text: `Date: ${sale.date.slice(0, 10)}`,
      },
      {
        margin: [44, 18, 44, 0] as [number, number, number, number],
        table: {
          widths: ["*", 45, 75, 85],
          headerRows: 1,
          body: [
            [
              { text: "Description", bold: true, color: palette.onAccent, fillColor: accent },
              { text: "Qty", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Price", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Total", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: String(l.qty), alignment: "right" as const },
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: () => 0.5,
          vLineWidth: () => 0,
          hLineColor: () => "#dddddd",
        },
      },
      {
        margin: [44, 10, 44, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            [
              { text: "Sub Total", bold: true, color: palette.onAccent, fillColor: accent, margin: [8, 6, 0, 6] as [number, number, number, number] },
              { text: formatMoney(sale.subtotalCents), bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const, margin: [0, 6, 8, 6] as [number, number, number, number] },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "Total", bold: true },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
            ],
          ],
        },
        layout: { hLineWidth: () => 0, vLineWidth: () => 0 },
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({
        ...l,
        margin: [44, 20, 44, 0] as [number, number, number, number],
      })),
      {
        margin: [44, 24, 44, 0] as [number, number, number, number],
        columns: [
          footerNoteBlock(business, invoicing.showFooterNote),
          { text: "Thank You!", fontSize: 22, bold: true, color: accent, alignment: "right" as const },
        ],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Garet" },
  };
};
```

- [ ] **Step 2: Register the template**

In `src/invoicing/templates/index.ts`, add:
```ts
import { template6 } from "./template6";
```
Update `TEMPLATES`:
```ts
export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3, template4, template5, template6 };
```

- [ ] **Step 3: Run the tests**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS, including 5 new `template6 ...` cases.

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 4: Commit**

```bash
git add src/invoicing/templates/template6.ts src/invoicing/templates/index.ts
git commit -m "feat(desktop): add Invoice Template 6 (blue wavy banner, Garet)"
```

---

### Task 7: Template 7 — Red/black triangular (Montserrat + PT Serif + Brittany)

**Files:**
- Create: `src/invoicing/templates/template7.ts`
- Modify: `src/invoicing/templates/index.ts`

**Interfaces:**
- Consumes: same as Task 4, using `"Montserrat"`, `"Serif"` (PT Serif, already registered — reused, not re-embedded), and `"Brittany"`.
- Produces: `template7` added to `TEMPLATES`.

- [ ] **Step 1: Implement the template**

Create `src/invoicing/templates/template7.ts`:
```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Matches "Red Modern Company Invoice": a two-tone (accent + dark)
// geometric triangle corner, Montserrat headings, PT Serif body/table
// text, Brittany-script "Thank You!" -- confirmed as the one template
// using three distinct font families. Native color: deep red.
export const template7: InvoiceTemplate = (sale, business, invoicing, cashierName) => {
  const accent = templateAccent(invoicing.accentColor, "#9c1c3c");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [44, 110, 44, 50],
    content: [
      {
        absolutePosition: { x: 0, y: 0 },
        canvas: [
          {
            type: "polyline",
            points: [
              { x: 300, y: 0 },
              { x: 595, y: 0 },
              { x: 595, y: 140 },
            ],
            closePath: true,
            color: "#1a1a1a",
          },
          {
            type: "polyline",
            points: [
              { x: 380, y: 0 },
              { x: 595, y: 0 },
              { x: 595, y: 100 },
            ],
            closePath: true,
            color: accent,
          },
        ],
      },
      businessLogoOrPlaceholder(business, 32),
      { text: business.name, font: "Montserrat", bold: true, fontSize: 11, margin: [0, 8, 0, 6] as [number, number, number, number] },
      { text: "INVOICE", font: "Montserrat", bold: true, fontSize: 30, color: accent, margin: [0, 0, 0, 18] as [number, number, number, number] },
      {
        columns: [
          [
            { text: "Bill To:", font: "Montserrat", bold: true },
            { text: sale.customerName ?? "Walk-in customer" },
          ],
          [
            { text: "From:", font: "Montserrat", bold: true, alignment: "right" as const },
            { text: business.name, alignment: "right" as const },
            ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
              ...c,
              alignment: "right" as const,
            })),
          ],
        ],
        margin: [0, 0, 0, 16] as [number, number, number, number],
      },
      { text: `Date: ${sale.date.slice(0, 10)}   No: ${sale.invoiceNo}`, margin: [0, 0, 0, 16] as [number, number, number, number] },
      {
        table: {
          widths: ["*", 45, 75, 85],
          headerRows: 1,
          body: [
            [
              { text: "Description", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent },
              { text: "Qty", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Price", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Total", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: String(l.qty), alignment: "right" as const },
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: () => 0.5,
          vLineWidth: () => 0,
          hLineColor: () => accent,
        },
      },
      {
        margin: [0, 10, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            [
              { text: "Sub Total", bold: true, color: "#ffffff", fillColor: "#1a1a1a", margin: [8, 6, 0, 6] as [number, number, number, number] },
              { text: formatMoney(sale.subtotalCents), bold: true, color: "#ffffff", fillColor: "#1a1a1a", alignment: "right" as const, margin: [0, 6, 8, 6] as [number, number, number, number] },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "Total", bold: true },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
            ],
          ],
        },
        layout: { hLineWidth: () => 0, vLineWidth: () => 0 },
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({
        ...l,
        margin: [0, 20, 0, 0] as [number, number, number, number],
      })),
      {
        margin: [0, 26, 0, 0] as [number, number, number, number],
        columns: [
          footerNoteBlock(business, invoicing.showFooterNote),
          { text: "Thank You!", font: "Brittany", fontSize: 32, color: "#1a1a1a", alignment: "right" as const },
        ],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Serif" },
  };
};
```

- [ ] **Step 2: Register the template**

In `src/invoicing/templates/index.ts`, add:
```ts
import { template7 } from "./template7";
```
Update `TEMPLATES`:
```ts
export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3, template4, template5, template6, template7 };
```

- [ ] **Step 3: Run the tests**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS, including 5 new `template7 ...` cases.

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 4: Commit**

```bash
git add src/invoicing/templates/template7.ts src/invoicing/templates/index.ts
git commit -m "feat(desktop): add Invoice Template 7 (red/black triangular, Montserrat+PT Serif+Brittany)"
```

---

### Task 8: Template 8 — Simple letter-spaced line (Open Sans)

**Files:**
- Create: `src/invoicing/templates/template8.ts`
- Modify: `src/invoicing/templates/index.ts`

**Interfaces:**
- Consumes: same as Task 4, using `"OpenSans"`.
- Produces: `template8` added to `TEMPLATES`.

- [ ] **Step 1: Implement the template**

Create `src/invoicing/templates/template8.ts`:
```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Matches "Simple Minimalist Business Invoice": letter-spaced heading with
// a rule to its left, Issued To / meta two-column, Pay To bank-info block.
// Native color: near-black. Kept distinct from template2 (Formal) per
// explicit user choice.
export const template8: InvoiceTemplate = (sale, business, invoicing, cashierName) => {
  const accent = templateAccent(invoicing.accentColor, "#1a1a1a");
  return {
    pageSize: "A4",
    pageMargins: [50, 50, 50, 50],
    content: [
      businessLogoOrPlaceholder(business, 32),
      {
        columns: [
          {
            width: "*",
            canvas: [{ type: "line", x1: 0, y1: 12, x2: 300, y2: 12, lineWidth: 1, lineColor: accent }],
          },
          { text: "I N V O I C E", fontSize: 24, width: "auto" },
        ],
        margin: [0, 10, 0, 40] as [number, number, number, number],
      },
      {
        columns: [
          [
            { text: "ISSUED TO:", fontSize: 8.5, bold: true },
            { text: sale.customerName ?? "Walk-in customer", margin: [0, 4, 0, 0] as [number, number, number, number] },
          ],
          [
            {
              columns: [
                { text: "INVOICE NO:", fontSize: 9, alignment: "right" as const, width: "*" },
                { text: sale.invoiceNo, fontSize: 9, bold: true, alignment: "right" as const, width: "auto" },
              ],
            },
            {
              columns: [
                { text: "DATE:", fontSize: 9, alignment: "right" as const, width: "*" },
                { text: sale.date.slice(0, 10), fontSize: 9, alignment: "right" as const, width: "auto" },
              ],
            },
          ],
        ],
        margin: [0, 0, 0, 14] as [number, number, number, number],
      },
      {
        text: "PAY TO:",
        fontSize: 8.5,
        bold: true,
      },
      {
        text: businessContactLines(business, invoicing.showBusinessContact)
          .map((l) => l.text)
          .filter(Boolean)
          .join("  ·  ") || business.name,
        fontSize: 9,
        margin: [0, 4, 0, 30] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 70, 45, 80],
          headerRows: 1,
          body: [
            [
              { text: "DESCRIPTION", fontSize: 8.5, bold: true },
              { text: "UNIT PRICE", fontSize: 8.5, bold: true, alignment: "right" as const },
              { text: "QTY", fontSize: 8.5, bold: true, alignment: "right" as const },
              { text: "TOTAL", fontSize: 8.5, bold: true, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: String(l.qty), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: (i: number) => (i === 1 ? 1 : 0),
          vLineWidth: () => 0,
          hLineColor: () => accent,
          paddingTop: () => 7,
          paddingBottom: () => 7,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 12, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 80],
          body: [
            [
              { text: "SUBTOTAL", bold: true, fontSize: 9 },
              { text: formatMoney(sale.subtotalCents), bold: true, alignment: "right" as const },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "TOTAL", bold: true, color: accent },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const, color: accent },
            ],
          ],
        },
        layout: "noBorders",
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({ ...l, margin: [0, 20, 0, 0] as [number, number, number, number] })),
      footerNoteBlock(business, invoicing.showFooterNote),
    ],
    defaultStyle: { fontSize: 10, font: "OpenSans", color: "#1a1a1a" },
  };
};
```

- [ ] **Step 2: Register the template**

In `src/invoicing/templates/index.ts`, add:
```ts
import { template8 } from "./template8";
```
Update `TEMPLATES`:
```ts
export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3, template4, template5, template6, template7, template8 };
```

- [ ] **Step 3: Run the tests**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS, including 5 new `template8 ...` cases.

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 4: Commit**

```bash
git add src/invoicing/templates/template8.ts src/invoicing/templates/index.ts
git commit -m "feat(desktop): add Invoice Template 8 (simple letter-spaced line, Open Sans)"
```

---

### Task 9: Template 9 — White chevron corporate (fixed body font + The Bigmaker accent)

**Files:**
- Create: `src/invoicing/templates/template9.ts`
- Modify: `src/invoicing/templates/index.ts`

**Interfaces:**
- Consumes: same as Task 4, using `"Roboto"` (already registered, used as this template's clean body/heading font since the reference's own body font wasn't confirmed from a source file) and `"TheBigmaker"` (for one decorative signature-style line only).
- Produces: `template9` added to `TEMPLATES` — the 9th and final key, completing the map.

- [ ] **Step 1: Implement the template**

Create `src/invoicing/templates/template9.ts`:
```ts
import type { Content } from "pdfmake/interfaces";
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Matches "White Simple Invoice": a chevron logo mark, bold "INVOICE"
// heading, dotted table row separators, a subtle corner triangle. Body
// font is Roboto (the reference's own body font wasn't confirmed from a
// Canva source file); The Bigmaker (script) is used for one decorative
// closing line only. Native color: near-black.
export const template9: InvoiceTemplate = (sale, business, invoicing, cashierName) => {
  const accent = templateAccent(invoicing.accentColor, "#1a1a1a");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [50, 50, 50, 50],
    content: [
      {
        absolutePosition: { x: 0, y: 0 },
        canvas: [
          {
            type: "polyline",
            points: [
              { x: 0, y: 0 },
              { x: 140, y: 0 },
              { x: 0, y: 100 },
            ],
            closePath: true,
            color: palette.tint,
          },
        ],
      },
      {
        columns: [
          { text: "INVOICE", fontSize: 34, bold: true, width: "*" },
          {
            width: "auto",
            stack: [
              { ...(businessLogoOrPlaceholder(business, 28) as object), alignment: "right" as const } as Content,
              {
                canvas: [
                  { type: "polyline", points: [{ x: 0, y: 0 }, { x: 14, y: 10 }, { x: 0, y: 20 }, { x: 6, y: 10 }], closePath: true, color: accent },
                  { type: "polyline", points: [{ x: 12, y: 0 }, { x: 26, y: 10 }, { x: 12, y: 20 }, { x: 18, y: 10 }], closePath: true, color: accent },
                ],
                margin: [0, 6, 0, 0] as [number, number, number, number],
              },
              { text: business.name, bold: true, fontSize: 12, alignment: "right" as const, margin: [0, 6, 0, 0] as [number, number, number, number] },
              ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
                ...c,
                fontSize: 8.5,
                alignment: "right" as const,
              })),
            ],
          },
        ],
        margin: [0, 0, 0, 30] as [number, number, number, number],
      },
      {
        columns: [
          [
            { text: "Invoice No:", bold: true, fontSize: 9 },
            { text: sale.invoiceNo, fontSize: 9, margin: [0, 0, 0, 8] as [number, number, number, number] },
            { text: "Bill to:", bold: true, fontSize: 9 },
            { text: sale.customerName ?? "Walk-in customer", fontSize: 9 },
          ],
          [
            { text: "Date:", bold: true, fontSize: 9, alignment: "right" as const },
            { text: sale.date.slice(0, 10), fontSize: 9, alignment: "right" as const },
          ],
        ],
        margin: [0, 0, 0, 24] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 70, 80],
          headerRows: 1,
          body: [
            [
              { text: "Description", bold: true },
              { text: "Price", bold: true, alignment: "right" as const },
              { text: "Amount", bold: true, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: () => 0.75,
          vLineWidth: () => 0,
          hLineColor: () => "#bbbbbb",
          dashLine: () => ({ length: 2, space: 2 }) as unknown as undefined,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 10, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "Total", bold: true, fontSize: 13 },
              { text: formatMoney(sale.grandTotalCents), bold: true, fontSize: 13, alignment: "right" as const },
            ],
          ],
        },
        layout: "noBorders",
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({ ...l, margin: [0, 20, 0, 0] as [number, number, number, number] })),
      { text: "", margin: [0, 20, 0, 0] as [number, number, number, number] },
      footerNoteBlock(business, invoicing.showFooterNote),
      {
        text: "Thank you",
        font: "TheBigmaker",
        fontSize: 28,
        color: accent,
        margin: [0, 16, 0, 0] as [number, number, number, number],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Roboto" },
  };
};
```

- [ ] **Step 2: Register the template**

In `src/invoicing/templates/index.ts`, add:
```ts
import { template9 } from "./template9";
```
Update `TEMPLATES` (now all 9 keys):
```ts
export const TEMPLATES: Record<string, InvoiceTemplate> = { template1, template2, template3, template4, template5, template6, template7, template8, template9 };
```

- [ ] **Step 3: Run the tests**

Run: `npx vitest run src/invoicing/templates/templates.test.ts`
Expected: PASS, now covering all 9 templates (45 test cases from the parametrized loop: 5 assertions × 9 templates).

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors — this also confirms `TemplateId` (derived via `keyof typeof TEMPLATES`) now includes all 9 keys, matching `InvoicingSettings["template"]`'s 9-value enum from Task 3.

- [ ] **Step 4: Commit**

```bash
git add src/invoicing/templates/template9.ts src/invoicing/templates/index.ts
git commit -m "feat(desktop): add Invoice Template 9 (white chevron corporate, Roboto + The Bigmaker accent)"
```

---

### Task 10: E2E coverage and full regression pass

**Files:**
- Modify: `e2e/specs/09-invoice-customization.spec.ts`

**Interfaces:**
- Consumes: all 9 templates now registered (Tasks 3–9), the numbered picker labels ("Invoice Template 1" ... "Invoice Template 9") from Task 3.

- [ ] **Step 1: Update the existing template-switching assertions**

In `e2e/specs/09-invoice-customization.spec.ts`, find the step that switches the template dropdown (currently selects `"Formal"` via `page.getByRole("option", { name: "Formal" })` or similar, per the existing test flow) and the later step that resets settings back to defaults (currently selects `"Classic"`). Update both option-name lookups to the new numbered labels:
- Replace `page.getByRole("option", { name: "Formal" })` with `page.getByRole("option", { name: "Invoice Template 2" })` (Formal = template2, per Task 3's mapping).
- Replace `page.getByRole("option", { name: "Classic" })` (in the settings-reset cleanup block) with `page.getByRole("option", { name: "Invoice Template 1" })` (Classic = template1, the default).

- [ ] **Step 2: Add a new-template regression check**

Immediately after the existing Formal/template2 switch-and-verify block in the same spec (reuse the existing `preview`/`initialSrc`/`toPass` pattern already in that file — do not duplicate the whole test, extend the existing one), add a second template switch to prove a brand-new template (not just a renamed one) also regenerates a real PDF:
```ts
  const beforeTemplate4Src = await preview.getAttribute("src");
  await comboboxes.nth(0).click();
  await page.getByRole("option", { name: "Invoice Template 4" }).click();
  await expect(async () => {
    const src = await preview.getAttribute("src");
    expect(src).not.toBe(beforeTemplate4Src);
    expect(src).toMatch(/^data:application\/pdf/);
  }).toPass({ timeout: 10_000, intervals: [500] });
```
Place this block right after the existing Formal-switch verification and before the Serif-font-switch step, so it runs against Template 2's already-confirmed-different `src` as its baseline.

- [ ] **Step 3: Run the e2e suite**

Run: `npm run test:e2e -- --reporter=list --grep "09-invoice-customization"`
Expected: PASS. This launches the real Tauri app via Playwright/CDP and can take a minute or two.

- [ ] **Step 4: Run the full backend and frontend suites one more time**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all pass (rerun once if the known pre-existing `categories_test` shared-Postgres flake appears).

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 5: Run the full e2e suite**

Run: `npm run test:e2e -- --reporter=list`
Expected: all 11 specs pass — this is the final end-to-end proof that all 9 templates coexist correctly with every other feature in the app.

- [ ] **Step 6: Commit**

```bash
git add e2e/specs/09-invoice-customization.spec.ts
git commit -m "test(desktop): extend e2e coverage for the numbered template picker and a new template"
```
