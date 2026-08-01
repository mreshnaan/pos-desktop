# NovaPOS Tauri Desktop — Sales/POS Phase Design

## 1. Goal

Port the Sales/POS flow (cart → payment → committed sale) and the Invoices browse/detail view to the Tauri desktop app, reusing the real `src/features/pos/*` and `src/features/invoices/*` feature code unmodified, following the exact architecture established in Phase 1 (Categories), Phase 2a (Products), Phase 2b (Customers), and the Login/Router phase.

## 2. Scope

**In scope:** POS page (cart, product search, payment, commit), Invoices page (list/filter/search, detail dialog, receipt/PDF printing), per-device invoice numbering (`devices` table, ported properly for multi-device collision-safety), a Tauri `settingsRepo` stub returning hardcoded business/invoicing defaults (no Settings UI yet).

**Out of scope (deferred to later phases):** day-summary/reports aggregates (the real app's `summaries` collection — no Reports UI exists in Tauri yet, and this phase's `commitSale` will not write to it), a real editable Settings page, Suppliers, Purchases.

## 3. Data model

New tables, Postgres + SQLite, following the existing dual-migration pattern:

```sql
CREATE TABLE sales (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  invoice_no text NOT NULL,
  type text NOT NULL CHECK (type IN ('retail','wholesale')),
  customer_id uuid REFERENCES customers(id),
  customer_name text,
  invoice_discount_kind text CHECK (invoice_discount_kind IN ('percent','fixed')),
  invoice_discount_value double precision,
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct double precision,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  paid_cents integer NOT NULL,
  balance_cents integer NOT NULL,
  payment_method text NOT NULL CHECK (payment_method IN ('cash','card','credit')),
  status text NOT NULL CHECK (status IN ('paid','partial','credit')),
  cashier_id uuid NOT NULL REFERENCES users(id),
  date timestamptz NOT NULL,
  applied_to_balance boolean NOT NULL DEFAULT false  -- Postgres-only idempotency marker, mirrors payments.applied_to_balance
);

CREATE TABLE sale_lines (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  sale_id uuid NOT NULL REFERENCES sales(id),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL,
  unit_price_cents integer NOT NULL,
  unit_cost_cents integer NOT NULL,
  discount_kind text CHECK (discount_kind IN ('percent','fixed')),
  discount_value double precision
);

CREATE TABLE devices (
  code text PRIMARY KEY,      -- single uppercase letter, e.g. "A"
  claimed_at timestamptz NOT NULL DEFAULT now()
);
```

**Design decision — relational `sale_lines`, not a JSON column.** The Firestore doc embeds `lines` as an array; a real table instead matches how `stock_movements` is already its own table, keeps FK integrity to `products`, and avoids introducing this codebase's first JSON-blob column. Cost: `salesRepo.get`/`listPage` need a second query (or join) to reassemble `lines` per sale.

**Existing schema pieces that already anticipated this phase** (confirms it was designed for from Phase 2b): `ledger.kind` CHECK already permits `'sale'`; `stock_movements.kind` CHECK already permits `'sale'`; `payments.sale_id` already exists as a nullable uuid column. This phase adds `payments.sale_id`'s FK to `sales(id)` now that the table exists.

`payments.applied_to_balance`-style idempotency: `sales.applied_to_balance` (Postgres-only) serves the same purpose for the sale-triggered `balance_delta`.

## 4. `commitSale` transaction

One local SQLite transaction, mirroring every prior `do_xxx` command:

1. Insert `sales` row + N `sale_lines` rows.
2. For each line: insert a `stock_movements` row (`kind='sale'`, `qty_delta = -qty`, `ref_id = saleId`) and decrement `products.stock_qty`/`stock_value_cents` locally.
3. If `balance_cents > 0`: increment `customers.balance_cents` locally, insert one `ledger` row (`kind='sale'`, `ref_id = saleId`).
4. Enqueue outbox entries in this exact order (drain is ascending-id; later entries' idempotency markers depend on earlier rows already existing remotely — this ordering constraint is the exact bug class Phase 2b found and fixed for payments/balance_delta):
   - `("sales", "upsert")` — full row, `sale_lines` carried as a nested payload pushed as one unit
   - one `("products", "stock_delta")` per line — reuses Phase 2a's proven idempotent delta push verbatim, `refId = saleId`
   - if `balance_cents > 0`: `("customers", "balance_delta", {customerId, delta: balanceCents, saleId})` — reuses Phase 2b's idempotency-marker mechanism; `push_balance_delta`'s marking SQL is extended to also recognize a `sale_id`-keyed marker source (today it only knows `payments.applied_to_balance`)
   - `("ledger", "upsert")`

## 5. Sync

New: `push_sale_upsert` (excludes nothing sensitive — sales are not delta-mutated after creation, unlike balance/stock), `pull_sales` + `pull_sale_lines` (self-healing malformed-timestamp recovery pattern, matching every prior `pull_*`), `do_claim_device_code` (Postgres `INSERT ... ON CONFLICT DO NOTHING` over the alphabet, first unclaimed letter wins).

Reused unmodified: `push_stock_delta`, `push_ledger_upsert`. Extended: `push_balance_delta`'s idempotency-check SQL gains a second marker source (`sales.applied_to_balance` alongside `payments.applied_to_balance`).

**Device code caching**: the real `devicesRepo.getDeviceCode()` caches to `localStorage` after first claim, and `salesRepo.nextInvoiceNo()` reads `localStorage.getItem("novapos.deviceCode")` directly — neither goes through a repo call at invoice-number-generation time. The Tauri port keeps this: `do_claim_device_code` is called once, on login, from `auth-tauri/AuthProvider.tsx` (mirroring `src/auth/AuthProvider.tsx:42`'s `void devicesRepo.getDeviceCode()`), and its result is written to `localStorage` under the same key — `nextInvoiceNo()` itself needs zero changes.

## 6. UI, routing, settings

**Reused verbatim (zero modification):** `PosPage.tsx`, `PaymentDialog.tsx`, `CartTable.tsx`, `ProductSearch.tsx`, `TotalsPanel.tsx`, `cartStore.ts`, `InvoicesPage.tsx`, `InvoiceFiltersBar.tsx`, `InvoiceDetailDialog.tsx`, `invoiceColumns.tsx`, `src/domain/sale.ts`, `src/invoicing/*` (receipt HTML + `window.print()` via a hidden iframe — pure browser APIs, no Firebase dependency, works unmodified under WebView2).

**New Tauri repo files:** `src/data/repositories-tauri/sales.ts` (matches `salesRepo`'s interface: `commitSale`, `listPage`, `searchByInvoiceNo`, `get`), `src/data/repositories-tauri/devices.ts`, `src/data/repositories-tauri/settings.ts` (`watchBusiness`/`watchInvoicing` call back synchronously with `DEFAULT_BUSINESS`/`DEFAULT_INVOICING` and return a no-op unsubscribe — matches the real repo's own fallback when no settings doc has ever been written, since there's no Settings UI in Tauri yet to write one).

**New Vite aliases** (`vite.config.ts`, `isTauriTarget`-gated, same pattern as every prior alias): `@/data/repositories/sales`, `@/data/repositories/settings`.

**Router** (`src/app-tauri/TauriApp.tsx` / `TauriLayout.tsx`): add `/pos` and `/invoices` routes and nav buttons (5 total: Categories, Products, Customers, POS, Invoices).

**Seed data**: extend `seed.rs` — decide during planning whether to pre-claim device code `"A"` for the seeded environment or let it claim naturally on first login.

## 7. Testing

- Rust: `do_commit_sale` transaction unit tests; a genuine red→green idempotency regression test for the sale-triggered `balance_delta` (mirroring Phase 2b's `receive_payment_end_to_end_drain_actually_updates_the_remote_balance`); a two-device stock+balance drain test (mirroring `sync_tests::two_devices_receiving_payments_for_the_same_customer_both_land`).
- Frontend: RTL tests for `PosPage`/`InvoicesPage` rendered through the real Tauri router, extending `TauriApp.test.tsx`'s pattern (real components, mocked `invoke`/repos only where a Firebase-backed import can't otherwise be avoided under plain `vitest run`).
- Final whole-plan review before closing out, same discipline as every completed phase.

## 8. Explicitly deferred

- Day-summary/reports aggregates and any Reports UI.
- A real, editable Settings page (business/invoicing settings stay hardcoded defaults in Tauri).
- Suppliers, Purchases.
- A sign-out control in the Tauri nav (flagged as a gap by the login-router phase's final review, still unaddressed — out of scope for this phase too).

## 9. Known limitation (flagged by this phase's final review, not fixed)

`pull_sales`'s cursor is `sales.date` — a client-set timestamp from the originating device's local clock at commit time, not a server-side insertion timestamp (`sales` has no `created_at`/`updated_at` column). A device that sells offline for an extended period and then drains will insert rows whose `date` is already behind a peer's already-advanced cursor; that peer will never pull those invoices. Money and stock stay correct regardless (both travel as outbox-pushed deltas, not date-cursor pulls) — only the invoice rows themselves go missing on peers.

This is not a regression introduced by this phase: `pull_ledger` and `pull_stock_movements` (both pre-existing, from earlier phases) share the identical `date`-as-cursor design. Fixing it properly means adding a real server-side `pulled_at`/`synced_at timestamptz DEFAULT now()` column and retrofitting all three pull functions, which is a cross-cutting sync-architecture change bigger than this phase's scope — left as a known limitation for a future dedicated task rather than expanding this phase to cover it.
