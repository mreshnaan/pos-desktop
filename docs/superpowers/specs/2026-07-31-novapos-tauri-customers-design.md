# NovaPOS Tauri Desktop — Phase 2b: Customers — Design

**Status:** Approved for planning

**Builds on:** `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` (Phase 1 architecture) and `docs/superpowers/specs/2026-07-30-novapos-tauri-products-design.md` (Phase 2a — the delta-based-mutation-plus-audit-trail pattern this phase reuses directly, including the idempotency hardening that pattern received during Phase 2a's final review). Every architectural decision in those specs applies unchanged here. This spec covers only what's new for Customers.

## 1. Why Customers, and why now

Phase 2a proved the delta-based-mutation pattern (a value mutated by multiple independent writers across devices, synced via a commutative Postgres increment plus an append-only audit trail, hardened with a re-delivery idempotency marker) on `stock_qty`. Customers is next, not Sales/POS, because:

- The real Firestore-based `salesRepo.commitSale` hard-requires an existing customer for every sale (`if (!input.customer) throw new Error("A customer is required for every sale")`) and writes customer-balance/ledger updates in the same logical transaction as the sale itself. Building Sales/POS before Customers exists would mean building it against a throwaway stub.
- `customers.balanceCents` has the exact same shape as `products.stock_qty`: a running total mutated by more than one independent writer (payments now, sales later) that must never let two devices' concurrent writes clobber each other. Proving this pattern generalizes to a second value — using the exact mechanism Phase 2a's final review hardened, not a fresh design — is valuable before Sales/POS becomes the third and most complex writer to `balanceCents`.
- Every other remaining feature area that touches customers (Sales/POS, Reports' dues/statement views) depends on Customers existing first.

## 2. Scope

Full Customer model in one plan: CRUD (create/update/deactivate/list/search), the dues aggregate, `balanceCents` tracking, `paymentsRepo.receive()` (record a payment, decrement the balance, write a ledger entry), and the `ledger` audit table (read via `StatementTab.tsx`). Out of scope: Sales/POS itself (a later phase; this plan only needs `ledger`'s schema to already accommodate the `kind: "sale"` rows that phase will eventually write — it will not write any).

## 3. Data model

**Postgres (remote, shared):**
```sql
CREATE TABLE customers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  phone text NOT NULL,
  email text,
  address text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  balance_cents integer NOT NULL DEFAULT 0,
  notes text,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE payments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  customer_id uuid NOT NULL REFERENCES customers(id),
  sale_id uuid,
  amount_cents integer NOT NULL CHECK (amount_cents > 0),
  method text NOT NULL CHECK (method IN ('cash', 'card')),
  date timestamptz NOT NULL,
  received_by uuid NOT NULL REFERENCES users(id),
  applied_to_balance boolean NOT NULL DEFAULT false
);

CREATE TABLE ledger (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  customer_id uuid NOT NULL REFERENCES customers(id),
  kind text NOT NULL CHECK (kind IN ('sale', 'payment')),
  ref_id uuid NOT NULL,
  label text NOT NULL,
  amount_cents integer NOT NULL,
  date timestamptz NOT NULL
);
```

**SQLite (local, per-device):**
```sql
CREATE TABLE customers (
  id text PRIMARY KEY,
  name text NOT NULL,
  phone text NOT NULL,
  email text,
  address text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  balance_cents integer NOT NULL DEFAULT 0,
  notes text,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE payments (
  id text PRIMARY KEY,
  customer_id text NOT NULL,
  sale_id text,
  amount_cents integer NOT NULL,
  method text NOT NULL CHECK (method IN ('cash', 'card')),
  date text NOT NULL,
  received_by text NOT NULL
);

CREATE TABLE ledger (
  id text PRIMARY KEY,
  customer_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('sale', 'payment')),
  ref_id text NOT NULL,
  label text NOT NULL,
  amount_cents integer NOT NULL,
  date text NOT NULL
);
```

Notes on deliberate deviations from the Firestore schema, each checked against real code first:

- No `nameLower` column — SQL `LIKE ... COLLATE NOCASE` replaces Firestore's prefix-search convenience, exactly as Products already established. `customersRepo.searchByName` lowercases its own `prefix` argument before calling Firestore; the Tauri version does not need an equivalent, since SQLite's `COLLATE NOCASE` handles case-insensitivity directly.
- `applied_to_balance` on `payments` (Postgres only, no SQLite equivalent) exists from the start, not added as a follow-up fix — it is the exact idempotency marker Phase 2a's final review added to `stock_movements.applied_to_stock` after finding a real crash-mid-sync double-apply bug. Building it in from day one avoids repeating that finding-and-fixing cycle on a second table.
- `payments.sale_id`/`ledger.ref_id` referencing a not-yet-existing `sales` table: left as a bare `uuid`/`text` with no `REFERENCES` constraint (Postgres) since `sales` doesn't exist yet in this schema. This mirrors how `stock_movements.ref_id` was already left unconstrained in Phase 2a for the same reason (no `sales` table existed then either) — confirmed by reading `migrations/postgres/0002_products.sql` directly.
- `ledger.amount_cents` has no `CHECK` sign constraint — the Firestore schema comment states "+charge / -payment" as a convention, not an enforced invariant, and payment-kind rows are always negative while a future sale-kind row would always be positive; enforcing this in SQL would require a `CHECK` referencing `kind`, which is more machinery than the existing Firestore version has. Not adding it now, matching the source of truth exactly.
- Postgres `payments.received_by`/`ledger` has no local-SQLite equivalent FK constraint, matching the exact same reasoning already established for `stock_movements.by` in Phase 2a (local SQLite has no `users` table at all — only Postgres enforces that FK).

## 4. Sync model — reusing the Phase 2a pattern exactly, not reinventing it

**Regular customer field edits** (name, phone, email, address, type, notes, active) work exactly like a product edit: `do_update_customer` enqueues a full-row `"upsert"` outbox entry, never carrying `balance_cents` — the same hard rule Phase 2a established for `stock_qty`, for the identical reason (a regular edit must never be able to clobber a value multiple independent writers depend on).

**`do_receive_payment(pool, customer_id, amount_cents, method, received_by)`** — one local transaction, structurally identical to `do_adjust_stock`:
- `UPDATE customers SET balance_cents = balance_cents - ? WHERE id = ?`
- Inserts a `payments` row.
- Inserts a `ledger` row (`kind = 'payment'`, `amount_cents = -amount_cents`, `ref_id` = the new payment's id, `label = "Payment ({method})"`).
- Enqueues an outbox `("ledger", "upsert", ...)` entry for the ledger row (a normal full-row upsert — the ledger is append-only, so this is idempotent by construction via `ON CONFLICT (id) DO NOTHING` on the push side, matching `push_stock_movement_upsert`).
- Enqueues a `("customers", "balance_delta", {customerId, delta: -amount_cents, paymentId})` entry — `paymentId` is the idempotency marker, playing the exact role `movementId` plays for `push_stock_delta`.

**Push side** (`do_drain_and_push` gains three branches): `("customers", "upsert")` and `("ledger", "upsert")` are structurally identical to their Products-phase counterparts. `("customers", "balance_delta")` reuses Phase 2a's hardened two-CTE pattern directly:
```sql
WITH marked AS (
  UPDATE payments SET applied_to_balance = true
  WHERE id = $1::uuid AND applied_to_balance = false
  RETURNING 1
), updated AS (
  UPDATE customers SET balance_cents = balance_cents + $2, updated_at = now()
  WHERE id = $3::uuid AND EXISTS (SELECT 1 FROM marked)
  RETURNING 1
)
SELECT (SELECT COUNT(*) FROM marked)::bigint, (SELECT COUNT(*) FROM updated)::bigint
```
counted in Rust exactly like `push_stock_delta`'s current implementation: `marked=0` is a safe re-delivery no-op, `marked=1 AND updated=0` is a loud `Err` (never a silent loss), `marked=1 AND updated=1` is the normal case. A legacy-payload fallback (missing `paymentId`) is deliberately **not** needed here, unlike `push_stock_delta`'s — there is no pre-idempotency-fix version of this code to be backward-compatible with, since `applied_to_balance`/`paymentId` ship from this phase's first commit, not retrofitted after a bug was found in production use.

**Pull side**: `pull_customers` mirrors `pull_products` exactly (cursor + self-healing malformed-timestamp recovery on both the stored cursor and any malformed local row, last-write-wins per row, `balance_cents` included in the pulled row so a pull can catch a device up to the authoritative total — safe for the same reason it's safe for `stock_qty`: every push is a relative delta, never an absolute snapshot). `pull_ledger` mirrors `pull_stock_movements` (insert-if-absent via `ON CONFLICT (id) DO NOTHING`, `date` as the cursor field, no last-write-wins needed since ledger rows are immutable once written). `payments` itself does not need its own pull table — no feature UI reads `payments` directly; `StatementTab.tsx` reads exclusively through `ledger`, confirmed by reading that file.

## 5. Rust module layout

```
src-tauri/src/
  models.rs                    # add Customer, Payment(?), LedgerEntry structs as needed
  commands/
    customers.rs                # do_list_customers, do_search_by_name, do_list_with_dues,
                                 # do_get_total_dues, do_create_customer, do_update_customer,
                                 # do_deactivate_customer, do_receive_payment + thin wrappers
    sync.rs                     # extend do_drain_and_push with "customers"/"ledger" branches
                                 # (upsert + balance_delta); extend do_pull_and_apply with
                                 # pull_customers/pull_ledger
  migrations/
    sqlite/000X_customers.sql
    postgres/000X_customers.sql
```

Every function follows the established `do_xxx`/`#[tauri::command]` split, `Result<T, String>`, no panics on a normal error path.

## 6. TypeScript layer

Three new files, each matching a real, unmodified Firestore-based repository's exact public shape (checked directly against `src/data/repositories/customers.ts`, `payments.ts`, `ledger.ts` before writing this spec, not assumed):

- `src/data/repositories-tauri/customers.ts`: `listPage(filters: CustomerFilters, after?: Cursor, pageSize = 25)`, `searchByName(prefix, max = 10)`, `listWithDues(max = 100)`, `getTotalDues(): Promise<number>`, `save(id: string | null, data: CustomerDoc): Promise<string>` (excludes `balanceCents` from what it writes, exactly like `productsRepo.save` excludes `stockQty`), `deactivate(id: string): Promise<void>`.
- `src/data/repositories-tauri/payments.ts`: `receive(input: { customerId, amountCents, method, by, saleId? }): Promise<void>`.
- `src/data/repositories-tauri/ledger.ts`: `listForCustomer(customerId: string, after?: Cursor, pageSize = 25): Promise<Page<LedgerDoc>>`.

`src/features/customers/*.tsx` (`CustomersPage`, `CustomerFormDialog`, `CustomerDetailDialog`, `CustomerFiltersBar`, `ReceivePaymentDialog`, `StatementTab`, `customerColumns`) require zero changes — the same proof already established twice (Categories, Products).

No further `Cursor`/`Page<T>` type work is needed — Phase 2a's widening of those types in `src/data/repositories/helpers.ts` already made them Firestore-agnostic; this phase's `listPage`/`listForCustomer` reuse that same widened contract directly.

## 7. Testing strategy

Same TDD discipline as Phase 2a. One test category beyond ordinary CRUD coverage, directly analogous to Phase 2a's two-device stock-delta test: **concurrent-payment correctness** — simulate two devices each recording a payment against the same customer from independent local outboxes, push in reverse-of-creation order, assert the remote balance reflects both payments regardless of push order. Also include a direct **re-delivery idempotency test** for `balance_delta` from day one (mirroring `push_stock_delta_is_idempotent_under_outbox_redelivery`), rather than waiting for a final-review pass to find the gap the way Phase 2a's first attempt did — the mechanism is known-good, so its test should ship with the first implementation, not be added after a review finds it missing.

## 8. Out of scope for this plan

- Sales/POS — a later phase. This plan's `ledger` schema already accommodates the `kind: "sale"` rows that phase will write; nothing here writes them.
- Reports/aggregation over customer or ledger data beyond the single `getTotalDues()` aggregate `customersRepo` already needs.
- Any change to `payments.method`/`ledger.kind`'s enum values beyond what the real Firestore schema already defines.

## 9. Self-review

- **Placeholder scan:** no TBDs; every table/column/command name is concrete.
- **Internal consistency:** §4's `balance_delta` idempotency mechanism is stated as a direct reuse of Phase 2a's `push_stock_delta` design (not an independent invention), and the data model in §3 declares `applied_to_balance` from the start specifically because §4 depends on it existing — the two sections are written to agree with each other, not asserted separately.
- **Scope check:** single subsystem (Customers), matching the established "prove it, then move to the next dependency" discipline — not bundled with Sales/POS despite being its most direct prerequisite.
- **Ambiguity check:** "regular upsert entries never carry `balance_cents`" is stated as a hard rule for the same reason it was for `stock_qty` — stated explicitly rather than left implicit, since Phase 2a's final review found exactly this class of omission was the easiest place for a real bug to hide.
