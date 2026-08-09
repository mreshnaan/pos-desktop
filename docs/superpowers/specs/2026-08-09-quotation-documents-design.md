# Quotation Documents Design

**Status:** Approved by user, ready for implementation planning.

## Problem

novapos has no way to give a customer a priced quotation/estimate before a sale happens (e.g. "customer wants a desktop built, needs a quote first"). Every priced document today is a `Sale` — committed, paid or on credit, and deducting stock immediately. The user wants a separate, tracked document type: pick products from the existing catalog (same as POS), generate a priced PDF, and later convert an accepted quote into a real sale without retyping it.

## Scope

- **Own page, own nav item** ("Quotations", next to Purchases/Suppliers) — not folded into the Invoices page (shaped around paid/balance columns that don't apply to a quote) and not built inside POS's checkout flow (which is for immediate payment).
- **Product-catalog-based only**: every quote line references an existing `Product`, exactly like POS/Purchases. No freeform/custom line items — matches this app's existing "industrial level standard POS" convention (per the same standard already applied to category hierarchy).
- **Lifecycle**: `open` → `converted` (once turned into a real sale). "Expired" is a derived display state (an open quote past its `expiresAt` date), never a persisted status — no separate sent/accepted/rejected steps, and no background job needed to transition anything.
- **Access**: everyone (cashier + admin), same as POS/Products/Customers — not admin-restricted like Purchases/Suppliers/Reports.
- **Explicitly deferred, not built now**: freeform custom line items, a customer-facing accept/reject workflow, quote-specific discounting rules beyond what Sale already supports, editing a quote after conversion.

## Data Model

New `quotations` + `quotation_lines` tables, modeled directly on `sales`/`sale_lines` minus payment fields, in both migration sets (SQLite `NNNN=0020`, Postgres `NNNN=0017`):

**SQLite** (`src-tauri/migrations/sqlite/0020_quotations.sql`):
```sql
CREATE TABLE quotations (
  id text PRIMARY KEY,
  quote_no text NOT NULL,
  customer_id text,
  customer_name text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL DEFAULT 0,
  invoice_discount_cents integer NOT NULL DEFAULT 0,
  discount_total_cents integer NOT NULL DEFAULT 0,
  tax_rate_pct real,
  tax_cents integer NOT NULL DEFAULT 0,
  grand_total_cents integer NOT NULL,
  status text NOT NULL CHECK (status IN ('open', 'converted')) DEFAULT 'open',
  expires_at text NOT NULL,
  converted_sale_id text REFERENCES sales(id),
  created_by text NOT NULL,
  date text NOT NULL,
  updated_at text NOT NULL
);

CREATE TABLE quotation_lines (
  id text PRIMARY KEY,
  quotation_id text NOT NULL REFERENCES quotations(id),
  product_id text NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty real NOT NULL,
  unit_price_cents integer NOT NULL,
  discount_kind text,
  discount_value real
);
```

**Postgres** mirrors this with `uuid` ids/FKs (matching `sales`/`sale_lines`'s existing convention) and the same `DEFERRABLE INITIALLY DEFERRED` treatment on `converted_sale_id` used for cross-row FKs elsewhere in this schema, so a sync pull can land a quotation and its eventual converted-sale link without insertion-order issues.

No `paid_cents`/`balance_cents`/`payment_method` columns — nothing has been paid on a quote.

### Numbering

Reuses the existing `formatInvoiceNo`/`nextDeviceSeq` machinery from `src/domain/invoiceNumber.ts` (device-code + date + per-device sequence), with its own **separate** localStorage sequence key (`novapos.deviceSeqQuote`, alongside the existing `novapos.deviceSeq` for invoices) so quote and invoice sequence counters don't share state — a shop's first quote of the day should read `QUO-...-0001`, not skip ahead because an invoice was already made that day on the same device.

## Backend (`src-tauri/src/commands/quotations.rs`, new)

- `create_quotation`: validates every line's `product_id` exists and is active (same validation `commit_sale` already does), computes totals via the same `computeTotals`-equivalent logic already shared with sales, sets `expires_at` from the input (frontend defaults it from Settings, see below), inserts locally, enqueues an outbox entry. No stock deduction — a quote reserves nothing.
- `convert_quotation_to_sale`: called once POS completes a sale created from `?fromQuotation=<id>` (see Convert to Sale below) — sets `status = 'converted'`, `converted_sale_id = <new sale id>`.
- `list_quotations` / `search_quotations_by_quote_no`: paginated, mirrors `list_sales`/`search_sales_by_invoice_no`.
- **Expiry**: never written to `status`. `list_quotations` returns the raw `status` (`open`/`converted`) plus `expires_at`; the frontend derives an "Expired" badge whenever `status === "open" && expiresAt < today`. Matches this app's existing preference for simple, no-daemon logic over scheduled tasks.

## Sync (`src-tauri/src/commands/sync/quotations.rs`, new)

Mirrors `sync/sales.rs`'s existing push/pull/outbox pattern exactly: `quotations` and `quotation_lines` join the drain-and-push and pull-and-apply cycle, same last-write-wins-by-`updated_at` model, same outbox mechanism. No new sync concepts.

## Frontend

### Schema (`src/data/schemas.ts`)

```ts
export const quotationLineSchema = z.object({
  productId: z.string().min(1),
  name: z.string().min(1),
  qty: z.number().positive(),
  unitPriceCents: cents,
  discount: discountSchema.nullish(),
});

export const quotationSchema = z.object({
  quoteNo: z.string().min(1),
  customerId: z.string().optional(),
  customerName: z.string().optional(),
  type: z.enum(["retail", "wholesale"]),
  lines: z.array(quotationLineSchema).min(1),
  invoiceDiscount: discountSchema.nullish(),
  subtotalCents: cents,
  lineDiscountCents: cents,
  invoiceDiscountCents: cents,
  discountTotalCents: cents,
  taxRatePct: z.number().min(0).max(100).optional(),
  taxCents: cents,
  grandTotalCents: cents,
  status: z.enum(["open", "converted"]),
  expiresAt: isoDate,
  convertedSaleId: z.string().optional(),
  createdBy: z.string().min(1),
  date: isoDate,
});
```

### Quotations page (`src/features/quotations/QuotationsPage.tsx`, new)

List view: `DataTable` of quotes (quote #, customer, date, grand total, status badge, expiry date) — same paginated `useInfiniteList` pattern as Products/Customers/Purchases, with `["quotations"]` invalidated on every mutation per this app's established invalidation discipline.

### Quote form (`src/features/quotations/QuotationFormDialog.tsx`, new)

Product-search-and-add cart, structurally the same interaction as POS's cart-building (search product → add line → adjust qty/price) but a new, separate component — not a reuse of `PosPage`'s cart, per the earlier decision to keep quote-building isolated from checkout. Customer picker uses the existing `SearchCombobox` pattern (per this project's standing searchable-picker convention). `type` is derived the same way POS's cart already does (`customer?.type ?? "retail"`, see `cartStore.ts`), which selects `retailPriceCents` vs `wholesalePriceCents` per product line — not a separate field the user picks. Expiry date field defaults from the new Settings field (below), editable per-quote.

### PDF generation (`src/invoicing/`)

Extends `InvoiceTemplate`'s signature with a `documentType: "invoice" | "quotation"` parameter. Each of the 9 existing templates:
- Renders "QUOTATION" instead of "INVOICE" in its heading when `documentType === "quotation"`.
- Omits the paid/balance/payment-method rows (quotes have none of these) — only the priced line items, discounts, tax, and grand total render, identical arithmetic to an invoice.
- Otherwise unchanged: same font, same native/admin-picked accent color, same logo placeholder, same layout — a quote from this shop looks like their invoices, just labeled differently.

No new templates, no new fonts, no new Settings picker beyond what already exists for invoices.

### Convert to Sale

"Convert to Sale" button on a quote navigates to `/pos?fromQuotation=<id>` — the same query-param cross-page handoff pattern this app already uses for `?justSold=` on the Invoices page. `PosPage` reads the param on mount, fetches the quote via `quotationsRepo.get(id)`, and pre-fills its cart with the same product lines/quantities/prices. The cashier can still adjust before completing payment exactly as normal — this is real POS checkout, not a shortcut around it. On successful `commitSale`, if `fromQuotation` was set, `convert_quotation_to_sale` is called to flip the quote's status and link it.

### Settings (`src/features/settings/InvoicingTab.tsx`)

Two new fields alongside the existing invoice prefix: **Quotation prefix** (`quotePrefix`, default `"QUO"`) and **Quote validity (days)** (`quoteValidityDays`, default `14`) — same form/save pattern as the existing invoice prefix field, persisted on `InvoicingSettings`.

## Testing

**Backend (Rust)**: create rejects an inactive/unknown product line; totals computation matches Sale's existing arithmetic tests; convert sets status + `converted_sale_id` correctly; expiry read-time computation correctly flags a past-due open quote as expired without a status write.

**Frontend (Vitest)**: quote form validates and submits; PDF template snapshot-style test (matching `templates.test.ts`'s existing parametrized pattern) confirms `documentType: "quotation"` renders "QUOTATION" and omits paid/balance rows for all 9 templates; Settings form persists the two new fields.

**E2E**: new `e2e/specs/11-quotations.spec.ts` — create a quotation from an existing product, see it listed as Open, convert it to a sale via POS (cart pre-filled), confirm it now shows Converted and links to the resulting invoice.

## Non-Goals

- Freeform/custom line items not tied to an existing product.
- A customer-facing accept/reject workflow (sent/accepted/rejected statuses).
- Editing a quote after it's been converted.
- A background job to auto-expire quotes — expiry is computed at read time.
