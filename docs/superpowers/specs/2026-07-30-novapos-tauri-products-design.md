# NovaPOS Tauri Desktop — Phase 2a: Products — Design

**Status:** Approved for planning

**Builds on:** `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` (the Phase 1 architecture — Tauri + Rust + SQLite, direct-to-Postgres sync, no API server, local argon2+keychain auth). Every architectural decision in that spec applies unchanged here: no server, Rust holds both connection pools, the accepted no-enforcement-boundary trade-off (§2), the local-identity-check auth model (§5). This spec covers only what's new for Products.

## 1. Why Products, and why now

Phase 1 proved the whole architecture end-to-end on the simplest possible feature (Categories): one table, one kind of write (full-row upsert), one Rust command module, one matching TypeScript repository. Phase 2 extends that proven pattern to the rest of NovaPOS's feature areas, one at a time, in dependency order. Products is next because:

- It's the first real foreign-key relationship in this architecture (`products.category_id → categories.id`) — Categories alone never needed to prove that referential integrity carries through the sync path correctly.
- Every other remaining feature area (Sales/POS, Purchases, Reports) depends on Products existing first.
- It introduces exactly one new architectural wrinkle — commutative stock-quantity sync — that's worth proving in isolation before Sales/Purchases both need to rely on it.

## 2. Scope

Full Product CRUD (create/update/deactivate/list) plus stock quantity adjustment, synced end-to-end through the same direct-to-Postgres pattern Categories already proved. Out of scope for this plan: Sales/POS (which will call `adjust_stock` once it exists, in a later phase), Purchases (same), Suppliers, and any reporting/aggregation over product data.

## 3. Data model

Same symmetric shape on both databases, matching the existing (Firestore-era) `productSchema` in `src/data/schemas.ts` field-for-field, minus `nameLower` (a Firestore-specific search-index convenience with no equivalent need in a real relational database — SQL `LIKE`/`ILIKE` replaces it) and `currency` (already fixed to `"LKR"` everywhere in this codebase, not worth a column):

**Postgres (remote, shared):**
```sql
CREATE TABLE products (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  sku text NOT NULL UNIQUE,
  category_id uuid NOT NULL REFERENCES categories(id),
  unit text NOT NULL,
  cost_price_cents integer NOT NULL,
  retail_price_cents integer NOT NULL,
  wholesale_price_cents integer NOT NULL,
  stock_qty integer NOT NULL DEFAULT 0,
  low_stock_threshold integer NOT NULL DEFAULT 0,
  stock_value_cents integer GENERATED ALWAYS AS (stock_qty * cost_price_cents) STORED,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);
```

**SQLite (local, per-device):**
```sql
CREATE TABLE products (
  id text PRIMARY KEY,
  name text NOT NULL,
  sku text NOT NULL,
  category_id text NOT NULL,
  unit text NOT NULL,
  cost_price_cents integer NOT NULL,
  retail_price_cents integer NOT NULL,
  wholesale_price_cents integer NOT NULL,
  stock_qty integer NOT NULL DEFAULT 0,
  low_stock_threshold integer NOT NULL DEFAULT 0,
  stock_value_cents integer GENERATED ALWAYS AS (stock_qty * cost_price_cents) STORED,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);
```

`stock_value_cents` is a generated column in both databases — never written directly, never carried in any outbox payload, always derivable and always consistent. This closes off an entire class of bug the original Firestore build had to catch through careful manual review at every increment site (see the original project's Task 7/20 history).

No local `created_at` (SQLite mirrors what Categories already established — only `updated_at` matters for sync).

**Correction found while checking the real feature code before writing the implementation plan:** the existing `productsRepo.adjustStock(id, qtyDelta, note, by)` also writes a `stockMovements` audit-trail record on every call (`src/data/repositories/products.ts`) — the `note`/`by` parameters exist *only* because of that audit trail, so omitting it would mean either silently dropping data the original design considered worth keeping, or breaking the "zero feature-code changes" promise by changing `adjustStock`'s signature. This plan therefore also includes a minimal `stock_movements` table, matching the existing `stockMovementSchema` (`src/data/schemas.ts`):

**Postgres:**
```sql
CREATE TABLE stock_movements (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  product_id uuid NOT NULL REFERENCES products(id),
  kind text NOT NULL CHECK (kind IN ('sale', 'purchase', 'adjustment')),
  qty_delta integer NOT NULL,
  ref_id uuid,
  note text,
  date timestamptz NOT NULL,
  by uuid NOT NULL REFERENCES users(id)
);
```

**SQLite:**
```sql
CREATE TABLE stock_movements (
  id text PRIMARY KEY,
  product_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('sale', 'purchase', 'adjustment')),
  qty_delta integer NOT NULL,
  ref_id text,
  note text,
  date text NOT NULL,
  by text NOT NULL
);
```

This phase only ever writes `kind = 'adjustment'` rows (via `adjust_stock`) — `'sale'`/`'purchase'` kinds are written by later phases (Sales/POS, Purchases) once those exist, and the enum already accommodates them so this table's shape doesn't need to change again. Movements sync as simple `"upsert"` outbox entries (append-only in practice — nothing ever updates an existing movement row) using the same mechanism as everything else; nothing in the current feature UI reads them back yet (confirmed by grep — no `stockMovements` references anywhere under `src/features/`), so this phase does not need a `list_stock_movements` command, only the write path `adjust_stock` already needs.

## 4. Sync model — two kinds of writes, not one

This is the one genuinely new piece of architecture this plan introduces, beyond repeating Categories' pattern.

**Regular field edits** (name, sku, category, unit, prices, threshold, active) work exactly like Categories: a `do_update_product` command reads/writes the local row inside one transaction, enqueues a full-row `"upsert"` outbox entry, and `do_drain_and_push`/`do_pull_and_apply` treat it identically to a categories upsert (last-write-wins by `updated_at`, same self-healing malformed-timestamp handling Phase 1 already proved). **This payload never includes `stock_qty`** — regular edits must not be able to clobber the stock total.

**Stock quantity changes** get a separate op. `do_adjust_stock(pool, product_id, qty_delta, note, by)`:
- In one local transaction: `UPDATE products SET stock_qty = stock_qty + ? WHERE id = ?`, inserts a `stock_movements` row (`kind = 'adjustment'`), and enqueues an outbox entry carrying `{"op": "stock_delta", "productId": ..., "delta": N}` — a small payload, not a full row.
- `do_drain_and_push` gains a branch: for a `"stock_delta"` entry, it executes `UPDATE products SET stock_qty = stock_qty + $delta WHERE id = $1` directly against Postgres — a real atomic increment, not an upsert. This is commutative and order-independent: two devices each decrementing stock for their own concurrent sales both land correctly regardless of which push reaches Postgres first, with no lost updates. The corresponding `stock_movements` row pushes separately as an ordinary `"upsert"` entry (its own table, own id — no interaction with the delta logic).

**Why pull doesn't need special-casing for stock_qty:** `do_pull_and_apply` applies ordinary last-write-wins to the *entire* row, including `stock_qty`, exactly like Categories. This is safe — not despite the delta-based push model, but *because* of it: since every push is a relative delta (never an absolute snapshot), a device's local `stock_qty` column can be momentarily stale between syncs (not yet reflecting another device's very latest sale), but this never causes a lost update — the device's own next stock adjustment still computes as "current local value + delta" and pushes that delta, and Postgres's running total (the sum of every delta ever pushed, from any device) is always correct regardless of when any individual device happened to last pull. The only visible effect of staleness is a momentarily out-of-date on-screen stock count, which resolves on the next successful pull — an accepted, ordinary characteristic of eventual consistency, not a correctness bug.

## 5. Rust module layout

```
src-tauri/src/
  models.rs                    # add Product struct
  commands/
    products.rs                # do_list_products, do_create_product, do_update_product,
                                # do_deactivate_product, do_adjust_stock + thin command wrappers
    sync.rs                    # extend do_drain_and_push with a "stock_delta" branch;
                                # extend do_pull_and_apply to also sync the products table
  migrations/
    sqlite/0002_products.sql
    postgres/0002_products.sql
```

Every function follows the same `do_xxx`/`#[tauri::command]` thin-wrapper split established in Task 6, returns `Result<T, String>`, and propagates errors — no exceptions to the pattern.

## 6. TypeScript layer

`src/data/repositories-tauri/products.ts` must match the existing Firestore-based `src/data/repositories/products.ts`'s real public shape exactly — checked directly against that file (not assumed) before writing this spec. This is a meaningfully richer interface than Categories' simple `watchAll`/`save`/`deactivate`, since `ProductsPage.tsx`/`ProductFormDialog.tsx`/`StockAdjustDialog.tsx` all call it:

- `listPage(filters: ProductFilters, after?: Cursor, pageSize = 25): Promise<Page<ProductDoc>>` — paginated, not a live-watch subscription. `ProductFilters` is `{ categoryId?: string; maxStock?: number }`. This is the first place this architecture needs real pagination — the Postgres/SQLite equivalent is keyset pagination (`WHERE (name, id) > (last_name, last_id) ORDER BY name, id LIMIT n`, matching `Cursor`'s existing shape in `src/data/repositories/helpers.ts`) rather than Firestore's own cursor mechanism, but the exported `Cursor`/`Page<T>` types must stay whatever this repo already exports so `ProductsPage.tsx` needs zero changes.
- `searchByName(prefix: string, max = 10): Promise<WithId<ProductDoc>[]>` — SQL `LIKE 'prefix%'` (case-insensitive) replaces Firestore's `nameLower` prefix-search convenience; no `nameLower` column needed in the new schema.
- `getBySku(sku: string): Promise<WithId<ProductDoc> | null>`
- `get(id: string): Promise<WithId<ProductDoc> | null>`
- `save(id: string | null, data: ProductDoc): Promise<string>` — must still exclude `stock_qty`/`stock_value_cents` from what it writes on an edit, exactly like the Firestore version's explicit comment says, though this is now enforced more strongly: `stock_value_cents` is a generated column (the database itself rejects a direct write), and `stock_qty` simply isn't a column this method's `UPDATE`/`INSERT` statement ever touches.
- `deactivate(id: string): Promise<void>`
- `adjustStock(id: string, qtyDelta: number, note: string, by: string): Promise<void>` — see §4.
- `getTotalStockValue(): Promise<number>` — `SELECT SUM(stock_value_cents) FROM products WHERE active`, a single aggregate query against the LOCAL SQLite database (this repo has no reason to query Postgres directly for a read — the local copy is kept current by the same sync loop that keeps everything else current).

`src/features/products/*.tsx` (the existing, already-built feature UI) requires zero changes — the same proof `CategoriesPage.tsx` already established.

**One more real wrinkle, found by checking `src/data/useInfiniteList.ts` before writing the plan:** `ProductsPage.tsx` calls `productsRepo.listPage` through the shared `useInfiniteList<T>(key, fetcher)` hook, whose `fetcher` parameter is typed exactly `(after?: Cursor) => Promise<Page<T>>` — and `Cursor`/`Page<T>` (`src/data/repositories/helpers.ts`) are currently defined in terms of Firestore's own `QueryDocumentSnapshot`. Since `useInfiniteList.ts` is shared, non-feature infrastructure (not something the "zero changes to feature code" promise is about — that promise concerns `ProductsPage.tsx`/`ProductFormDialog.tsx`/`StockAdjustDialog.tsx` themselves, none of which import `Cursor`/`Page` by name), this plan widens `Cursor`'s definition in `helpers.ts` from `QueryDocumentSnapshot | null | undefined` to a Firestore-agnostic `unknown | null | undefined` (or a similarly permissive type) so a SQL-based keyset-pagination cursor (e.g., an opaque encoded string) satisfies the same contract without needing a fake Firestore object. This is a small, backward-compatible widening — the Firestore-based repos keep working unchanged (a `QueryDocumentSnapshot` is still assignable to `unknown`), and `useInfiniteList.ts` itself needs no logic changes, only its type import to loosen.

## 7. Testing strategy

Same TDD discipline as every Phase 1 task: `cargo test` for each Rust command (in-memory/file-backed SQLite for local-only tests, the dedicated `novapos` Postgres database for sync-correctness tests), Vitest for the TypeScript repository with `invoke()` mocked. One new test category beyond what Categories needed: **concurrent-stock-delta correctness** — simulate two devices each pushing a stock delta for the same product (e.g., -3 and -5 from two separate local outboxes) and assert the remote total reflects both (10 → 2), regardless of push order. This is the direct proof that the delta-based design actually delivers the safety property §4 claims, not just an assertion that the code compiles.

Given Phase 1's final review found genuine bugs specifically in cross-task sync interactions that individual task tests missed (the deactivate-payload and timestamp-format bugs), this plan's task breakdown should include an explicit "prove stock sync survives a two-device scenario" step before considering Products done — not defer that proof to a future whole-branch review the way Phase 1 effectively did.

## 8. Out of scope for this plan

- Sales/POS, Purchases, Suppliers, Reports, Invoices, Settings — later phases.
- Barcode scanning UI (the existing feature UI's concern, unrelated to this sync-layer plan).
- Low-stock alerting/notifications (the `low_stock_threshold` column exists and syncs; acting on it is a future feature, not part of this data-layer plan).

## 9. Self-review

- **Placeholder scan:** no TBDs; every section states concrete schema/column/command names.
- **Internal consistency:** §4's claim that pull-side last-write-wins is safe for `stock_qty` is justified by the delta-only push design, not asserted independently — the two halves of the argument depend on each other and are stated together, not as separate unconnected claims.
- **Scope check:** single subsystem (Products), matching Phase 1's "prove it on one feature area" discipline — not bundled with Sales/Purchases despite those being the natural next consumers of `adjust_stock`.
- **Ambiguity check:** "regular upsert entries never carry stock_qty" is stated explicitly as a hard rule (not a suggestion), since violating it would silently reintroduce exactly the class of bug §4 exists to prevent.
