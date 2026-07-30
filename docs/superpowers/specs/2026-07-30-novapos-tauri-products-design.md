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

## 4. Sync model — two kinds of writes, not one

This is the one genuinely new piece of architecture this plan introduces, beyond repeating Categories' pattern.

**Regular field edits** (name, sku, category, unit, prices, threshold, active) work exactly like Categories: a `do_update_product` command reads/writes the local row inside one transaction, enqueues a full-row `"upsert"` outbox entry, and `do_drain_and_push`/`do_pull_and_apply` treat it identically to a categories upsert (last-write-wins by `updated_at`, same self-healing malformed-timestamp handling Phase 1 already proved). **This payload never includes `stock_qty`** — regular edits must not be able to clobber the stock total.

**Stock quantity changes** get a separate op. `do_adjust_stock(pool, product_id, delta, reason)`:
- Writes `UPDATE products SET stock_qty = stock_qty + ? WHERE id = ?` locally, in the same transaction as an outbox insert carrying `{"op": "stock_delta", "productId": ..., "delta": N}` — a small payload, not a full row.
- `do_drain_and_push` gains a branch: for a `"stock_delta"` entry, it executes `UPDATE products SET stock_qty = stock_qty + $delta WHERE id = $1` directly against Postgres — a real atomic increment, not an upsert. This is commutative and order-independent: two devices each decrementing stock for their own concurrent sales both land correctly regardless of which push reaches Postgres first, with no lost updates.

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

`src/data/repositories-tauri/products.ts`, matching the existing Firestore-based `src/data/repositories/products.ts`'s public shape exactly (read that file at plan-writing time to confirm the precise method signatures — likely `watchAll`/`save`/`deactivate`/`adjustStock` or similar, mirroring the `categoriesRepo` pattern already proven, plus the one new stock-adjustment method). `src/features/products/*.tsx` (the existing, already-built feature UI) requires zero changes — the same proof CategoriesPage already established.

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
