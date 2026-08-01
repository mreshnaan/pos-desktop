# NovaPOS Tauri Desktop — Suppliers + Purchases Phase Design

## 1. Goal

Port Suppliers CRUD and the Purchases stock-in flow to the Tauri desktop app, reusing the real `src/features/suppliers/*` and `src/features/purchases/*` feature code unmodified. Along the way, fix a previously-flagged, long-standing gap in the shared (non-Tauri-specific) code: `PurchaseDoc` has no denormalized `supplierName`, so the Purchases table has always shown a raw supplier UUID instead of a name.

## 2. Scope

**In scope:** a scoped fix to the shared `purchaseSchema`/`purchasesRepo.record`/`PurchaseFormDialog.tsx`/`purchaseColumns.tsx` to denormalize `supplierName` (tested against the real Firebase/Firestore path first); Suppliers CRUD in Tauri; the Purchases stock-in flow in Tauri, including the weighted-average-cost update.

**Out of scope:** any change to how weighted-average cost is computed (matches the real app's already-accepted client-computed-then-overwrite race, not a server-side recomputation); a supplier detail/statement view (no such page exists in the real app either); any change to `stock_movements`'s existing `kind='purchase'` handling (already exists, reused as-is).

## 3. Firebase-side fix (deliberate, scoped exception to "zero changes to feature files")

`purchaseSchema` (`src/data/schemas.ts`) gains `supplierName: z.string().optional()`, mirroring `saleSchema.customerName` exactly. `src/data/repositories/purchases.ts`'s `record()` accepts and stores it. `src/features/purchases/PurchaseFormDialog.tsx` passes `supplierName: supplier?.name` alongside the existing `supplierId: supplier?.id`. `src/features/purchases/purchaseColumns.tsx` renders `row.original.supplierName ?? "Walk-in"` instead of the raw UUID.

This is done and verified against the real Firebase/Firestore path as its own first task, before any Tauri-side work begins — the Tauri port then matches this corrected contract from day one, needing no follow-up schema change later.

## 4. Data model

New tables, Postgres + SQLite, dual-migration pattern:

```sql
CREATE TABLE suppliers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  phone text,
  address text,
  active boolean NOT NULL DEFAULT true,
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE purchases (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  supplier_id uuid REFERENCES suppliers(id),
  supplier_name text,
  total_cents integer NOT NULL,
  date timestamptz NOT NULL,
  created_by uuid NOT NULL REFERENCES users(id)
);

CREATE TABLE purchase_lines (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  purchase_id uuid NOT NULL REFERENCES purchases(id),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL,
  unit_cost_cents integer NOT NULL
);
```

No idempotency-marker column needed anywhere new (see §5 — nothing here is a delta-applied-once concern).

## 5. `do_record_purchase` — the weighted-average-cost decision

**Decision (explicit user call, not the more rigorous alternative):** weighted-average cost matches the real Firestore app's already-accepted race — computed client-side (device-side, in Rust), then pushed as an ordinary full-row product field, not a server-recomputed commutative delta. The alternative (server computes the weighted average from Postgres's own current `stock_qty`/`cost_price_cents` at push time, making the final result order-independent across offline devices) was considered and explicitly declined in favor of matching the existing, accepted architecture exactly. This means: under real offline multi-device use with significant time drift between two devices' purchases of the same product, the LAST-PUSHED purchase's weighted-average computation wins, potentially not reflecting the other device's purchase in its cost calculation (though that purchase's stock quantity still lands correctly, via the separate commutative `stock_delta` path). This is a known, accepted limitation carried over from the source app, not a regression introduced by this port.

Consequence: **no new outbox op types are needed.** The cost update travels as an ordinary full-row `("products", "upsert")` — the exact same path a regular product edit already uses. The stock quantity increase travels through the already-proven `("products", "stock_delta")` commutative path (reused verbatim from the Products/Sales-POS phases).

One local transaction: preflight-check the supplier (if given) and every line's product exist (fail loudly before any write, matching every other write command in this codebase); for each line, read the product's current `stock_qty`/`cost_price_cents` (from the preflight fetch), compute `weightedAverageCost` — a direct Rust port of the pure `src/domain/costing.ts` function, same formula, no domain-logic drift — then:
- Insert `purchases` + `purchase_lines` rows, enqueue `("purchases", "upsert")`.
- Per line: `UPDATE products SET stock_qty = stock_qty + qty, cost_price_cents = new_cost`; insert a `stock_movements` row (`kind='purchase'`, `qty_delta = +qty`, `ref_id = purchaseId`); enqueue `("stock_movements", "upsert")` then `("products", "stock_delta")` (qty only, mirroring `do_adjust_stock`/`do_commit_sale`'s per-line pattern exactly, movement-before-delta for `push_stock_delta`'s idempotency marker); enqueue a full-row `("products", "upsert")` carrying the new `cost_price_cents` alongside every other current field (never a partial payload, per the established "a partial products upsert can silently wipe other fields remotely" rule from Phase 1).

`stock_value_cents` needs no explicit handling — it's a generated/computed column on both `products` schemas (Postgres `GENERATED ALWAYS AS`, SQLite same), recomputed automatically from `stock_qty * cost_price_cents` whenever either changes.

## 6. Sync

`push_purchase_upsert`/`pull_purchases` mirror `push_sale_upsert`/`pull_sales` exactly (transactional multi-row push — the `purchases` row plus its `purchase_lines`, in one Postgres transaction; append-only pull, no idempotency marker needed since purchases are never re-applied/re-incremented once written — they're a pure record of what happened, unlike sales which trigger `balance_delta`/`summary_delta`). `push_supplier_upsert`/`pull_suppliers` mirror `push_customer_upsert`/`pull_customers` (minus the balance-delta complexity — suppliers have no analog to `balance_cents`).

Stock delta and product upsert reuse existing, already-hardened push functions completely unchanged — no modification to `push_stock_delta` or `push_product_upsert` at all.

## 7. New read commands / Rust surface

`do_list_suppliers`/`do_search_suppliers_by_name`/`do_create_supplier`/`do_update_supplier`/`do_deactivate_supplier` (mirror the customers CRUD command shapes, minus anything balance-related). `do_list_purchases` (filterable by `supplier_id`/date range, mirroring `do_list_sales`'s keyset pagination), `do_record_purchase` (the transactional write described in §5).

## 8. UI, routing

**Reused verbatim (zero modification, beyond the §3 fix already landed and tested):** `SuppliersPage.tsx`, `SupplierFormDialog.tsx`, `supplierColumns.tsx`, `PurchasesPage.tsx`, `PurchaseFormDialog.tsx` (already has the dialog-reset-on-reopen fix from this project's earlier systemic bug sweep), `PurchaseLinesEditor.tsx`, `PurchaseFiltersBar.tsx`, `src/domain/costing.ts`.

**New Tauri repo files:** `src/data/repositories-tauri/suppliers.ts`, `src/data/repositories-tauri/purchases.ts`.

**New Vite aliases:** `@/data/repositories/suppliers`, `@/data/repositories/purchases`.

**Router:** add `/suppliers` and `/purchases` routes + nav buttons in `TauriLayout.tsx`/`TauriApp.tsx`.

## 9. Testing

Same discipline as every completed phase: Rust unit tests for `do_record_purchase`'s transaction (including a multi-line purchase, a purchase for a brand-new product with zero prior stock — `weightedAverageCost`'s own `oldQty <= 0` branch returns the new cost directly, matching the domain function's documented behavior — and rejection tests for an unknown supplier/product); a genuine round-trip test proving `push_purchase_upsert`/`pull_purchases` bring a remote-only purchase and its lines down to a second device (mirroring the exact test class that caught a real `::uuid`-cast bug in the Sales/POS phase — written from the start this time, not discovered after the fact); frontend RTL tests extending `TauriApp.test.tsx` for the two new routes. Final whole-plan review before closing out.

## 10. Explicitly deferred

- Server-side weighted-average-cost recomputation (the more rigorous alternative considered and declined in §5).
- A supplier detail/statement view.
- A real Settings page, Reports UI wiring (data model already exists from the Dashboard phase, no UI yet).
- A sign-out control in the Tauri nav (flagged repeatedly across phases, still unaddressed).
