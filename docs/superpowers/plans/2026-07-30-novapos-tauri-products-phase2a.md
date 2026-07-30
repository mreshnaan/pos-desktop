# NovaPOS Tauri Desktop — Phase 2a (Products) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Extend the proven Categories architecture (Tauri + Rust + SQLite, direct-to-Postgres sync, no API server) to Products — the first real foreign-key relationship in this system, and the first feature needing two different sync semantics in one table (regular last-write-wins fields vs. commutative delta-based stock quantity).

**Architecture:** See `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` (Phase 1 architecture) and `docs/superpowers/specs/2026-07-30-novapos-tauri-products-design.md` (this phase's design) — read both before starting any task. Summary: `src/features/products/*.tsx` (existing, unmodified) calls `productsRepo`/`categoriesRepo` via `invoke()`; Rust owns both connection pools and talks to both databases directly.

**Tech Stack:** Same as Phase 1 (Tauri 2, Rust/sqlx/chrono/argon2/keyring, `@tauri-apps/api`, Vitest, `cargo test`) — no new dependencies.

## Global Constraints

- **Everything from Phase 1's plan still applies**: no magic strings/numbers outside named constants; config read once via `config.rs`; every command function returns `Result<T, String>` and propagates errors, never panics; every local write is one `sqlx::Transaction` covering the table write, any audit-trail insert, and the outbox insert together; sync is direct-to-Postgres from Rust, no HTTP anywhere; no Docker anywhere in this project (Postgres is this machine's own native install); client-side TypeScript classes must not use constructor-parameter-property shorthand (`tsconfig.app.json`'s `erasableSyntaxOnly: true`); the project's authoritative type-check is `npx tsc -b --noEmit`, never bare `npx tsc --noEmit`.
- **`stock_qty` and `stock_value_cents` are never part of a regular `"upsert"` outbox payload.** Only `adjust_stock`'s dedicated `"stock_delta"` op may change `stock_qty`; `stock_value_cents` is a generated column in both databases and is never written directly by anything.
- **Every feature-facing client repository keeps the exact public method signatures the Firestore-based version already has** — this plan's `productsRepo` must match `src/data/repositories/products.ts` field-for-field in method names, parameter types, and return types. `src/features/products/*.tsx` must end this plan byte-for-byte unmodified — verify with `git diff` before every commit that touches anything under `src/data/`.
- **Validation is Zod-first and shared.** Reuse `src/data/schemas.ts`'s existing `productSchema`/`stockMovementSchema` as the single source of truth; do not redefine these shapes.
- **Money stays integer cents; the domain layer (`src/domain/*`) is reused completely unchanged.**
- Branch: `experiment/postgres-outbox-sync`. Do not touch `dev` or `master`.

---

### Task 1: Database migrations — products + stock_movements

**Files:**
- Create: `src-tauri/migrations/sqlite/0002_products.sql`, `src-tauri/migrations/postgres/0002_products.sql`

**Interfaces:**
- Produces: `products` and `stock_movements` tables in both databases, matching §3 of the Phase 2a design spec exactly.

- [ ] **Step 1: Write the failing migration-smoke test**

Add to `src-tauri/src/db.rs`'s `#[cfg(test)] mod tests` block (extending the existing table-list assertions):

```rust
#[tokio::test]
async fn local_migrations_include_products_and_stock_movements() {
    let pool = test_helpers::setup_test_db().await;
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx_%' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(names, vec!["categories", "outbox", "products", "stock_movements", "sync_state"]);
}

#[tokio::test]
async fn remote_migrations_include_products_and_stock_movements() {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
    );
    let pool = super::init_remote_pool(&database_url).await.expect("connect to dev postgres");
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename != '_sqlx_migrations' ORDER BY tablename",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(names, vec!["categories", "products", "stock_movements", "users"]);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test db::tests::local_migrations_include_products_and_stock_movements db::tests::remote_migrations_include_products_and_stock_movements`
Expected: FAIL — both assertions currently only see `categories`/`outbox`/`sync_state` (local) and `categories`/`users` (remote); the migration files don't exist yet.

- [ ] **Step 3: Write the migrations**

`src-tauri/migrations/sqlite/0002_products.sql`:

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

`src-tauri/migrations/postgres/0002_products.sql`:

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

- [ ] **Step 4: Run to verify pass**

Run: `cd src-tauri && cargo test db::tests` (requires the native Postgres running with the `novapos` database reachable)
Expected: PASS — all db.rs tests, including the two new ones.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/migrations
git commit -m "feat(desktop): products + stock_movements schema (Phase 2a)"
```

---

### Task 2: Widen `Cursor`/`Page<T>` to support non-Firestore pagination

**Files:**
- Modify: `src/data/repositories/helpers.ts`

**Interfaces:**
- Produces: `Cursor` widened from `QueryDocumentSnapshot | null | undefined` to a Firestore-agnostic type; `Page<T>` widened correspondingly. No Firestore-based repository's behavior changes.

- [ ] **Step 1: Read the current definitions**

`src/data/repositories/helpers.ts` currently has:
```ts
export type Cursor = QueryDocumentSnapshot | null | undefined;
export interface Page<T> {
  rows: WithId<T>[];
  cursor: QueryDocumentSnapshot | null;
}
```

- [ ] **Step 2: Widen both types**

```ts
export type Cursor = unknown;
export interface Page<T> {
  rows: WithId<T>[];
  cursor: unknown;
}
```

A `QueryDocumentSnapshot` is still assignable to `unknown`, so every existing Firestore-based repository (`fetchPage`, `productsRepo` once ported, `salesRepo`, `purchasesRepo`, etc. on the Firestore side) keeps compiling unchanged — this widening only removes a constraint, it adds none.

- [ ] **Step 3: Run to verify no regressions**

Run: `npx tsc -b --noEmit` from the repo root.
Expected: clean. If any Firestore-based repository code narrows `Cursor`/`Page.cursor` back down to `QueryDocumentSnapshot` internally (e.g. `fetchPage`'s own implementation in `helpers.ts`), that internal usage may need an explicit cast/narrowing (`cursor as QueryDocumentSnapshot | null`) at the point where it's actually used as a Firestore cursor — this is expected and fine, since `unknown` requires narrowing before use, unlike `any`. Fix any such spot exactly where the compiler points, without changing any Firestore-based repository's public behavior.

Run: `npm test` from the repo root.
Expected: no regressions (current baseline: 54 passed, 1 skipped).

- [ ] **Step 4: Commit**

```powershell
git add src/data/repositories/helpers.ts
git commit -m "refactor(client): widen Cursor/Page types so non-Firestore repos can paginate too"
```

---

### Task 3: Rust — Product model + read commands (list, search, get, getBySku)

**Files:**
- Modify: `src-tauri/src/models.rs` (add `Product`)
- Create: `src-tauri/src/commands/products.rs` (read-side commands only in this task)
- Modify: `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `pub struct Product { id, name, sku, category_id, unit, cost_price_cents, retail_price_cents, wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at }` (camelCase serde); `pub(crate) async fn do_list_products(pool: &SqlitePool, category_id: Option<String>, max_stock: Option<i64>, after: Option<String>, page_size: i64) -> Result<(Vec<Product>, Option<String>), String>` (returns rows + next cursor); `do_search_by_name`, `do_get_by_sku`, `do_get_product` with matching `#[tauri::command]` wrappers.

- [ ] **Step 1: Add the `Product` model**

`src-tauri/src/models.rs` — add alongside the existing `Category` struct:

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub id: String,
    pub name: String,
    pub sku: String,
    pub category_id: String,
    pub unit: String,
    pub cost_price_cents: i64,
    pub retail_price_cents: i64,
    pub wholesale_price_cents: i64,
    pub stock_qty: i64,
    pub low_stock_threshold: i64,
    pub stock_value_cents: i64,
    pub active: bool,
    pub updated_at: String,
}
```

- [ ] **Step 2: Write the failing tests**

`src-tauri/src/commands/products.rs`:

```rust
use crate::models::Product;
use serde::Deserialize;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Deserialize)]
pub struct ProductFilters {
    pub category_id: Option<String>,
    pub max_stock: Option<i64>,
}

/// Keyset-paginated cursor: the last row's sort value + id, JSON-encoded as an
/// opaque string. Callers never inspect this -- they only round-trip whatever
/// this repo returns back into the next call, matching `Cursor`'s new `unknown`
/// type on the TypeScript side.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct PageCursor {
    sort_value: String,
    id: String,
}

fn encode_cursor(sort_value: impl ToString, id: &str) -> String {
    serde_json::to_string(&PageCursor { sort_value: sort_value.to_string(), id: id.to_string() })
        .expect("PageCursor always serializes")
}

fn decode_cursor(after: &str) -> Result<PageCursor, String> {
    serde_json::from_str(after).map_err(|e| format!("invalid pagination cursor: {e}"))
}

pub(crate) async fn do_list_products(
    pool: &SqlitePool,
    filters: ProductFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Product>, Option<String>), String> {
    let rows: Vec<Product> = if let Some(max_stock) = filters.max_stock {
        match after {
            Some(a) => {
                let cursor = decode_cursor(&a)?;
                let sort_value: i64 = cursor.sort_value.parse().map_err(|_| "invalid cursor sort_value".to_string())?;
                sqlx::query_as(
                    "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                            wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                     FROM products
                     WHERE active = 1 AND stock_qty <= ? AND (stock_qty, id) > (?, ?)
                     ORDER BY stock_qty, id LIMIT ?",
                )
                .bind(max_stock)
                .bind(sort_value)
                .bind(&cursor.id)
                .bind(page_size)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?
            }
            None => sqlx::query_as(
                "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                        wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                 FROM products WHERE active = 1 AND stock_qty <= ? ORDER BY stock_qty, id LIMIT ?",
            )
            .bind(max_stock)
            .bind(page_size)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?,
        }
    } else {
        match after {
            Some(a) => {
                let cursor = decode_cursor(&a)?;
                sqlx::query_as(
                    "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                            wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                     FROM products
                     WHERE active = 1 AND (name, id) > (?, ?)
                     ORDER BY name, id LIMIT ?",
                )
                .bind(&cursor.sort_value)
                .bind(&cursor.id)
                .bind(page_size)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?
            }
            None => sqlx::query_as(
                "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                        wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                 FROM products WHERE active = 1 ORDER BY name, id LIMIT ?",
            )
            .bind(page_size)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?,
        }
    };

    let next_cursor = if (rows.len() as i64) < page_size {
        None
    } else {
        rows.last().map(|last| {
            if filters.max_stock.is_some() {
                encode_cursor(last.stock_qty, &last.id)
            } else {
                encode_cursor(&last.name, &last.id)
            }
        })
    };

    Ok((rows, next_cursor))
}

pub(crate) async fn do_search_by_name(pool: &SqlitePool, prefix: String, max: i64) -> Result<Vec<Product>, String> {
    let like_pattern = format!("{prefix}%");
    sqlx::query_as(
        "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
         FROM products WHERE active = 1 AND name LIKE ? COLLATE NOCASE ORDER BY name LIMIT ?",
    )
    .bind(like_pattern)
    .bind(max)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_get_by_sku(pool: &SqlitePool, sku: String) -> Result<Option<Product>, String> {
    sqlx::query_as(
        "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
         FROM products WHERE sku = ?",
    )
    .bind(sku)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_get_product(pool: &SqlitePool, id: String) -> Result<Option<Product>, String> {
    sqlx::query_as(
        "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
         FROM products WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_products(
    pool: State<'_, SqlitePool>,
    filters: ProductFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Product>, Option<String>), String> {
    do_list_products(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn search_products_by_name(pool: State<'_, SqlitePool>, prefix: String, max: i64) -> Result<Vec<Product>, String> {
    do_search_by_name(pool.inner(), prefix, max).await
}

#[tauri::command]
pub async fn get_product_by_sku(pool: State<'_, SqlitePool>, sku: String) -> Result<Option<Product>, String> {
    do_get_by_sku(pool.inner(), sku).await
}

#[tauri::command]
pub async fn get_product(pool: State<'_, SqlitePool>, id: String) -> Result<Option<Product>, String> {
    do_get_product(pool.inner(), id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;
    use uuid::Uuid;

    async fn insert_test_product(pool: &SqlitePool, name: &str, sku: &str, stock_qty: i64) -> String {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at)
             VALUES (?, ?, ?, 'cat-1', 'pcs', 100, 200, 150, ?, 5, 1, ?)",
        )
        .bind(&id)
        .bind(name)
        .bind(sku)
        .bind(stock_qty)
        .bind(chrono::Utc::now().to_rfc3339())
        .execute(pool)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn lists_active_products_ordered_by_name_with_pagination() {
        let pool = setup_test_db().await;
        insert_test_product(&pool, "Grocery Item", "SKU-2", 10).await;
        insert_test_product(&pool, "Beverage Item", "SKU-1", 10).await;

        let (page1, cursor) = do_list_products(&pool, ProductFilters { category_id: None, max_stock: None }, None, 1)
            .await
            .unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].name, "Beverage Item");
        assert!(cursor.is_some());

        let (page2, cursor2) = do_list_products(&pool, ProductFilters { category_id: None, max_stock: None }, cursor, 1)
            .await
            .unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].name, "Grocery Item");
        assert!(cursor2.is_none(), "last page must not return a further cursor");
    }

    #[tokio::test]
    async fn filters_by_max_stock_ordered_by_stock_qty() {
        let pool = setup_test_db().await;
        insert_test_product(&pool, "High Stock", "SKU-H", 50).await;
        insert_test_product(&pool, "Low Stock", "SKU-L", 2).await;

        let (page, _) = do_list_products(&pool, ProductFilters { category_id: None, max_stock: Some(10) }, None, 10)
            .await
            .unwrap();

        assert_eq!(page.len(), 1);
        assert_eq!(page[0].name, "Low Stock");
    }

    #[tokio::test]
    async fn search_by_name_matches_a_case_insensitive_prefix() {
        let pool = setup_test_db().await;
        insert_test_product(&pool, "Blue Widget", "SKU-B", 1).await;
        insert_test_product(&pool, "Red Widget", "SKU-R", 1).await;

        let results = do_search_by_name(&pool, "blue".to_string(), 10).await.unwrap();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "Blue Widget");
    }

    #[tokio::test]
    async fn get_by_sku_finds_the_matching_product() {
        let pool = setup_test_db().await;
        insert_test_product(&pool, "Findable", "SKU-FIND", 1).await;

        let found = do_get_by_sku(&pool, "SKU-FIND".to_string()).await.unwrap();

        assert_eq!(found.unwrap().name, "Findable");
    }

    #[tokio::test]
    async fn get_by_sku_returns_none_for_an_unknown_sku() {
        let pool = setup_test_db().await;
        let found = do_get_by_sku(&pool, "NOPE".to_string()).await.unwrap();
        assert!(found.is_none());
    }
}
```

- [ ] **Step 3: Run to verify failure**

Run: `cd src-tauri && cargo test commands::products`
Expected: FAIL — `mod products;` not declared yet in `commands/mod.rs`/`lib.rs`.

- [ ] **Step 4: Declare the module**

`src-tauri/src/commands/mod.rs`:
```rust
pub mod categories;
pub mod products;
pub mod sync;
```

- [ ] **Step 5: Run to verify pass**

Run: `cd src-tauri && cargo test commands::products`
Expected: PASS (6 tests).

- [ ] **Step 6: Register the new read commands**

Update `src-tauri/src/lib.rs`'s `invoke_handler!` to add:
```rust
commands::products::list_products,
commands::products::search_products_by_name,
commands::products::get_product_by_sku,
commands::products::get_product,
```

- [ ] **Step 7: Commit**

```powershell
git add src-tauri/src/models.rs src-tauri/src/commands/products.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): product read commands (list with pagination, search, get, getBySku)"
```

---

### Task 4: Rust — Product write commands (create, update, deactivate)

**Files:**
- Modify: `src-tauri/src/commands/products.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `do_create_product`, `do_update_product`, `do_deactivate_product` — each wraps its table write + outbox insert in one transaction, matching Categories' established pattern exactly. None of these ever write `stock_qty` (a brand-new product starts at `stock_qty = 0`, matching the Firestore version's default; changing it after creation is `adjust_stock`'s job only).

- [ ] **Step 1: Write the failing tests**

Add to `src-tauri/src/commands/products.rs` (above the existing `#[cfg(test)] mod tests`, alongside the read commands):

```rust
use crate::commands::sync::enqueue_outbox_tx;
use serde_json::json;

pub(crate) async fn do_create_product(
    pool: &SqlitePool,
    name: String,
    sku: String,
    category_id: String,
    unit: String,
    cost_price_cents: i64,
    retail_price_cents: i64,
    wholesale_price_cents: i64,
    low_stock_threshold: i64,
) -> Result<Product, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?, 1, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(&sku)
    .bind(&category_id)
    .bind(&unit)
    .bind(cost_price_cents)
    .bind(retail_price_cents)
    .bind(wholesale_price_cents)
    .bind(low_stock_threshold)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": name, "sku": sku, "categoryId": category_id, "unit": unit,
        "costPriceCents": cost_price_cents, "retailPriceCents": retail_price_cents,
        "wholesalePriceCents": wholesale_price_cents, "lowStockThreshold": low_stock_threshold,
        "active": true, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "products", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_product(pool, id).await?.ok_or_else(|| "product vanished immediately after insert".to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn do_update_product(
    pool: &SqlitePool,
    id: String,
    name: String,
    sku: String,
    category_id: String,
    unit: String,
    cost_price_cents: i64,
    retail_price_cents: i64,
    wholesale_price_cents: i64,
    low_stock_threshold: i64,
    active: bool,
) -> Result<Product, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "UPDATE products SET name = ?, sku = ?, category_id = ?, unit = ?, cost_price_cents = ?,
           retail_price_cents = ?, wholesale_price_cents = ?, low_stock_threshold = ?, active = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(&name)
    .bind(&sku)
    .bind(&category_id)
    .bind(&unit)
    .bind(cost_price_cents)
    .bind(retail_price_cents)
    .bind(wholesale_price_cents)
    .bind(low_stock_threshold)
    .bind(active)
    .bind(&updated_at)
    .bind(&id)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    // Never carries stock_qty -- an edit must not be able to clobber the
    // authoritative running stock total. Only adjust_stock's "stock_delta"
    // op is allowed to change it. See the Phase 2a design spec §4.
    let payload = json!({
        "id": id, "name": name, "sku": sku, "categoryId": category_id, "unit": unit,
        "costPriceCents": cost_price_cents, "retailPriceCents": retail_price_cents,
        "wholesalePriceCents": wholesale_price_cents, "lowStockThreshold": low_stock_threshold,
        "active": active, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "products", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_product(pool, id).await?.ok_or_else(|| "product vanished immediately after update".to_string())
}

pub(crate) async fn do_deactivate_product(pool: &SqlitePool, id: String) -> Result<(), String> {
    let existing = do_get_product(pool, id.clone())
        .await?
        .ok_or_else(|| format!("unknown product {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE products SET active = 0, updated_at = ? WHERE id = ?")
        .bind(&updated_at)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": existing.name, "sku": existing.sku, "categoryId": existing.category_id,
        "unit": existing.unit, "costPriceCents": existing.cost_price_cents,
        "retailPriceCents": existing.retail_price_cents, "wholesalePriceCents": existing.wholesale_price_cents,
        "lowStockThreshold": existing.low_stock_threshold, "active": false, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "products", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_product(
    pool: State<'_, SqlitePool>,
    name: String, sku: String, category_id: String, unit: String,
    cost_price_cents: i64, retail_price_cents: i64, wholesale_price_cents: i64, low_stock_threshold: i64,
) -> Result<Product, String> {
    do_create_product(pool.inner(), name, sku, category_id, unit, cost_price_cents, retail_price_cents, wholesale_price_cents, low_stock_threshold).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_product(
    pool: State<'_, SqlitePool>,
    id: String, name: String, sku: String, category_id: String, unit: String,
    cost_price_cents: i64, retail_price_cents: i64, wholesale_price_cents: i64,
    low_stock_threshold: i64, active: bool,
) -> Result<Product, String> {
    do_update_product(pool.inner(), id, name, sku, category_id, unit, cost_price_cents, retail_price_cents, wholesale_price_cents, low_stock_threshold, active).await
}

#[tauri::command]
pub async fn deactivate_product(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_product(pool.inner(), id).await
}
```

Append to the existing `#[cfg(test)] mod tests` block in the same file:

```rust
#[tokio::test]
async fn creates_a_product_with_zero_starting_stock() {
    let pool = setup_test_db().await;
    let product = do_create_product(
        &pool, "New Product".to_string(), "SKU-NEW".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5,
    ).await.unwrap();

    assert_eq!(product.stock_qty, 0);
    assert_eq!(product.name, "New Product");
}

#[tokio::test]
async fn update_never_changes_stock_qty() {
    let pool = setup_test_db().await;
    let created = do_create_product(
        &pool, "Original".to_string(), "SKU-U".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5,
    ).await.unwrap();
    sqlx::query("UPDATE products SET stock_qty = 42 WHERE id = ?").bind(&created.id).execute(&pool).await.unwrap();

    let updated = do_update_product(
        &pool, created.id.clone(), "Renamed".to_string(), "SKU-U".to_string(), "cat-1".to_string(),
        "pcs".to_string(), 100, 200, 150, 5, true,
    ).await.unwrap();

    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.stock_qty, 42, "update_product's own UPDATE statement never touches stock_qty");
}

#[tokio::test]
async fn deactivate_preserves_all_other_fields() {
    let pool = setup_test_db().await;
    let created = do_create_product(
        &pool, "Keep My Fields".to_string(), "SKU-D".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5,
    ).await.unwrap();

    do_deactivate_product(&pool, created.id.clone()).await.unwrap();

    let after = do_get_product(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.name, "Keep My Fields");
    assert_eq!(after.sku, "SKU-D");
    assert!(!after.active);
}

#[tokio::test]
async fn create_update_deactivate_each_enqueue_one_outbox_entry() {
    let pool = setup_test_db().await;
    let created = do_create_product(
        &pool, "Counted".to_string(), "SKU-C".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5,
    ).await.unwrap();
    do_update_product(
        &pool, created.id.clone(), "Counted2".to_string(), "SKU-C".to_string(), "cat-1".to_string(),
        "pcs".to_string(), 100, 200, 150, 5, true,
    ).await.unwrap();
    do_deactivate_product(&pool, created.id).await.unwrap();

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'products'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test commands::products::tests`
Expected: FAIL — the 4 new functions don't exist yet.

- [ ] **Step 3: Run to verify pass**

Run: `cd src-tauri && cargo test commands::products::tests`
Expected: PASS (10 tests total — 6 from Task 3 + 4 new).

- [ ] **Step 4: Register the new write commands**

Update `src-tauri/src/lib.rs`'s `invoke_handler!` to add:
```rust
commands::products::create_product,
commands::products::update_product,
commands::products::deactivate_product,
```

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/commands/products.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): product write commands (create/update/deactivate), never touching stock_qty"
```

---

### Task 5: Rust — `adjust_stock` (delta-based, with audit trail)

**Files:**
- Modify: `src-tauri/src/commands/products.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `pub(crate) async fn do_adjust_stock(pool: &SqlitePool, product_id: String, qty_delta: i64, note: String, by: String) -> Result<(), String>` — one transaction: `stock_qty` increment, a `stock_movements` insert (`kind = 'adjustment'`), and a `"stock_delta"` outbox entry (NOT a full-row upsert).

- [ ] **Step 1: Write the failing tests**

Add to `src-tauri/src/commands/products.rs`:

```rust
pub(crate) async fn do_adjust_stock(
    pool: &SqlitePool,
    product_id: String,
    qty_delta: i64,
    note: String,
    by: String,
) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query("UPDATE products SET stock_qty = stock_qty + ? WHERE id = ?")
        .bind(qty_delta)
        .bind(&product_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let movement_id = uuid::Uuid::new_v4().to_string();
    let date = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO stock_movements (id, product_id, kind, qty_delta, note, date, by) VALUES (?, ?, 'adjustment', ?, ?, ?, ?)",
    )
    .bind(&movement_id)
    .bind(&product_id)
    .bind(qty_delta)
    .bind(&note)
    .bind(&date)
    .bind(&by)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let movement_payload = json!({
        "id": movement_id, "productId": product_id, "kind": "adjustment",
        "qtyDelta": qty_delta, "note": note, "date": date, "by": by,
    });
    enqueue_outbox_tx(&mut tx, "stock_movements", "upsert", &movement_id, &movement_payload)
        .await
        .map_err(|e| e.to_string())?;

    // The stock change itself is a SEPARATE, small "stock_delta" payload --
    // never a full-row upsert -- so pushing it is a commutative Postgres
    // increment, safe under concurrent devices. See the Phase 2a design
    // spec §4.
    let delta_payload = json!({ "productId": product_id, "delta": qty_delta });
    enqueue_outbox_tx(&mut tx, "products", "stock_delta", &product_id, &delta_payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn adjust_stock(
    pool: State<'_, SqlitePool>,
    product_id: String,
    qty_delta: i64,
    note: String,
    by: String,
) -> Result<(), String> {
    do_adjust_stock(pool.inner(), product_id, qty_delta, note, by).await
}
```

Append to the `#[cfg(test)] mod tests` block:

```rust
#[tokio::test]
async fn adjust_stock_changes_the_local_quantity() {
    let pool = setup_test_db().await;
    let created = do_create_product(
        &pool, "Adjustable".to_string(), "SKU-ADJ".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5,
    ).await.unwrap();

    do_adjust_stock(&pool, created.id.clone(), -3, "Damaged".to_string(), "user-1".to_string()).await.unwrap();

    let after = do_get_product(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.stock_qty, -3);
}

#[tokio::test]
async fn adjust_stock_records_a_movement_and_enqueues_two_outbox_entries() {
    let pool = setup_test_db().await;
    let created = do_create_product(
        &pool, "Tracked".to_string(), "SKU-TRK".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5,
    ).await.unwrap();

    do_adjust_stock(&pool, created.id.clone(), 10, "Restock".to_string(), "user-1".to_string()).await.unwrap();

    let (movement_kind, movement_delta, movement_note): (String, i64, String) = sqlx::query_as(
        "SELECT kind, qty_delta, note FROM stock_movements WHERE product_id = ?",
    )
    .bind(&created.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(movement_kind, "adjustment");
    assert_eq!(movement_delta, 10);
    assert_eq!(movement_note, "Restock");

    // create_product's own "upsert" entry, plus this adjust_stock's two
    // entries (the stock_movements upsert and the products stock_delta).
    let (total_outbox,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&pool).await.unwrap();
    assert_eq!(total_outbox, 3);
    let (stock_delta_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'products' AND op = 'stock_delta'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stock_delta_count, 1);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test commands::products::tests::adjust_stock`
Expected: FAIL — `do_adjust_stock` doesn't exist yet.

- [ ] **Step 3: Run to verify pass**

Run: `cd src-tauri && cargo test commands::products::tests`
Expected: PASS (12 tests total).

- [ ] **Step 4: Register the command**

Update `src-tauri/src/lib.rs`'s `invoke_handler!` to add: `commands::products::adjust_stock,`

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/commands/products.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): adjust_stock — delta-based stock change + audit trail, never a full-row upsert"
```

---

### Task 6: Rust — extend sync for products, stock_movements, and stock_delta

**Files:**
- Modify: `src-tauri/src/commands/sync.rs`

**Interfaces:**
- Modifies: `do_drain_and_push` gains a branch for `table_name == "products"` (both `"upsert"` and `"stock_delta"` ops) and `table_name == "stock_movements"` (`"upsert"` only); `do_pull_and_apply` gains products + stock_movements pulling, reusing the same self-healing malformed-timestamp handling Phase 1 already proved for categories.

- [ ] **Step 1: Write the failing two-device concurrent-delta test first**

This is the test the Phase 2a design spec's §7 explicitly calls for — write it before the implementation, per TDD, even though it will fail to compile until the sync-side handling exists:

Add to `src-tauri/src/commands/sync.rs`'s `#[cfg(test)] mod sync_tests`:

```rust
async fn cleanup_products(pool: &PgPool) {
    sqlx::query("DELETE FROM stock_movements").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM products").execute(pool).await.unwrap();
}

// The direct proof that delta-based stock sync is actually safe under
// concurrency, not just an assertion that the code compiles -- two
// independent local outboxes (simulating two devices) each push their own
// stock delta for the SAME remote product, and both must land, regardless
// of push order. See the Phase 2a design spec §4/§7.
#[tokio::test]
async fn two_devices_pushing_stock_deltas_for_the_same_product_both_land() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    // Simulate the product already existing on Postgres with stock_qty = 10
    // (as if some earlier push already created it).
    let product_id: (String,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Shared Product', 'SKU-SHARED', (SELECT id FROM categories LIMIT 1), 'pcs', 100, 200, 150, 10, 5, true)
         RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();
    let product_id = product_id.0;

    // Device A's local outbox: a -3 delta.
    let device_a = crate::db::test_helpers::setup_test_db().await;
    let mut tx_a = device_a.begin().await.unwrap();
    enqueue_outbox_tx(&mut tx_a, "products", "stock_delta", &product_id, &serde_json::json!({ "productId": product_id, "delta": -3 })).await.unwrap();
    tx_a.commit().await.unwrap();

    // Device B's local outbox: a -5 delta.
    let device_b = crate::db::test_helpers::setup_test_db().await;
    let mut tx_b = device_b.begin().await.unwrap();
    enqueue_outbox_tx(&mut tx_b, "products", "stock_delta", &product_id, &serde_json::json!({ "productId": product_id, "delta": -5 })).await.unwrap();
    tx_b.commit().await.unwrap();

    // Push B first, then A -- order must not matter.
    do_drain_and_push(&device_b, &remote).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    let (final_stock,): (i64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
        .bind(&product_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_stock, 2, "10 - 3 - 5 = 2, regardless of which device's push landed first");

    cleanup_products(&remote).await;
}
```

Add this categories fixture requirement first, since the test above needs at least one category to exist for the FK: a `beforeEach`-equivalent isn't idiomatic in Rust tests, so insert one directly at the top of the test if `categories` is empty, or rely on the fact that Task 1-7's existing test suite may have left rows — to keep this test self-contained regardless of execution order, insert a throwaway category first:

Replace the test's Postgres product-insert step with this self-contained version (insert a category the test owns, so it never depends on any other test's data):

```rust
#[tokio::test]
async fn two_devices_pushing_stock_deltas_for_the_same_product_both_land() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('Test Category For Stock Sync', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();

    let product_id: (String,) = sqlx::query_as(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Shared Product', 'SKU-SHARED', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
         RETURNING id::text",
    )
    .bind(&category_id.0)
    .fetch_one(&remote)
    .await
    .unwrap();
    let product_id = product_id.0;

    let device_a = crate::db::test_helpers::setup_test_db().await;
    let mut tx_a = device_a.begin().await.unwrap();
    enqueue_outbox_tx(&mut tx_a, "products", "stock_delta", &product_id, &serde_json::json!({ "productId": product_id, "delta": -3 })).await.unwrap();
    tx_a.commit().await.unwrap();

    let device_b = crate::db::test_helpers::setup_test_db().await;
    let mut tx_b = device_b.begin().await.unwrap();
    enqueue_outbox_tx(&mut tx_b, "products", "stock_delta", &product_id, &serde_json::json!({ "productId": product_id, "delta": -5 })).await.unwrap();
    tx_b.commit().await.unwrap();

    do_drain_and_push(&device_b, &remote).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    let (final_stock,): (i64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
        .bind(&product_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_stock, 2, "10 - 3 - 5 = 2, regardless of which device's push landed first");

    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    cleanup_products(&remote).await;
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test commands::sync::sync_tests::two_devices_pushing_stock_deltas`
Expected: FAIL — `do_drain_and_push` doesn't yet branch on `table_name == "products"`/`op == "stock_delta"`, so this either silently no-ops (never reaching Postgres) or fails depending on the current `if entry.table_name != "categories" { continue; }` guard. Confirm it fails for the right reason (final stock is still 10, not 2) before proceeding.

- [ ] **Step 3: Extend `do_drain_and_push`**

Currently `do_drain_and_push` has a hard `if entry.table_name != "categories" { continue; }` guard. Replace the per-entry body's dispatch with a branch over `entry.table_name`:

```rust
pub(crate) async fn do_drain_and_push(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let entries: Vec<OutboxEntryRow> = sqlx::query_as(
        "SELECT id, table_name, op, entity_id, payload_json FROM outbox ORDER BY id",
    )
    .fetch_all(local)
    .await
    .map_err(|e| e.to_string())?;

    let mut pushed = 0usize;
    for entry in entries {
        let payload: serde_json::Value = serde_json::from_str(&entry.payload_json).map_err(|e| e.to_string())?;

        let result = match (entry.table_name.as_str(), entry.op.as_str()) {
            ("categories", "upsert") => push_category_upsert(remote, &entry.entity_id, &payload).await,
            ("products", "upsert") => push_product_upsert(remote, &entry.entity_id, &payload).await,
            ("products", "stock_delta") => push_stock_delta(remote, &payload).await,
            ("stock_movements", "upsert") => push_stock_movement_upsert(remote, &payload).await,
            (table, op) => Err(format!("do_drain_and_push: unsupported table_name/op combination '{table}'/'{op}'")),
        };

        match result {
            Ok(()) => {
                sqlx::query("DELETE FROM outbox WHERE id = ?")
                    .bind(entry.id)
                    .execute(local)
                    .await
                    .map_err(|e| e.to_string())?;
                pushed += 1;
            }
            Err(e) => return Err(e),
        }
    }

    Ok(pushed)
}

async fn push_category_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let sort_order = payload["sortOrder"].as_i64().ok_or_else(|| "outbox payload missing sortOrder".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES ($1::uuid, $2, $3, $4, $5::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
           active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(name)
    .bind(sort_order as i32)
    .bind(active)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn push_product_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let sku = payload["sku"].as_str().ok_or_else(|| "outbox payload missing sku".to_string())?;
    let category_id = payload["categoryId"].as_str().ok_or_else(|| "outbox payload missing categoryId".to_string())?;
    let unit = payload["unit"].as_str().ok_or_else(|| "outbox payload missing unit".to_string())?;
    let cost_price_cents = payload["costPriceCents"].as_i64().ok_or_else(|| "outbox payload missing costPriceCents".to_string())?;
    let retail_price_cents = payload["retailPriceCents"].as_i64().ok_or_else(|| "outbox payload missing retailPriceCents".to_string())?;
    let wholesale_price_cents = payload["wholesalePriceCents"].as_i64().ok_or_else(|| "outbox payload missing wholesalePriceCents".to_string())?;
    let low_stock_threshold = payload["lowStockThreshold"].as_i64().ok_or_else(|| "outbox payload missing lowStockThreshold".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;

    // Deliberately does NOT set stock_qty -- an "upsert" entry never carries
    // it (see do_update_product/do_deactivate_product). ON CONFLICT excludes
    // it entirely so a regular field edit can never clobber the stock total.
    sqlx::query(
        "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, low_stock_threshold, active, updated_at)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9, $10, $11::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, sku = excluded.sku,
           category_id = excluded.category_id, unit = excluded.unit, cost_price_cents = excluded.cost_price_cents,
           retail_price_cents = excluded.retail_price_cents, wholesale_price_cents = excluded.wholesale_price_cents,
           low_stock_threshold = excluded.low_stock_threshold, active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(name)
    .bind(sku)
    .bind(category_id)
    .bind(unit)
    .bind(cost_price_cents as i32)
    .bind(retail_price_cents as i32)
    .bind(wholesale_price_cents as i32)
    .bind(low_stock_threshold as i32)
    .bind(active)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn push_stock_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let product_id = payload["productId"].as_str().ok_or_else(|| "stock_delta payload missing productId".to_string())?;
    let delta = payload["delta"].as_i64().ok_or_else(|| "stock_delta payload missing delta".to_string())?;

    sqlx::query("UPDATE products SET stock_qty = stock_qty + $1 WHERE id = $2::uuid")
        .bind(delta as i32)
        .bind(product_id)
        .execute(remote)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn push_stock_movement_upsert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let id = payload["id"].as_str().ok_or_else(|| "stock_movements payload missing id".to_string())?;
    let product_id = payload["productId"].as_str().ok_or_else(|| "stock_movements payload missing productId".to_string())?;
    let kind = payload["kind"].as_str().ok_or_else(|| "stock_movements payload missing kind".to_string())?;
    let qty_delta = payload["qtyDelta"].as_i64().ok_or_else(|| "stock_movements payload missing qtyDelta".to_string())?;
    let note = payload["note"].as_str();
    let date = payload["date"].as_str().ok_or_else(|| "stock_movements payload missing date".to_string())?;
    let by = payload["by"].as_str().ok_or_else(|| "stock_movements payload missing by".to_string())?;

    sqlx::query(
        "INSERT INTO stock_movements (id, product_id, kind, qty_delta, note, date, by)
         VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6::timestamptz, $7::uuid)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(product_id)
    .bind(kind)
    .bind(qty_delta as i32)
    .bind(note)
    .bind(date)
    .bind(by)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

(Note: `stock_movements` rows are append-only in practice — nothing ever updates an existing movement — hence `ON CONFLICT (id) DO NOTHING` rather than a full `DO UPDATE`, appropriate for an audit trail that should never be silently overwritten.)

- [ ] **Step 4: Run to verify pass**

Run: `cd src-tauri && cargo test commands::sync::sync_tests::two_devices_pushing_stock_deltas`
Expected: PASS.

Run: `cd src-tauri && cargo test commands::sync::sync_tests`
Expected: ALL existing sync tests (categories push/pull, deactivate-preserves-fields, timestamp last-write-wins, cursor recovery, local-row recovery) still pass — the refactor into `push_category_upsert` etc. must not change categories' behavior at all.

- [ ] **Step 5: Extend `do_pull_and_apply` for products and stock_movements**

Generalize the existing single-table pull loop into a per-table pull, reusing the exact same last-write-wins + self-healing-malformed-timestamp logic already proven for categories (Phase 1's two hard-won bug fixes apply identically here — do not re-introduce either one):

```rust
pub(crate) async fn do_pull_and_apply(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let mut total_applied = 0usize;
    total_applied += pull_categories(local, remote).await?;
    total_applied += pull_products(local, remote).await?;
    total_applied += pull_stock_movements(local, remote).await?;
    Ok(total_applied)
}
```

Rename the current (categories-only) body of `do_pull_and_apply` to `pull_categories` unchanged (same cursor key `SYNC_CURSOR_KEY`, same self-healing logic from the two Phase 1 fixes) — this is a pure rename plus wrapping in the dispatcher above, not a logic change. Then add:

```rust
const PRODUCTS_CURSOR_KEY: &str = "products_last_pulled_at";
const STOCK_MOVEMENTS_CURSOR_KEY: &str = "stock_movements_last_pulled_at";

async fn pull_products(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    // Same structure as pull_categories: read cursor (self-healing on
    // malformed value), pull rows newer than it, last-write-wins per row
    // (self-healing on a malformed LOCAL row too), advance the cursor to the
    // max updated_at seen regardless of per-row outcome. Adapt pull_categories's
    // exact logic, swapping the table/columns -- including stock_qty and
    // stock_value_cents in the SELECT and the upsert, since a pulled product
    // row IS allowed to bring stock_qty down to the caller's local copy (this
    // is the "authoritative running total" catching a local device up after
    // it was offline -- distinct from a regular edit's outbox payload, which
    // never carries stock_qty at all).
    todo!("mirror pull_categories's structure for the products table")
}

async fn pull_stock_movements(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    // stock_movements has no updated_at column (it's append-only, immutable
    // once written) -- use `date` as the cursor field instead, and a plain
    // "insert if not already present locally" (no last-write-wins needed,
    // since a movement row is never edited after creation).
    todo!("pull_and_apply for stock_movements, keyed on date + id, insert-if-absent")
}
```

Replace both `todo!()` bodies with real implementations before running tests — the plan intentionally leaves the exact SQL for you to write here, mirroring `pull_categories`'s already-proven structure closely enough that copying its shape and substituting table/column names is the right amount of effort, rather than repeating another 40 lines of near-identical code in this document. Write the failing test first (see Step 6), then implement.

- [ ] **Step 6: Write the failing pull tests, then implement `pull_products`/`pull_stock_movements` for real**

Add to `sync_tests`:

```rust
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_product_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_products(&remote).await;

    let category_id: (String,) = sqlx::query_as(
        "INSERT INTO categories (name, sort_order, active) VALUES ('Pull Test Category', 1, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES ('Remote Only Product', 'SKU-REMOTE', $1::uuid, 'pcs', 100, 200, 150, 5, 1, true)",
    )
    .bind(&category_id.0)
    .execute(&remote)
    .await
    .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM products WHERE name = 'Remote Only Product'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Remote Only Product");

    sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    cleanup_products(&remote).await;
}
```

Run: `cd src-tauri && cargo test commands::sync::sync_tests::pull_and_apply_brings_a_remote_only_product` — confirm it fails while the `todo!()` bodies are still in place (a `todo!()` panics at runtime), then implement both functions for real by copying `pull_categories`'s proven shape, then confirm this test (and the full `commands::sync::sync_tests` module) passes.

- [ ] **Step 7: Run the full Rust suite**

Run: `cd src-tauri && cargo test`
Expected: every test across `db`, `auth`, `commands::categories`, `commands::products`, `commands::sync` passes — no regressions to anything Phase 1 built.

- [ ] **Step 8: Register the new sync commands' table coverage** (no new `#[tauri::command]` needed — `drain_and_push`/`pull_and_apply` already exist and now cover more tables internally)

- [ ] **Step 9: Commit**

```powershell
git add src-tauri/src/commands/sync.rs
git commit -m "feat(desktop): sync products/stock_movements — full-row upsert + delta-based stock_delta"
```

---

### Task 7: TypeScript — Tauri-backed `productsRepo`

**Files:**
- Create: `src/data/repositories-tauri/products.ts`, `src/data/repositories-tauri/products.test.ts`

**Interfaces:**
- Produces: `productsRepo` matching `src/data/repositories/products.ts`'s exact public shape (§6 of the design spec) — `listPage`, `searchByName`, `getBySku`, `get`, `save`, `deactivate`, `adjustStock`, `getTotalStockValue`.

- [ ] **Step 1: Write the failing tests**

`src/data/repositories-tauri/products.test.ts`:

```ts
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { productsRepo } from "./products";

const rustRow = (overrides: Partial<Record<string, unknown>> = {}) => ({
  id: "p1", name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
  costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
  stockQty: 10, lowStockThreshold: 2, stockValueCents: 1000, active: true,
  updatedAt: "2026-01-01T00:00:00Z",
  ...overrides,
});

describe("productsRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("listPage calls list_products with filters/after/pageSize and maps the response", async () => {
    invokeMock.mockResolvedValue([[rustRow()], "next-cursor-token"]);

    const page = await productsRepo.listPage({ categoryId: "c1" }, undefined, 25);

    expect(invokeMock).toHaveBeenCalledWith("list_products", {
      filters: { categoryId: "c1", maxStock: undefined },
      after: undefined,
      pageSize: 25,
    });
    expect(page.rows).toEqual([
      { id: "p1", name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
        costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
        stockQty: 10, lowStockThreshold: 2, stockValueCents: 1000, active: true },
    ]);
    expect(page.cursor).toBe("next-cursor-token");
  });

  it("searchByName calls search_products_by_name", async () => {
    invokeMock.mockResolvedValue([rustRow({ name: "Blue Widget" })]);

    const results = await productsRepo.searchByName("blue", 10);

    expect(invokeMock).toHaveBeenCalledWith("search_products_by_name", { prefix: "blue", max: 10 });
    expect(results[0].name).toBe("Blue Widget");
  });

  it("getBySku calls get_product_by_sku and returns null when not found", async () => {
    invokeMock.mockResolvedValue(null);

    const result = await productsRepo.getBySku("NOPE");

    expect(invokeMock).toHaveBeenCalledWith("get_product_by_sku", { sku: "NOPE" });
    expect(result).toBeNull();
  });

  it("save() with id=null calls create_product and never sends stock fields", async () => {
    invokeMock.mockResolvedValue(rustRow());

    await productsRepo.save(null, {
      name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      stockQty: 999, lowStockThreshold: 2, stockValueCents: 999999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("create_product", {
      name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150, lowStockThreshold: 2,
    });
  });

  it("save() with an id calls update_product, never sending stock fields", async () => {
    invokeMock.mockResolvedValue(rustRow());

    await productsRepo.save("p1", {
      name: "Renamed", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      stockQty: 999, lowStockThreshold: 2, stockValueCents: 999999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("update_product", {
      id: "p1", name: "Renamed", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      lowStockThreshold: 2, active: true,
    });
  });

  it("deactivate() calls deactivate_product", async () => {
    invokeMock.mockResolvedValue(undefined);
    await productsRepo.deactivate("p1");
    expect(invokeMock).toHaveBeenCalledWith("deactivate_product", { id: "p1" });
  });

  it("adjustStock() calls adjust_stock with the same 4 parameters the feature UI already passes", async () => {
    invokeMock.mockResolvedValue(undefined);
    await productsRepo.adjustStock("p1", -3, "Damaged", "user-1");
    expect(invokeMock).toHaveBeenCalledWith("adjust_stock", {
      productId: "p1", qtyDelta: -3, note: "Damaged", by: "user-1",
    });
  });

  it("getTotalStockValue() calls invoke and returns the numeric total", async () => {
    invokeMock.mockResolvedValue(4200);
    const total = await productsRepo.getTotalStockValue();
    expect(total).toBe(4200);
  });
});
```

- [ ] **Step 1b: Run to verify failure**

Run: `npx vitest run src/data/repositories-tauri/products.test.ts`
Expected: FAIL — module doesn't exist.

- [ ] **Step 2: Implement**

`src/data/repositories-tauri/products.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";
import { productSchema, type ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import type { Page } from "@/data/repositories/helpers";

export interface ProductFilters {
  categoryId?: string;
  maxStock?: number;
}

interface ProductRustRow {
  id: string;
  name: string;
  sku: string;
  categoryId: string;
  unit: string;
  costPriceCents: number;
  retailPriceCents: number;
  wholesalePriceCents: number;
  stockQty: number;
  lowStockThreshold: number;
  stockValueCents: number;
  active: boolean;
  updatedAt: string;
}

function toDoc(row: ProductRustRow): WithId<ProductDoc> {
  return {
    id: row.id,
    name: row.name,
    sku: row.sku,
    categoryId: row.categoryId,
    unit: row.unit,
    costPriceCents: row.costPriceCents,
    retailPriceCents: row.retailPriceCents,
    wholesalePriceCents: row.wholesalePriceCents,
    stockQty: row.stockQty,
    lowStockThreshold: row.lowStockThreshold,
    stockValueCents: row.stockValueCents,
    active: row.active,
  } as WithId<ProductDoc>;
}

export const productsRepo = {
  async listPage(filters: ProductFilters = {}, after?: unknown, pageSize = 25): Promise<Page<ProductDoc>> {
    const [rows, cursor] = await invoke<[ProductRustRow[], unknown]>("list_products", {
      filters: { categoryId: filters.categoryId, maxStock: filters.maxStock },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByName(prefix: string, max = 10): Promise<WithId<ProductDoc>[]> {
    const rows = await invoke<ProductRustRow[]>("search_products_by_name", { prefix, max });
    return rows.map(toDoc);
  },

  async getBySku(sku: string): Promise<WithId<ProductDoc> | null> {
    const row = await invoke<ProductRustRow | null>("get_product_by_sku", { sku });
    return row ? toDoc(row) : null;
  },

  async get(id: string): Promise<WithId<ProductDoc> | null> {
    const row = await invoke<ProductRustRow | null>("get_product", { id });
    return row ? toDoc(row) : null;
  },

  async save(id: string | null, data: ProductDoc): Promise<string> {
    const clean = productSchema.parse({ ...data, nameLower: data.name.toLowerCase() });
    if (id) {
      const row = await invoke<ProductRustRow>("update_product", {
        id,
        name: clean.name,
        sku: clean.sku,
        categoryId: clean.categoryId,
        unit: clean.unit,
        costPriceCents: clean.costPriceCents,
        retailPriceCents: clean.retailPriceCents,
        wholesalePriceCents: clean.wholesalePriceCents,
        lowStockThreshold: clean.lowStockThreshold,
        active: clean.active,
      });
      return row.id;
    }
    const row = await invoke<ProductRustRow>("create_product", {
      name: clean.name,
      sku: clean.sku,
      categoryId: clean.categoryId,
      unit: clean.unit,
      costPriceCents: clean.costPriceCents,
      retailPriceCents: clean.retailPriceCents,
      wholesalePriceCents: clean.wholesalePriceCents,
      lowStockThreshold: clean.lowStockThreshold,
    });
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_product", { id });
  },

  async adjustStock(id: string, qtyDelta: number, note: string, by: string): Promise<void> {
    await invoke<void>("adjust_stock", { productId: id, qtyDelta, note, by });
  },

  async getTotalStockValue(): Promise<number> {
    return invoke<number>("get_total_stock_value");
  },
};
```

(Note: `getTotalStockValue` calling a Rust command named `get_total_stock_value` requires adding that one small command to `products.rs` — `SELECT COALESCE(SUM(stock_value_cents), 0) FROM products WHERE active = 1` against the local pool, following the exact same `do_xxx`/`#[tauri::command]` pattern as everything else in this plan. Add it as part of this task's Step 2, with its own test, rather than deferring it — it's a two-line query, not worth its own task.)

- [ ] **Step 3: Add the missing `get_total_stock_value` Rust command**

Add to `src-tauri/src/commands/products.rs`:

```rust
pub(crate) async fn do_get_total_stock_value(pool: &SqlitePool) -> Result<i64, String> {
    let (total,): (i64,) = sqlx::query_as("SELECT COALESCE(SUM(stock_value_cents), 0) FROM products WHERE active = 1")
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(total)
}

#[tauri::command]
pub async fn get_total_stock_value(pool: State<'_, SqlitePool>) -> Result<i64, String> {
    do_get_total_stock_value(pool.inner()).await
}
```

Add to `#[cfg(test)] mod tests`:

```rust
#[tokio::test]
async fn get_total_stock_value_sums_active_products_generated_column() {
    let pool = setup_test_db().await;
    let p1 = do_create_product(&pool, "A".to_string(), "SKU-A".to_string(), "cat-1".to_string(), "pcs".to_string(), 100, 200, 150, 1).await.unwrap();
    do_adjust_stock(&pool, p1.id, 5, "seed".to_string(), "user-1".to_string()).await.unwrap(); // stock_value_cents = 5 * 100 = 500

    let total = do_get_total_stock_value(&pool).await.unwrap();

    assert_eq!(total, 500);
}
```

Register `commands::products::get_total_stock_value,` in `src-tauri/src/lib.rs`'s `invoke_handler!`.

- [ ] **Step 4: Run everything**

Run: `cd src-tauri && cargo test` — all pass.
Run: `npx vitest run src/data/repositories-tauri/products.test.ts` — 8/8 pass.
Run: `npx tsc -b --noEmit` — clean.
Run: `npm test` — no regressions.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/commands/products.rs src-tauri/src/lib.rs src/data/repositories-tauri/products.ts src/data/repositories-tauri/products.test.ts
git commit -m "feat(client): Tauri-backed productsRepo, same public interface as the Firestore version"
```

---

### Task 8: Wire together + seed + end-to-end manual verification

**Files:**
- Modify: `src/app-tauri/TauriApp.tsx` (or add a products-specific route/entry, per whatever `src/app-tauri/` looks like after Phase 1 — check its current state before deciding), `vite.config.ts` (extend the existing `NOVAPOS_TARGET=tauri` alias to also redirect `@/data/repositories/products`)
- Modify: `src-tauri/src/bin/seed.rs` (seed at least one category + product for manual testing)

**Interfaces:**
- Produces: a running desktop app that exercises the full Products stack — pagination, search, create/edit/deactivate, and stock adjustment with the two-device delta-safety property — through the real, unmodified `src/features/products/*.tsx`.

- [ ] **Step 1: Extend the Vite alias**

`vite.config.ts`'s `isTauriTarget`-gated alias array gains one more entry:

```ts
{
  find: "@/data/repositories/products",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/products.ts"),
},
```

(Must come before the generic `@` entry, same ordering requirement as the existing categories alias.)

- [ ] **Step 2: Seed a category + product**

Extend `src-tauri/src/bin/seed.rs` to also insert one category and one product (idempotent, matching the existing `ON CONFLICT DO NOTHING` pattern) so manual verification has something to look at immediately.

- [ ] **Step 3: Real manual verification**

```powershell
npm run desktop:dev
```

Sign in, navigate to Products, confirm the seeded product appears (pagination/list working), search for it by name, create a new product, edit it (confirm name/price changes sync to Postgres via `psql`, confirm `stock_qty` is untouched by the edit), adjust its stock up and down (confirm the local UI updates immediately, confirm Postgres's `stock_qty` reflects the change after the next sync tick, confirm a `stock_movements` row was written), and deactivate a product.

Watch the console for at least 20 seconds past a sync tick (matching Task 10 of Phase 1's established verification discipline) — confirm no recurring errors, exactly as Phase 1's final review demanded.

- [ ] **Step 4: Final full verification sweep**

Run: `cd src-tauri && cargo test` — all pass.
Run: `npx tsc -b --noEmit` — clean.
Run: `npm test` — no regressions.

- [ ] **Step 5: Commit**

```powershell
git add -A
git commit -m "feat: wire Products into the Tauri app, seed data, end-to-end verification"
```

---

## Self-Review Notes

- **Spec coverage:** §3 (data model, incl. the stock_movements correction) → Task 1. §4 (sync model, the delta/upsert split) → Tasks 4-6. §5 (Rust module layout) → Tasks 3-6. §6 (TS layer, incl. the Cursor/Page widening correction) → Tasks 2, 7. §7 (testing strategy, incl. the explicit two-device concurrent-delta test) → Task 6, Step 1.
- **Placeholder scan:** two `todo!()` markers appear in Task 6 Step 5 deliberately, immediately followed by an explicit instruction (Step 6) to replace them with real code before running tests — this is scaffolding within one task's steps, not a plan-level placeholder; the task cannot be marked complete with either `todo!()` still in place, since Step 6's tests would panic.
- **Type consistency:** `productsRepo`'s method names/signatures (Task 7) match §6 exactly; the Rust `Product` struct's field names (Task 3) match what Task 7's TypeScript layer expects from every `invoke()` call, checked consistently across Tasks 3-7.
- **Global Constraints applied:** every product-mutating Rust function uses the `do_xxx`/`#[tauri::command]` split; every local write is one transaction covering the table write + any audit insert + the outbox insert; `stock_qty`/`stock_value_cents` never appear in a regular `"upsert"` payload (enforced in Tasks 4 and 6's `push_product_upsert`, and verified by Task 4's `update_never_changes_stock_qty` test); no Docker anywhere; no magic strings/numbers outside named constants (`PRODUCTS_CURSOR_KEY`/`STOCK_MOVEMENTS_CURSOR_KEY` in Task 6).
