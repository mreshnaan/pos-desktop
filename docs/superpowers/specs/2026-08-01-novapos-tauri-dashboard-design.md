# NovaPOS Tauri Desktop — Dashboard Phase Design

## 1. Goal

Port the Dashboard page to the Tauri desktop app, reusing the real `src/features/dashboard/*` feature code unmodified, and — per this phase's explicit scope decision — build the real maintained `summaries` aggregate table this time, matching the original Firestore architecture exactly, rather than a lightweight direct-query shortcut. This closes a gap the Sales/POS phase deliberately deferred.

## 2. Scope

**In scope:** the `summaries` aggregate data model (parent + two child tables), extending `do_commit_sale` to write to it, sync push/pull for the new aggregate delta, `getMySalesTotal` (a live cashier-scoped aggregate, not summary-table-backed), the Dashboard page itself, and making `/dashboard` the new index-route landing page.

**Out of scope (deferred to a future Reports phase):** the actual Reports UI (`src/features/reports/ReportsPage.tsx` is not wired in this phase — only `reportMath.ts`'s pure `mergeSummaries` function is reused, since `DashboardPage.tsx` already depends on it), any date-range picker beyond "today," top-products/by-cashier breakdown tables (the data model supports them from day one, but no UI renders them yet).

## 3. Data model

New tables, Postgres + SQLite, dual-migration pattern:

```sql
CREATE TABLE summaries (
  date_key text PRIMARY KEY,           -- YYMMDD, e.g. '260801'
  sales_count integer NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  net_cents integer NOT NULL DEFAULT 0,
  cost_cents integer NOT NULL DEFAULT 0,
  profit_cents integer NOT NULL DEFAULT 0,
  discount_cents integer NOT NULL DEFAULT 0,
  tax_cents integer NOT NULL DEFAULT 0
);

CREATE TABLE summary_by_cashier (
  date_key text NOT NULL REFERENCES summaries(date_key),
  cashier_id uuid NOT NULL REFERENCES users(id),   -- SQLite: no FK, matches existing convention (no local users table)
  count integer NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, cashier_id)
);

CREATE TABLE summary_by_product (
  date_key text NOT NULL REFERENCES summaries(date_key),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, product_id)
);
```

**Idempotency marker:** `sales.applied_to_summary boolean NOT NULL DEFAULT false` (Postgres-only, ALTER TABLE on the existing `sales` table from the Sales/POS phase) — mirrors `sales.applied_to_balance`/`payments.applied_to_balance` exactly. Each sale is already a natural one-shot event, so no separate marker table is needed; a sale that produced no balance_delta (fully paid) can still carry a summary_delta (every sale affects the day's totals, regardless of payment status).

**Why child tables instead of JSON columns:** matches the `sale_lines` precedent from the Sales/POS phase — a real table keeps referential integrity to `products`/`users` and avoids a JSON-blob-with-merge-semantics column, which this codebase has never used.

## 4. `do_commit_sale` extension

Same local transaction as before, with new steps added after the existing ledger write:

1. Local increment-or-insert of the day's `summaries` row (`sales_count += 1`, `revenue_cents += grand_total_cents`, `net_cents += (subtotal_cents - discount_total_cents)`, `cost_cents += sum(line.qty * line.unit_cost_cents)`, `profit_cents += net - cost`, `discount_cents += discount_total_cents`, `tax_cents += tax_cents`), keyed by today's `date_key` (SQLite `INSERT ... ON CONFLICT(date_key) DO UPDATE SET x = x + excluded.x` pattern).
2. Local increment-or-insert of the cashier's `summary_by_cashier` row for the day (`count += 1`, `revenue_cents += grand_total_cents`).
3. For each line, local increment-or-insert of that product's `summary_by_product` row for the day (`qty += line.qty`, `revenue_cents += line.qty * line.unit_price_cents`; `name` is set on insert, not updated on conflict — matches "product renamed later doesn't rewrite historical summary rows" being an acceptable, unremarkable choice, same as the real Firestore version which stores `name` once per doc-merge without ever correcting it retroactively either).
4. One outbox entry, `("summaries", "summary_delta")`, payload: `{ dateKey, salesCountDelta: 1, revenueCentsDelta, netCentsDelta, costCentsDelta, profitCentsDelta, discountCentsDelta, taxCentsDelta, cashierId, cashierCountDelta: 1, cashierRevenueCentsDelta, products: [{ productId, name, qtyDelta, revenueCentsDelta }, ...], saleId }` — enqueued last (after `ledger`/`upsert`), since nothing depends on the summary existing remotely.

## 5. Sync

**`push_summary_delta`:** the two-CTE idempotency pattern against `sales.applied_to_summary` (mirroring `push_balance_delta`/`push_stock_delta`'s hardened shape), then three `INSERT ... ON CONFLICT (date_key[, cashier_id|product_id]) DO UPDATE SET col = table.col + excluded.col` statements (one for `summaries`, one for `summary_by_cashier`, one per product line for `summary_by_product`), all inside one Postgres transaction (matching the Sales/POS phase's fix-pass precedent for `push_sale_upsert`'s multi-statement atomicity).

**`pull_summaries`:** unlike every other pull function so far, this one is **not** last-write-wins on a per-row `updated_at` — an aggregate row's current value IS the authoritative total, so pulling just means bringing a day's current `summaries`/`summary_by_cashier`/`summary_by_product` rows down verbatim (`INSERT ... ON CONFLICT DO UPDATE SET <all columns> = excluded.<all columns>`, an overwrite, not a per-field increment or a timestamp comparison — pulling is not itself an increment). Cursor: since `summaries` has no natural per-row timestamp (it's a mutable aggregate, not append-only), the cursor tracks `date_key` itself — pull every summary row whose `date_key >= ` the highest `date_key` seen so far, re-pulling today's row every sync (cheap: at most one row's fetch per pull, matching the `summaries/{YYMMDD}` doc-per-day cardinality the real Firestore version already assumed cheap for the same reason).

## 6. New read commands

**`get_daily_summaries(from_key, to_key)`:** range read, assembling each day's `summaries` row plus its `summary_by_cashier`/`summary_by_product` children into the nested-map `DailySummaryDoc` shape the real `mergeSummaries`/`reportMath.ts` already expects (`byCashier: Record<uid, {count, revenueCents}>`, `products: Record<productId, {name, qty, revenueCents}>`).

**`get_my_sales_total(cashier_id, date_from, date_to)`:** a **live** aggregate query (`COUNT(*)`, `SUM(grand_total_cents)`) directly against `sales`, filtered by `cashier_id` and `date` range — NOT summary-table-backed. Matches the real Firestore `salesRepo.getMySalesTotal`'s own design exactly: a cashier's own daily total was never routed through `summaries` even in the original app, since summary docs carry cost/profit (admin-only information) and a cashier's own sales are cheap to aggregate live regardless.

## 7. UI, routing

**Reused verbatim (zero modification):** `DashboardPage.tsx`, `StatCard.tsx`, `LowStockList.tsx`, `src/features/reports/reportMath.ts`'s `mergeSummaries` (confirmed pure — no Firestore import, takes/returns plain data).

**New Tauri repo files:** `src/data/repositories-tauri/summaries.ts` (`getRange`). Extend `src/data/repositories-tauri/sales.ts` with `getMySalesTotal`.

**New Vite alias:** `@/data/repositories/summaries` → `repositories-tauri/summaries.ts`.

**Router:** add `/dashboard` route + nav button in `TauriLayout.tsx`/`TauriApp.tsx`. Change the index route's redirect target from `/categories` to `/dashboard` — the real app's nav lists Dashboard at `/` (see `src/app/nav.ts`); Tauri's index currently redirects to `/categories` only because Dashboard didn't exist yet in prior phases.

## 8. Testing

- Rust: `do_commit_sale`'s new summary-increment steps get unit tests (single sale, multiple sales same day, sales across two different days producing two separate `summaries` rows, multi-line sales producing correct per-product deltas).
- A genuine red→green idempotency regression test for `push_summary_delta` (mirroring the Sales/POS phase's proven pattern for `push_balance_delta`), plus a two-device test proving two devices' same-day sales both land in the shared remote `summaries` row correctly regardless of push order.
- A `pull_summaries` round-trip test (mirroring the Sales/POS phase's `pull_sales` test, itself added after a review found the original plan never tested `pull_sales` at all — this phase writes that test from the start instead of discovering the gap after the fact).
- Frontend: extend `TauriApp.test.tsx` with a Dashboard navigation test; extend or add a mock for `@/data/repositories/summaries`.
- Final whole-plan review before closing out, same discipline as every completed phase.

## 9. Explicitly deferred

- The actual Reports UI (`ReportsPage.tsx`), any date-range picker, top-products/by-cashier breakdown rendering — the data model supports all of this from day one, but no UI is wired yet.
- A real Settings page (still hardcoded defaults, per the Sales/POS phase's own deferred item).
- Suppliers, Purchases.
- A sign-out control in the Tauri nav (flagged repeatedly, still unaddressed).
