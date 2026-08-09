# Nine Invoice Templates Design

**Status:** Approved by user, ready for implementation planning.

## Problem

The app currently ships 3 invoice templates (Classic, Formal, Modern). The user provided 6 real reference invoice designs and wants them added, bringing the total to 9. All 9 templates are renamed to a numbered scheme (no descriptive names). Several of the new designs use real, licensed fonts beyond the two currently embedded (Roboto, PT Serif).

## Scope

- **9 templates total**, numbered `template1`–`template9`, internal IDs and display labels both numbered (no descriptive names anywhere in the UI).
- **Mapping** (preserves current default and the order the designs were selected in):
  1. `template1` = current Classic (unchanged layout)
  2. `template2` = current Formal (unchanged layout)
  3. `template3` = current Modern (unchanged layout)
  4. `template4` = "Black/Gray wavy minimal" reference (bold black wordmark, light-gray table header, dark organic wave shape at the page bottom)
  5. `template5` = "Black/White circular monogram" reference (ultra-minimal, letter-spaced heading, circular monogram mark simplified to a plain circle + initials, thin-rule table)
  6. `template6` = "Blue wavy banner" reference (deep-blue curved banner header, white reversed heading text, solid-color table header, colored "Sub Total" bar, script "Thank You!")
  7. `template7` = "Red/black triangular" reference (red heading, red+black geometric triangle corner decoration, red table header, dark "Sub Total" bar, script "Thank You!")
  8. `template8` = "Simple letter-spaced line" reference (already close to current Formal's letter-spaced-heading-with-a-rule style, kept as a distinct template per the user's explicit design choice)
  9. `template9` = "White chevron corporate" reference (chevron logo mark, bold heading, dotted-line table row separators, subtle corner triangle decoration)
- **Fonts**: confirmed per-template (from the user's own Canva source files, screenshotted mid-session) rather than guessed:
  - `template4`: **Garet**
  - `template5`: **Open Sans**
  - `template6`: **Garet**
  - `template7`: **Montserrat** (headings) + **PT Serif** (already embedded; body text) + **Brittany** (script, "Thank You!" accent)
  - `template8`: **Open Sans**
  - `template9`: **The Bigmaker** (script, decorative accent — the reference's own font wasn't visible in a screenshot; this is the closest real match once the initially-misheard name "The Bugmaker"/"Big Marker" was resolved to "The Bigmaker," a Din Studio handwritten/signature font)
  - `template1`–`template3` keep their existing Roboto/PT Serif sans/serif toggle, unchanged.
- All 6 new font families (Montserrat, Open Sans, Garet, Brittany, The Bigmaker; PT Serif already present) have been downloaded as real TTF files and verified (valid `sfnt` magic bytes). Licensing: Montserrat and Open Sans are genuine Google Fonts (SIL Open Font License, unrestricted). Garet is free for both personal and commercial use per its foundry (Type Forward). Brittany and The Bigmaker are personal-use-only licenses — the user confirmed this app is for personal use, so that's acceptable; a future commercial release of this app would need paid licenses for those two specifically.
- **Explicitly out of scope**: a font picker for the new templates (each new template's font is fixed/baked-in, not user-selectable — only `template1`–`3` keep the existing sans/serif toggle), redesigning `template1`–`3`'s layouts, quotation/estimate documents (a separate, unrelated feature raised earlier in the same conversation).

## Data Model & Migration

`invoicing_settings.template` is a plain string column. Postgres additionally has a live `CHECK (template IN ('classic', 'modern', 'formal'))` constraint on the shared dev database. A new migration:
1. `UPDATE invoicing_settings SET template = CASE template WHEN 'classic' THEN 'template1' WHEN 'formal' THEN 'template2' WHEN 'modern' THEN 'template3' ELSE template END` — rewrites any existing rows *before* the constraint changes, so no row is ever left violating a new constraint (the exact class of bug found and fixed on the category-hierarchy branch).
2. Drop and recreate the CHECK constraint to allow `'template1'` through `'template9'`.
3. SQLite has no CHECK constraint on this column today, but gets the equivalent `UPDATE` for consistency (SQLite migrations in this app have historically been safe to edit in-place only when never applied to a persistent DB outside dev checkouts — this one predates any real install, per the same reasoning applied on the category-hierarchy branch, so a plain `UPDATE`-only migration, no constraint needed).

Zod schema: `template: z.enum(["template1", ..., "template9"])`. `DEFAULT_INVOICING.template` stays `"template1"` (was `"classic"`) — the default behavior for a fresh install is unchanged, only the stored identifier's spelling changes.

## File Structure

- `src/invoicing/templates/classic.ts` → renamed `template1.ts` (content unchanged)
- `src/invoicing/templates/formal.ts` → renamed `template2.ts` (content unchanged)
- `src/invoicing/templates/modern.ts` → renamed `template3.ts` (content unchanged)
- Six new files: `template4.ts` through `template9.ts`, one per new design, each built the same way the existing templates are (a function taking `(sale, business, invoicing, cashierName)` returning a pdfmake `TDocumentDefinitions`), reusing `shared.ts`'s `deriveAccentPalette` so the user's Theme color swatches recolor every themed element in the new templates too (not just text), matching the rule already established for templates 1–3.
- `src/invoicing/templates/index.ts`: `TEMPLATES` map updated to the 9 numbered keys.
- `src/invoicing/fonts/`: new base64-embedded font files following the exact existing `ptSerifBase64.ts` pattern — one `.ts` file per font weight (Montserrat regular+bold, Open Sans regular+bold, Garet regular+bold, Brittany single weight, The Bigmaker single weight).
- `src/invoicing/pdf.ts`: registers the 5 new font families with pdfmake (`addFonts`), alongside the existing Roboto/Serif registrations.
- `src/features/settings/InvoicingTab.tsx`: template picker becomes a 9-item list labeled "Invoice Template 1" through "Invoice Template 9"; `TEMPLATE_DESCRIPTIONS` updated to the new keys with a one-line description per template (matching the existing style, e.g. "Bold wordmark with an organic wave footer — best for a modern minimal look").

## Shape Reproduction (pdfmake canvas)

Reused technique already proven by the current Modern template's accent header band:
- `template4`'s organic wave footer, `template6`'s curved banner header, and `template7`'s diagonal triangle corner are approximated with pdfmake `canvas` polygon/bezier paths — visually close to the references, not a pixel-perfect SVG import.
- `template5`'s hand-drawn circular monogram simplifies to a plain vector circle (canvas `type: "ellipse"`) with the business initials/name inside, since genuine hand-drawn linework isn't reproducible in pdfmake's vector primitives.
- `template9`'s chevron logo mark is a small set of canvas polygons (two or three angled quadrilaterals), matching the reference's geometric arrow icon.

## Testing

- Backend: a new Rust test for the `invoicing_settings` migration confirming a row stored as `'classic'`/`'formal'`/`'modern'` reads back as `'template1'`/`'template2'`/`'template3'` after migrating, and that the Postgres CHECK constraint accepts all 9 new values and rejects an invalid one.
- Frontend: extends the existing `templates.test.ts` pattern (one "renders the business logo when set" test per template, already required for all templates) to the 6 new templates. `InvoicingTab.test.tsx`/`shared.test.ts` coverage extended for the numbered picker and any new `shared.ts` additions.
- E2E: extends `e2e/specs/09-invoice-customization.spec.ts`'s existing template-switching coverage to also select at least one of the new templates and confirm a real PDF regenerates, matching the existing test's proof strategy (live preview `src` changes to a new `data:application/pdf` URL).

## Non-Goals

- A font picker for templates 4–9 (fonts are fixed per template, not user-selectable).
- Redesigning templates 1–3's layouts (only their internal IDs change).
- The quotation/estimate document feature raised earlier in the same conversation — unrelated, unbuilt, out of scope here.
- Resolving Brittany/The Bigmaker's licensing for a future commercial release of this app — accepted as personal-use-only for now, per explicit user confirmation.
