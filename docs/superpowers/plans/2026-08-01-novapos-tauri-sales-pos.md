# Sales/POS Phase Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port the Sales/POS flow (cart → payment → committed sale) and the Invoices browse/detail view to the Tauri desktop app, reusing the real `src/features/pos/*` and `src/features/invoices/*` feature code unmodified.

**Architecture:** One local SQLite transaction per sale (sale + sale_lines + stock_movements + stock decrement + customer balance + ledger), with outbox entries enqueued in the same transaction in a dependency-respecting order, mirroring Phase 2a's `stock_delta` and Phase 2b's `balance_delta` idempotent-push patterns exactly. Per-device invoice numbering via a new `devices` table, claimed once at login.

**Tech Stack:** Tauri 2, Rust, sqlx (SQLite local + Postgres remote), React, react-router-dom, Vitest/RTL, TanStack Query.

## Global Constraints

- Zero modifications to reused feature files: `src/features/pos/*`, `src/features/invoices/*`, `src/domain/sale.ts`, `src/domain/invoiceNumber.ts`, `src/invoicing/*`.
- No day-summary/reports aggregate writes in this phase (see design spec §2, explicitly deferred).
- No real Settings UI in this phase — `settingsRepo`'s Tauri port returns hardcoded defaults only.
- Every local write that touches more than one table happens inside one `sqlx::Transaction`, with outbox entries enqueued in the SAME transaction via `enqueue_outbox_tx` (established pattern, `src-tauri/src/commands/sync.rs:15-33`).
- Outbox entries that have an idempotency-marker dependency on another entry must be enqueued in the order that dependency requires (do_drain_and_push pushes in ascending outbox `id` order) — see design spec §4 for this phase's exact required order.
- A regular field-edit outbox payload must never carry a value only a delta-op may change (`stock_qty` via `stock_delta`, `balance_cents` via `balance_delta`) — established invariant, re-verify for every new upsert payload this plan adds.
- New Postgres migrations go in `src-tauri/migrations/postgres/`, new SQLite migrations in `src-tauri/migrations/sqlite/` — both are append-only numbered files, never edit an existing one.
- Tauri command parameter names are plain Rust snake_case; the IPC layer maps them to/from camelCase automatically on the JS side (established, unexplained magic already relied upon throughout `src-tauri/src/commands/*` — e.g. `received_by` param receives JS's `receivedBy` key) — do not add manual camelCase renames to command function parameters.

---

## Task 1: Migrations — `sales`, `sale_lines`, `devices` tables

**Files:**
- Create: `src-tauri/migrations/postgres/0007_sales.sql`
- Create: `src-tauri/migrations/sqlite/0008_sales.sql`
- Modify: `src-tauri/src/db.rs` (the `migrations_create_the_expected_tables` test's expected table list)

**Interfaces:**
- Produces: `sales`, `sale_lines`, `devices` tables (both databases), `sales.applied_to_balance` (Postgres-only idempotency marker column), `payments.sale_id` FK now enforced (Postgres only — it already existed as a bare nullable uuid column since Phase 2b).

- [ ] **Step 1: Write the Postgres migration**

`src-tauri/migrations/postgres/0007_sales.sql`:

```sql
CREATE TABLE sales (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  invoice_no text NOT NULL,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  customer_id uuid REFERENCES customers(id),
  customer_name text,
  invoice_discount_kind text CHECK (invoice_discount_kind IN ('percent', 'fixed')),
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
  payment_method text NOT NULL CHECK (payment_method IN ('cash', 'card', 'credit')),
  status text NOT NULL CHECK (status IN ('paid', 'partial', 'credit')),
  cashier_id uuid NOT NULL REFERENCES users(id),
  date timestamptz NOT NULL,
  -- Server-side idempotency marker for the sale-triggered "balance_delta" push,
  -- mirroring payments.applied_to_balance exactly (see
  -- migrations/postgres/0006_customers.sql). A sale with balance_cents = 0
  -- never gets a balance_delta pushed at all, so this stays false forever for
  -- fully-paid sales -- that's expected, not a bug.
  applied_to_balance boolean NOT NULL DEFAULT false
);

CREATE TABLE sale_lines (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  sale_id uuid NOT NULL REFERENCES sales(id),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL,
  unit_price_cents integer NOT NULL,
  unit_cost_cents integer NOT NULL,
  discount_kind text CHECK (discount_kind IN ('percent', 'fixed')),
  discount_value double precision
);

CREATE TABLE devices (
  code text PRIMARY KEY,
  claimed_at timestamptz NOT NULL DEFAULT now()
);

-- payments.sale_id has existed as a bare nullable uuid since
-- migrations/postgres/0006_customers.sql (no sales table existed yet to
-- reference). Now that it does, enforce the FK.
ALTER TABLE payments ADD CONSTRAINT payments_sale_id_fkey FOREIGN KEY (sale_id) REFERENCES sales(id);
```

- [ ] **Step 2: Write the SQLite migration**

`src-tauri/migrations/sqlite/0008_sales.sql`:

```sql
CREATE TABLE sales (
  id text PRIMARY KEY,
  invoice_no text NOT NULL,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  customer_id text,
  customer_name text,
  invoice_discount_kind text,
  invoice_discount_value real,
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct real,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  paid_cents integer NOT NULL,
  balance_cents integer NOT NULL,
  payment_method text NOT NULL,
  status text NOT NULL,
  cashier_id text NOT NULL,
  date text NOT NULL
);

CREATE TABLE sale_lines (
  id text PRIMARY KEY,
  sale_id text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL,
  unit_price_cents integer NOT NULL,
  unit_cost_cents integer NOT NULL,
  discount_kind text,
  discount_value real
);

-- No applied_to_balance column here -- Postgres-only push-path concern,
-- same reasoning as stock_movements.applied_to_stock and
-- payments.applied_to_balance (see migrations/postgres/0003 and 0006).
CREATE TABLE devices (
  code text PRIMARY KEY,
  claimed_at text NOT NULL
);
```

- [ ] **Step 3: Update the migration-list regression test**

`src-tauri/src/db.rs` — find `migrations_create_the_expected_tables` (currently asserts the table list below) and update the expected `Vec`:

```rust
assert_eq!(
    names,
    vec![
        "categories", "customers", "devices", "ledger", "outbox", "payments",
        "products", "sale_lines", "sales", "stock_movements", "sync_state",
    ]
);
```
(Alphabetical — matches the existing `ORDER BY name` in the query above it.)

- [ ] **Step 4: Run migrations and the updated test**

```
cd src-tauri
cargo test db::tests::migrations_create_the_expected_tables -- --nocapture
```
Expected: PASS. This also exercises that both new migration files parse and apply cleanly against a fresh SQLite file (via `setup_test_db`'s `sqlx::migrate!` call).

- [ ] **Step 5: Apply the Postgres migration against the dev database**

No separate migration-apply command exists in this project — `src-tauri/src/db.rs`'s `init_remote_pool` runs `sqlx::migrate!("./migrations/postgres").run(&pool)` automatically every time it's called, and `db::tests::remote_pool_migrates_the_expected_tables` calls `init_remote_pool` directly. Running the full test suite once applies the new migration as a side effect:

```
cd src-tauri
cargo test db::tests::remote_pool_migrates_the_expected_tables -- --nocapture
```
Expected: PASS — this confirms the new Postgres migration applied cleanly against the real dev database.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/migrations/postgres/0007_sales.sql src-tauri/migrations/sqlite/0008_sales.sql src-tauri/src/db.rs
git commit -m "feat(desktop): add sales, sale_lines, devices tables"
```

---

## Task 2: Rust models + read commands (`do_list_sales`, `do_search_sales_by_invoice_no`, `do_get_sale`)

**Files:**
- Modify: `src-tauri/src/models.rs` (add `Sale`, `SaleLine`, `SaleWithLines`, `Device`)
- Create: `src-tauri/src/commands/sales.rs`
- Modify: `src-tauri/src/commands/mod.rs` (add `pub mod sales;`)
- Modify: `src-tauri/src/lib.rs` (register the three new commands)

**Interfaces:**
- Consumes: `crate::commands::sync::enqueue_outbox_tx` (Task 3 will use it; not needed by this task's read-only commands).
- Produces: `pub(crate) async fn do_list_sales(pool, filters: SaleFilters, after: Option<String>, page_size: i64) -> Result<(Vec<SaleWithLines>, Option<String>), String>`, `pub(crate) async fn do_search_sales_by_invoice_no(pool, prefix: String, max: i64, cashier_id: Option<String>) -> Result<Vec<SaleWithLines>, String>`, `pub(crate) async fn do_get_sale(pool, id: String) -> Result<Option<SaleWithLines>, String>` — Task 3's `do_commit_sale` calls `do_get_sale` to build its return value, mirroring `do_create_customer`'s call to `do_get_customer`.

- [ ] **Step 1: Add the models**

Append to `src-tauri/src/models.rs`:

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Sale {
    pub id: String,
    pub invoice_no: String,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub sale_type: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub invoice_discount_kind: Option<String>,
    pub invoice_discount_value: Option<f64>,
    pub subtotal_cents: i64,
    pub line_discount_cents: i64,
    pub invoice_discount_cents: i64,
    pub discount_total_cents: i64,
    pub tax_rate_pct: Option<f64>,
    pub tax_cents: i64,
    pub grand_total_cents: i64,
    pub paid_cents: i64,
    pub balance_cents: i64,
    pub payment_method: String,
    pub status: String,
    pub cashier_id: String,
    pub date: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SaleLine {
    pub id: String,
    pub sale_id: String,
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_price_cents: i64,
    pub unit_cost_cents: i64,
    pub discount_kind: Option<String>,
    pub discount_value: Option<f64>,
}

// Not a #[derive(FromRow)] type -- sale_lines is a separate table, assembled
// onto its parent Sale in Rust (see do_get_sale/do_list_sales below), not
// read directly off one flat SQL row. #[serde(flatten)] merges Sale's own
// fields with `lines` into one JSON object on the wire, matching the real
// Firestore SaleDoc's shape exactly (lines embedded alongside the sale's own
// fields, not nested under a `sale` key) -- see src/data/schemas.ts's
// saleSchema.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SaleWithLines {
    #[serde(flatten)]
    pub sale: Sale,
    pub lines: Vec<SaleLine>,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub code: String,
    pub claimed_at: String,
}
```

- [ ] **Step 2: Write `src-tauri/src/commands/sales.rs`'s read path**

```rust
use crate::models::{Sale, SaleLine, SaleWithLines};
use serde::Deserialize;
use sqlx::SqlitePool;
use std::collections::HashMap;
use tauri::State;

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SaleFilters {
    pub status: Option<String>,
    pub customer_id: Option<String>,
    pub cashier_id: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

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

const SALE_COLUMNS: &str = "id, invoice_no, type, customer_id, customer_name, \
    invoice_discount_kind, invoice_discount_value, subtotal_cents, line_discount_cents, \
    invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, \
    paid_cents, balance_cents, payment_method, status, cashier_id, date";

// Fetches every sale_lines row for the given sale ids in one query and groups
// them in Rust -- avoids an N+1 query per page (page sizes are small, ~25,
// so this is 2 queries total per page, not 1 + N).
async fn lines_for_sales(pool: &SqlitePool, sale_ids: &[String]) -> Result<HashMap<String, Vec<SaleLine>>, String> {
    if sale_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders = sale_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents, discount_kind, discount_value \
         FROM sale_lines WHERE sale_id IN ({placeholders})"
    );
    let mut query = sqlx::query_as::<_, SaleLine>(&sql);
    for id in sale_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await.map_err(|e| e.to_string())?;
    let mut by_sale: HashMap<String, Vec<SaleLine>> = HashMap::new();
    for row in rows {
        by_sale.entry(row.sale_id.clone()).or_default().push(row);
    }
    Ok(by_sale)
}

fn attach_lines(sales: Vec<Sale>, mut lines_by_sale: HashMap<String, Vec<SaleLine>>) -> Vec<SaleWithLines> {
    sales
        .into_iter()
        .map(|sale| {
            let lines = lines_by_sale.remove(&sale.id).unwrap_or_default();
            SaleWithLines { sale, lines }
        })
        .collect()
}

pub(crate) async fn do_list_sales(
    pool: &SqlitePool,
    filters: SaleFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<SaleWithLines>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let mut clauses = String::new();
    if filters.status.is_some() {
        clauses.push_str(" AND status = ?");
    }
    if filters.customer_id.is_some() {
        clauses.push_str(" AND customer_id = ?");
    }
    if filters.cashier_id.is_some() {
        clauses.push_str(" AND cashier_id = ?");
    }
    if filters.date_from.is_some() {
        clauses.push_str(" AND date >= ?");
    }
    if filters.date_to.is_some() {
        clauses.push_str(" AND date <= ?");
    }
    let cursor_clause = if after.is_some() { " AND (date, id) < (?, ?)" } else { "" };
    let sql = format!(
        "SELECT {SALE_COLUMNS} FROM sales WHERE 1=1{clauses}{cursor_clause} ORDER BY date DESC, id DESC LIMIT ?"
    );

    let mut query = sqlx::query_as::<_, Sale>(&sql);
    if let Some(v) = &filters.status {
        query = query.bind(v);
    }
    if let Some(v) = &filters.customer_id {
        query = query.bind(v);
    }
    if let Some(v) = &filters.cashier_id {
        query = query.bind(v);
    }
    if let Some(v) = &filters.date_from {
        query = query.bind(v);
    }
    if let Some(v) = &filters.date_to {
        query = query.bind(v);
    }
    if let Some(a) = &after {
        let cursor = decode_cursor(a)?;
        query = query.bind(cursor.sort_value).bind(cursor.id);
    }
    let mut rows = query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let has_more = (rows.len() as i64) > page_size;
    rows.truncate(page_size as usize);
    let next_cursor = if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.date, &last.id)) };

    let sale_ids: Vec<String> = rows.iter().map(|s| s.id.clone()).collect();
    let lines_by_sale = lines_for_sales(pool, &sale_ids).await?;
    Ok((attach_lines(rows, lines_by_sale), next_cursor))
}

pub(crate) async fn do_search_sales_by_invoice_no(
    pool: &SqlitePool,
    prefix: String,
    max: i64,
    cashier_id: Option<String>,
) -> Result<Vec<SaleWithLines>, String> {
    let like_pattern = format!("{prefix}%");
    let cashier_clause = if cashier_id.is_some() { " AND cashier_id = ?" } else { "" };
    let sql = format!(
        "SELECT {SALE_COLUMNS} FROM sales WHERE invoice_no LIKE ?{cashier_clause} ORDER BY date DESC LIMIT ?"
    );
    let mut query = sqlx::query_as::<_, Sale>(&sql).bind(like_pattern);
    if let Some(c) = &cashier_id {
        query = query.bind(c);
    }
    let rows = query.bind(max).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let sale_ids: Vec<String> = rows.iter().map(|s| s.id.clone()).collect();
    let lines_by_sale = lines_for_sales(pool, &sale_ids).await?;
    Ok(attach_lines(rows, lines_by_sale))
}

pub(crate) async fn do_get_sale(pool: &SqlitePool, id: String) -> Result<Option<SaleWithLines>, String> {
    let sql = format!("SELECT {SALE_COLUMNS} FROM sales WHERE id = ?");
    let sale: Option<Sale> = sqlx::query_as(&sql).bind(&id).fetch_optional(pool).await.map_err(|e| e.to_string())?;
    match sale {
        None => Ok(None),
        Some(sale) => {
            let lines_by_sale = lines_for_sales(pool, &[id]).await?;
            Ok(Some(attach_lines(vec![sale], lines_by_sale).into_iter().next().unwrap()))
        }
    }
}

#[tauri::command]
pub async fn list_sales(
    pool: State<'_, SqlitePool>,
    filters: SaleFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<SaleWithLines>, Option<String>), String> {
    do_list_sales(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn search_sales_by_invoice_no(
    pool: State<'_, SqlitePool>,
    prefix: String,
    max: i64,
    cashier_id: Option<String>,
) -> Result<Vec<SaleWithLines>, String> {
    do_search_sales_by_invoice_no(pool.inner(), prefix, max, cashier_id).await
}

#[tauri::command]
pub async fn get_sale(pool: State<'_, SqlitePool>, id: String) -> Result<Option<SaleWithLines>, String> {
    do_get_sale(pool.inner(), id).await
}
```

- [ ] **Step 3: Register the module and commands**

`src-tauri/src/commands/mod.rs` — add:
```rust
pub mod sales;
```

`src-tauri/src/lib.rs` — inside the `tauri::generate_handler![...]` list, after the `customers::*` entries:
```rust
commands::sales::list_sales,
commands::sales::search_sales_by_invoice_no,
commands::sales::get_sale,
```

- [ ] **Step 4: Write tests for the read path**

Append a `#[cfg(test)] mod tests` block to `src-tauri/src/commands/sales.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;
    use uuid::Uuid;

    async fn insert_test_sale(pool: &SqlitePool, invoice_no: &str, status: &str, date: &str) -> String {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO sales (id, invoice_no, type, subtotal_cents, line_discount_cents,
                                 invoice_discount_cents, discount_total_cents, tax_cents, grand_total_cents,
                                 paid_cents, balance_cents, payment_method, status, cashier_id, date)
             VALUES (?, ?, 'retail', 1000, 0, 0, 0, 0, 1000, 1000, 0, 'cash', ?, 'user-1', ?)",
        )
        .bind(&id)
        .bind(invoice_no)
        .bind(status)
        .bind(date)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    async fn insert_test_line(pool: &SqlitePool, sale_id: &str, product_id: &str, qty: f64) {
        sqlx::query(
            "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents)
             VALUES (?, ?, ?, 'Test Line', ?, 500, 300)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(sale_id)
        .bind(product_id)
        .bind(qty)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn lists_sales_newest_first_with_pagination() {
        let pool = setup_test_db().await;
        insert_test_sale(&pool, "INV-1", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_sale(&pool, "INV-2", "paid", "2026-02-01T00:00:00Z").await;

        let (page1, cursor) = do_list_sales(&pool, SaleFilters::default(), None, 1).await.unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].sale.invoice_no, "INV-2");
        assert!(cursor.is_some());

        let (page2, cursor2) = do_list_sales(&pool, SaleFilters::default(), cursor, 1).await.unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].sale.invoice_no, "INV-1");
        assert!(cursor2.is_none());
    }

    #[tokio::test]
    async fn get_sale_assembles_its_lines() {
        let pool = setup_test_db().await;
        let sale_id = insert_test_sale(&pool, "INV-LINES", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_line(&pool, &sale_id, "prod-1", 2.0).await;
        insert_test_line(&pool, &sale_id, "prod-2", 1.5).await;

        let found = do_get_sale(&pool, sale_id).await.unwrap().unwrap();

        assert_eq!(found.lines.len(), 2);
    }

    #[tokio::test]
    async fn get_sale_returns_none_for_an_unknown_id() {
        let pool = setup_test_db().await;
        let found = do_get_sale(&pool, Uuid::new_v4().to_string()).await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn search_by_invoice_no_matches_a_prefix() {
        let pool = setup_test_db().await;
        insert_test_sale(&pool, "INV-260101-A001", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_sale(&pool, "INV-260102-A001", "paid", "2026-01-02T00:00:00Z").await;

        let results = do_search_sales_by_invoice_no(&pool, "INV-260101".to_string(), 10, None).await.unwrap();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].sale.invoice_no, "INV-260101-A001");
    }

    #[tokio::test]
    async fn filters_by_status() {
        let pool = setup_test_db().await;
        insert_test_sale(&pool, "INV-PAID", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_sale(&pool, "INV-CREDIT", "credit", "2026-01-02T00:00:00Z").await;

        let filters = SaleFilters { status: Some("credit".to_string()), ..Default::default() };
        let (page, _) = do_list_sales(&pool, filters, None, 10).await.unwrap();

        assert_eq!(page.len(), 1);
        assert_eq!(page[0].sale.invoice_no, "INV-CREDIT");
    }
}
```

- [ ] **Step 5: Run the tests**

```
cd src-tauri
cargo test commands::sales::tests -- --nocapture
```
Expected: 5 passed.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/models.rs src-tauri/src/commands/sales.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): sale read commands (list/search/get)"
```

---

## Task 3: `do_commit_sale` — the core transactional write

**Files:**
- Modify: `src-tauri/src/commands/sales.rs`
- Modify: `src-tauri/src/lib.rs` (register `commit_sale`)

**Interfaces:**
- Consumes: `do_get_customer` (`crate::commands::customers::do_get_customer`), `do_get_product` (`crate::commands::products::do_get_product`), `enqueue_outbox_tx` (`crate::commands::sync::enqueue_outbox_tx`), `do_get_sale` (Task 2, same file).
- Produces: `pub(crate) async fn do_commit_sale(pool: &SqlitePool, input: CommitSaleInput) -> Result<SaleWithLines, String>` — the TS `sales.ts` repo (Task 7) calls this via `invoke("commit_sale", {...})`.

- [ ] **Step 1: Write the failing tests first**

Append to `src-tauri/src/commands/sales.rs`'s existing `#[cfg(test)] mod tests` block (inside the `mod tests { ... }` braces, after the existing tests):

```rust
    use crate::commands::customers::do_create_customer;
    use crate::commands::products::do_create_product;

    async fn setup_customer_and_product(pool: &SqlitePool) -> (String, String) {
        let customer = do_create_customer(
            pool, "Test Customer".to_string(), "0771234567".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = do_create_product(
            pool, "Test Product".to_string(), "SKU-SALE".to_string(), "cat-1".to_string(), "pcs".to_string(),
            300, 500, 400, 5.0, 100.0, "user-1".to_string(),
        ).await.unwrap();
        (customer.id, product.id)
    }

    fn line(product_id: &str, qty: f64) -> CommitSaleLine {
        CommitSaleLine {
            product_id: product_id.to_string(), name: "Test Product".to_string(), qty,
            unit_price_cents: 500, unit_cost_cents: 300, discount_kind: None, discount_value: None,
        }
    }

    #[tokio::test]
    async fn commit_sale_decrements_stock_for_every_line() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-1".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 3.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 1500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1500,
            paid_cents: 1500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();

        let product = crate::commands::products::do_get_product(&pool, product_id).await.unwrap().unwrap();
        assert_eq!(product.stock_qty, 97.0, "100 opening stock - 3 sold = 97");
    }

    #[tokio::test]
    async fn commit_sale_with_a_balance_increments_the_customer_and_writes_a_ledger_entry() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-2".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 200, balance_cents: 300, payment_method: "credit".to_string(), status: "partial".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();

        let customer = crate::commands::customers::do_get_customer(&pool, customer_id.clone()).await.unwrap().unwrap();
        assert_eq!(customer.balance_cents, 300);

        let (kind, amount): (String, i64) =
            sqlx::query_as("SELECT kind, amount_cents FROM ledger WHERE customer_id = ?")
                .bind(&customer_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(kind, "sale");
        // Ledger records the FULL invoice amount, not just the unpaid balance
        // -- matches the real Firestore commitSale exactly (src/data/repositories/sales.ts):
        // it writes `amountCents: sale.grandTotalCents`, not balanceCents.
        assert_eq!(amount, 500);
    }

    #[tokio::test]
    async fn commit_sale_with_zero_balance_does_not_touch_the_customer_balance() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-3".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();

        let customer = crate::commands::customers::do_get_customer(&pool, customer_id).await.unwrap().unwrap();
        assert_eq!(customer.balance_cents, 0, "a fully-paid sale must not enqueue/apply a balance_delta");
    }

    #[tokio::test]
    async fn commit_sale_rejects_a_sale_with_no_customer() {
        let pool = setup_test_db().await;
        let (_, product_id) = setup_customer_and_product(&pool).await;

        let result = do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-4".to_string(), sale_type: "retail".to_string(),
            customer_id: None, customer_name: None,
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "user-1".to_string(),
        }).await;

        assert!(result.is_err(), "matches the real repo: 'A customer is required for every sale'");
    }

    #[tokio::test]
    async fn commit_sale_enqueues_outbox_entries_in_dependency_order() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-5".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 200, balance_cents: 300, payment_method: "credit".to_string(), status: "partial".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();

        // create_customer's + create_product's own upserts (2), then this
        // commit_sale's own 5: sales/upsert, stock_movements/upsert,
        // products/stock_delta, customers/balance_delta, ledger/upsert.
        let ops: Vec<(String, String)> = sqlx::query_as("SELECT table_name, op FROM outbox ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
        let sale_ops = &ops[2..];
        assert_eq!(
            sale_ops,
            &[
                ("sales".to_string(), "upsert".to_string()),
                ("stock_movements".to_string(), "upsert".to_string()),
                ("products".to_string(), "stock_delta".to_string()),
                ("customers".to_string(), "balance_delta".to_string()),
                ("ledger".to_string(), "upsert".to_string()),
            ],
        );
    }
```

- [ ] **Step 2: Run the tests to verify they fail**

```
cd src-tauri
cargo test commands::sales::tests -- --nocapture
```
Expected: FAIL — `do_commit_sale`, `CommitSaleInput`, `CommitSaleLine` not defined yet.

- [ ] **Step 3: Implement `do_commit_sale`**

Add to `src-tauri/src/commands/sales.rs` (needs new imports at the top: `use crate::commands::sync::enqueue_outbox_tx;` and `use serde_json::json;`):

```rust
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitSaleLine {
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_price_cents: i64,
    pub unit_cost_cents: i64,
    pub discount_kind: Option<String>,
    pub discount_value: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitSaleInput {
    pub invoice_no: String,
    #[serde(rename = "type")]
    pub sale_type: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub lines: Vec<CommitSaleLine>,
    pub invoice_discount_kind: Option<String>,
    pub invoice_discount_value: Option<f64>,
    pub subtotal_cents: i64,
    pub line_discount_cents: i64,
    pub invoice_discount_cents: i64,
    pub discount_total_cents: i64,
    pub tax_rate_pct: Option<f64>,
    pub tax_cents: i64,
    pub grand_total_cents: i64,
    pub paid_cents: i64,
    pub balance_cents: i64,
    pub payment_method: String,
    pub status: String,
    pub cashier_id: String,
}

// Mirrors do_receive_payment's/do_adjust_stock's transactional shape exactly:
// one local transaction for every table write, outbox entries enqueued in the
// SAME transaction in the order their remote idempotency markers require. See
// the design spec §4 for the full ordering rationale.
pub(crate) async fn do_commit_sale(pool: &SqlitePool, input: CommitSaleInput) -> Result<SaleWithLines, String> {
    if input.lines.is_empty() {
        return Err("a sale must have at least one line".to_string());
    }
    // Matches the real (Firestore-backed) salesRepo.commitSale's own runtime
    // check ("A customer is required for every sale") -- the schema-level
    // type keeps customer_id nullable for flexibility, but this command
    // enforces the same business invariant the original repo already does.
    let customer_id = input.customer_id.clone().ok_or_else(|| "a customer is required for every sale".to_string())?;

    // Fail loudly before mutating anything, matching do_receive_payment's/
    // do_adjust_stock's "validate referenced entities exist first" convention
    // -- a dangling product_id or customer_id would otherwise fail later on
    // Postgres's real FK during push, wedging the whole outbox.
    crate::commands::customers::do_get_customer(pool, customer_id.clone())
        .await?
        .ok_or_else(|| format!("unknown customer {customer_id}"))?;
    for l in &input.lines {
        crate::commands::products::do_get_product(pool, l.product_id.clone())
            .await?
            .ok_or_else(|| format!("unknown product {}", l.product_id))?;
    }

    let id = uuid::Uuid::new_v4().to_string();
    let date = chrono::Utc::now().to_rfc3339();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO sales (id, invoice_no, type, customer_id, customer_name, invoice_discount_kind,
            invoice_discount_value, subtotal_cents, line_discount_cents, invoice_discount_cents,
            discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, paid_cents, balance_cents,
            payment_method, status, cashier_id, date)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id).bind(&input.invoice_no).bind(&input.sale_type).bind(&customer_id).bind(&input.customer_name)
    .bind(&input.invoice_discount_kind).bind(input.invoice_discount_value).bind(input.subtotal_cents)
    .bind(input.line_discount_cents).bind(input.invoice_discount_cents).bind(input.discount_total_cents)
    .bind(input.tax_rate_pct).bind(input.tax_cents).bind(input.grand_total_cents).bind(input.paid_cents)
    .bind(input.balance_cents).bind(&input.payment_method).bind(&input.status).bind(&input.cashier_id).bind(&date)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    // Line ids are generated up front (not inside the loop below) so the SAME
    // id is used for each line's local INSERT and its entry in the sale's
    // outbox "lines" array -- push_sale_upsert (Task 5) reads an "id" per
    // line and uses it as the remote row's primary key, so a push retry after
    // a partial failure must always resend the identical ids, never regenerate
    // new ones.
    let line_ids: Vec<String> = input.lines.iter().map(|_| uuid::Uuid::new_v4().to_string()).collect();

    let lines_json: Vec<serde_json::Value> = input
        .lines
        .iter()
        .zip(&line_ids)
        .map(|(l, line_id)| {
            json!({
                "id": line_id, "productId": l.product_id, "name": l.name, "qty": l.qty,
                "unitPriceCents": l.unit_price_cents, "unitCostCents": l.unit_cost_cents,
                "discountKind": l.discount_kind, "discountValue": l.discount_value,
            })
        })
        .collect();

    let sale_payload = json!({
        "id": id, "invoiceNo": input.invoice_no, "type": input.sale_type, "customerId": customer_id,
        "customerName": input.customer_name, "invoiceDiscountKind": input.invoice_discount_kind,
        "invoiceDiscountValue": input.invoice_discount_value, "subtotalCents": input.subtotal_cents,
        "lineDiscountCents": input.line_discount_cents, "invoiceDiscountCents": input.invoice_discount_cents,
        "discountTotalCents": input.discount_total_cents, "taxRatePct": input.tax_rate_pct,
        "taxCents": input.tax_cents, "grandTotalCents": input.grand_total_cents, "paidCents": input.paid_cents,
        "balanceCents": input.balance_cents, "paymentMethod": input.payment_method, "status": input.status,
        "cashierId": input.cashier_id, "date": date, "lines": lines_json,
    });
    enqueue_outbox_tx(&mut tx, "sales", "upsert", &id, &sale_payload).await.map_err(|e| e.to_string())?;

    for (l, line_id) in input.lines.iter().zip(&line_ids) {
        sqlx::query(
            "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents,
                                      discount_kind, discount_value)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(line_id).bind(&id).bind(&l.product_id).bind(&l.name).bind(l.qty).bind(l.unit_price_cents)
        .bind(l.unit_cost_cents).bind(&l.discount_kind).bind(l.discount_value)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;
        // sale_lines rows are not independently synced/pulled in this phase
        // (they travel as the "lines" field nested inside the sale's own
        // "upsert" payload above, pushed/pulled as one unit -- see
        // push_sale_upsert/pull_sales in Task 5) -- no separate outbox entry
        // for the line row itself.

        sqlx::query("UPDATE products SET stock_qty = stock_qty - ? WHERE id = ?")
            .bind(l.qty).bind(&l.product_id)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        let movement_id = uuid::Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO stock_movements (id, product_id, kind, qty_delta, ref_id, date, by) \
             VALUES (?, ?, 'sale', ?, ?, ?, ?)",
        )
        .bind(&movement_id).bind(&l.product_id).bind(-l.qty).bind(&id).bind(&date).bind(&input.cashier_id)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        let movement_payload = json!({
            "id": movement_id, "productId": l.product_id, "kind": "sale",
            "qtyDelta": -l.qty, "refId": id, "date": date, "by": input.cashier_id,
        });
        enqueue_outbox_tx(&mut tx, "stock_movements", "upsert", &movement_id, &movement_payload)
            .await.map_err(|e| e.to_string())?;

        let delta_payload = json!({ "productId": l.product_id, "delta": -l.qty, "movementId": movement_id });
        enqueue_outbox_tx(&mut tx, "products", "stock_delta", &l.product_id, &delta_payload)
            .await.map_err(|e| e.to_string())?;
    }

    // balance_cents is only ever incremented -- and its balance_delta only
    // ever enqueued -- when there IS an unpaid portion, exactly matching the
    // real commitSale's `if (balanceCents > 0 && input.customer)` guard (see
    // src/data/repositories/sales.ts). A fully-paid sale enqueues no
    // balance_delta at all, so sales.applied_to_balance stays false for it
    // forever -- expected, not a bug (see the migration's comment).
    if input.balance_cents > 0 {
        sqlx::query("UPDATE customers SET balance_cents = balance_cents + ? WHERE id = ?")
            .bind(input.balance_cents).bind(&customer_id)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        // Enqueued AFTER "sales"/"upsert" (above) so push_balance_delta's
        // idempotency marker (sales.applied_to_balance) has a matching remote
        // sales row to mark -- exactly mirroring do_receive_payment's
        // payments-before-balance_delta ordering (see that function's
        // comments in commands/customers.rs).
        let delta_payload = json!({ "customerId": customer_id, "delta": input.balance_cents, "saleId": id });
        enqueue_outbox_tx(&mut tx, "customers", "balance_delta", &customer_id, &delta_payload)
            .await.map_err(|e| e.to_string())?;
    }

    // Ledger records the sale's FULL grand total, not just the unpaid
    // balance -- this is a real transaction-history line item, and it is
    // written whenever there is a customer, independent of balance_cents.
    // Matches the real commitSale's `if (input.customer)` guard exactly (see
    // src/data/repositories/sales.ts) -- and since customer_id is required
    // above, this always runs.
    let ledger_id = uuid::Uuid::new_v4().to_string();
    let label = format!("Invoice {}", input.invoice_no);
    sqlx::query(
        "INSERT INTO ledger (id, customer_id, kind, ref_id, label, amount_cents, date) \
         VALUES (?, ?, 'sale', ?, ?, ?, ?)",
    )
    .bind(&ledger_id).bind(&customer_id).bind(&id).bind(&label).bind(input.grand_total_cents).bind(&date)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let ledger_payload = json!({
        "id": ledger_id, "customerId": customer_id, "kind": "sale",
        "refId": id, "label": label, "amountCents": input.grand_total_cents, "date": date,
    });
    enqueue_outbox_tx(&mut tx, "ledger", "upsert", &ledger_id, &ledger_payload).await.map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_sale(pool, id).await?.ok_or_else(|| "sale vanished immediately after insert".to_string())
}

#[tauri::command]
pub async fn commit_sale(pool: State<'_, SqlitePool>, input: CommitSaleInput) -> Result<SaleWithLines, String> {
    do_commit_sale(pool.inner(), input).await
}
```

- [ ] **Step 4: Run the tests to verify they pass**

```
cd src-tauri
cargo test commands::sales::tests -- --nocapture
```
Expected: PASS (10 total in this file now).

- [ ] **Step 5: Register the command**

`src-tauri/src/lib.rs` — add after `commands::sales::get_sale,`:
```rust
commands::sales::commit_sale,
```

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sales.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): do_commit_sale -- atomic sale + stock + balance + ledger"
```

---

## Task 4: `devices` — per-device invoice-number claiming

**Files:**
- Create: `src-tauri/src/commands/devices.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `pub(crate) async fn do_claim_device_code(local: &SqlitePool, remote: &PgPool) -> Result<String, String>` — Task 7's `src/data/repositories-tauri/devices.ts` calls this via `invoke("claim_device_code")`.

- [ ] **Step 1: Write the failing tests**

`src-tauri/src/commands/devices.rs`:

```rust
use sqlx::{PgPool, SqlitePool};
use tauri::State;

const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

// Claims the first unclaimed single-letter code in Postgres (the shared,
// authoritative source of truth -- two devices racing this at the same
// instant must never claim the same letter), then caches it in the LOCAL
// devices table too, purely so a later run of this same function on an
// already-claimed device is a cheap local read instead of a network round
// trip. Mirrors the real (Firestore-backed) devicesRepo.getDeviceCode()'s
// intent exactly (claim once, cache after) -- see src/data/repositories/devices.ts.
pub(crate) async fn do_claim_device_code(local: &SqlitePool, remote: &PgPool) -> Result<String, String> {
    if let Some((code,)) = sqlx::query_as::<_, (String,)>("SELECT code FROM devices LIMIT 1")
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?
    {
        return Ok(code);
    }

    for letter in LETTERS.chars() {
        let code = letter.to_string();
        let result = sqlx::query("INSERT INTO devices (code) VALUES ($1) ON CONFLICT (code) DO NOTHING")
            .bind(&code)
            .execute(remote)
            .await
            .map_err(|e| e.to_string())?;
        if result.rows_affected() == 1 {
            sqlx::query("INSERT INTO devices (code, claimed_at) VALUES (?, ?)")
                .bind(&code)
                .bind(chrono::Utc::now().to_rfc3339())
                .execute(local)
                .await
                .map_err(|e| e.to_string())?;
            return Ok(code);
        }
    }
    Err("no unclaimed device codes remain (A-Z exhausted)".to_string())
}

#[tauri::command]
pub async fn claim_device_code(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<String, String> {
    do_claim_device_code(local.inner(), remote.inner()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;
    use sqlx::postgres::PgPoolOptions;

    async fn test_remote_pool() -> PgPool {
        let _ = dotenvy::dotenv();
        let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
        PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
    }

    async fn cleanup_devices(pool: &PgPool) {
        sqlx::query("DELETE FROM devices").execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn claims_the_first_available_letter() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_devices(&remote).await;

        let code = do_claim_device_code(&local, &remote).await.unwrap();

        assert_eq!(code, "A");
        cleanup_devices(&remote).await;
    }

    #[tokio::test]
    async fn a_second_call_on_the_same_device_returns_the_cached_code_without_reclaiming() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_devices(&remote).await;

        let first = do_claim_device_code(&local, &remote).await.unwrap();
        let second = do_claim_device_code(&local, &remote).await.unwrap();

        assert_eq!(first, second);
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM devices").fetch_one(&remote).await.unwrap();
        assert_eq!(count, 1, "the second call must not claim a new remote row");
        cleanup_devices(&remote).await;
    }

    #[tokio::test]
    async fn skips_letters_already_claimed_remotely_by_another_device() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_devices(&remote).await;
        sqlx::query("INSERT INTO devices (code) VALUES ('A')").execute(&remote).await.unwrap();

        let code = do_claim_device_code(&local, &remote).await.unwrap();

        assert_eq!(code, "B");
        cleanup_devices(&remote).await;
    }
}
```

- [ ] **Step 2: Run to verify tests pass** (this task writes implementation and tests together since the function is short and the tests are the spec — run once implementation exists)

```
cd src-tauri
cargo test commands::devices::tests -- --nocapture
```
Expected: 3 passed.

- [ ] **Step 3: Register the module and command**

`src-tauri/src/commands/mod.rs` — add:
```rust
pub mod devices;
```

`src-tauri/src/lib.rs` — add after `commands::sales::commit_sale,`:
```rust
commands::devices::claim_device_code,
```

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/commands/devices.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): claim_device_code for per-device invoice numbering"
```

---

## Task 5: Sync — push/pull for sales, extend `push_balance_delta` for the sale-triggered marker

**Files:**
- Modify: `src-tauri/src/commands/sync.rs`

**Interfaces:**
- Consumes: nothing new (extends existing dispatch/pull orchestration).
- Produces: `push_sale_upsert`, `pull_sales` (registered into `do_drain_and_push`/`do_pull_and_apply`), `push_balance_delta` extended to accept an optional `saleId` marker source alongside `paymentId`.

- [ ] **Step 1: Add `push_sale_upsert`**

In `src-tauri/src/commands/sync.rs`, add after `push_ledger_upsert`:

```rust
// sale_lines travel nested inside this SAME payload (the "lines" array) and
// are pushed as one unit -- there is no separate sale_lines outbox entry
// (see do_commit_sale, Task 3). A sale is created once and never edited
// after the fact by this codebase, so ON CONFLICT (id) DO NOTHING is
// appropriate, mirroring push_payment_upsert/push_stock_movement_upsert.
async fn push_sale_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let invoice_no = payload["invoiceNo"].as_str().ok_or_else(|| "sales payload missing invoiceNo".to_string())?;
    let sale_type = payload["type"].as_str().ok_or_else(|| "sales payload missing type".to_string())?;
    let customer_id = payload["customerId"].as_str().ok_or_else(|| "sales payload missing customerId".to_string())?;
    let customer_name = payload["customerName"].as_str();
    let invoice_discount_kind = payload["invoiceDiscountKind"].as_str();
    let invoice_discount_value = payload["invoiceDiscountValue"].as_f64();
    let subtotal_cents = payload["subtotalCents"].as_i64().ok_or_else(|| "sales payload missing subtotalCents".to_string())?;
    let line_discount_cents = payload["lineDiscountCents"].as_i64().ok_or_else(|| "sales payload missing lineDiscountCents".to_string())?;
    let invoice_discount_cents = payload["invoiceDiscountCents"].as_i64().ok_or_else(|| "sales payload missing invoiceDiscountCents".to_string())?;
    let discount_total_cents = payload["discountTotalCents"].as_i64().ok_or_else(|| "sales payload missing discountTotalCents".to_string())?;
    let tax_rate_pct = payload["taxRatePct"].as_f64();
    let tax_cents = payload["taxCents"].as_i64().ok_or_else(|| "sales payload missing taxCents".to_string())?;
    let grand_total_cents = payload["grandTotalCents"].as_i64().ok_or_else(|| "sales payload missing grandTotalCents".to_string())?;
    let paid_cents = payload["paidCents"].as_i64().ok_or_else(|| "sales payload missing paidCents".to_string())?;
    let balance_cents = payload["balanceCents"].as_i64().ok_or_else(|| "sales payload missing balanceCents".to_string())?;
    let payment_method = payload["paymentMethod"].as_str().ok_or_else(|| "sales payload missing paymentMethod".to_string())?;
    let status = payload["status"].as_str().ok_or_else(|| "sales payload missing status".to_string())?;
    let cashier_id = payload["cashierId"].as_str().ok_or_else(|| "sales payload missing cashierId".to_string())?;
    let date = payload["date"].as_str().ok_or_else(|| "sales payload missing date".to_string())?;
    let lines = payload["lines"].as_array().ok_or_else(|| "sales payload missing lines".to_string())?;

    sqlx::query(
        "INSERT INTO sales (id, invoice_no, type, customer_id, customer_name, invoice_discount_kind,
            invoice_discount_value, subtotal_cents, line_discount_cents, invoice_discount_cents,
            discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, paid_cents, balance_cents,
            payment_method, status, cashier_id, date)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19::uuid, $20::timestamptz)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(entity_id).bind(invoice_no).bind(sale_type).bind(customer_id).bind(customer_name)
    .bind(invoice_discount_kind).bind(invoice_discount_value).bind(subtotal_cents as i32)
    .bind(line_discount_cents as i32).bind(invoice_discount_cents as i32).bind(discount_total_cents as i32)
    .bind(tax_rate_pct).bind(tax_cents as i32).bind(grand_total_cents as i32).bind(paid_cents as i32)
    .bind(balance_cents as i32).bind(payment_method).bind(status).bind(cashier_id).bind(date)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;

    for l in lines {
        let line_id = l["id"].as_str().ok_or_else(|| "sale line missing id".to_string())?;
        let product_id = l["productId"].as_str().ok_or_else(|| "sale line missing productId".to_string())?;
        let name = l["name"].as_str().ok_or_else(|| "sale line missing name".to_string())?;
        let qty = l["qty"].as_f64().ok_or_else(|| "sale line missing qty".to_string())?;
        let unit_price_cents = l["unitPriceCents"].as_i64().ok_or_else(|| "sale line missing unitPriceCents".to_string())?;
        let unit_cost_cents = l["unitCostCents"].as_i64().ok_or_else(|| "sale line missing unitCostCents".to_string())?;
        let discount_kind = l["discountKind"].as_str();
        let discount_value = l["discountValue"].as_f64();

        sqlx::query(
            "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents,
                                      discount_kind, discount_value)
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(line_id).bind(entity_id).bind(product_id).bind(name).bind(qty)
        .bind(unit_price_cents as i32).bind(unit_cost_cents as i32).bind(discount_kind).bind(discount_value)
        .execute(remote)
        .await
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
```

- [ ] **Step 2: Extend `push_balance_delta` to accept a `saleId` marker source**

Replace the existing `push_balance_delta` function body (keep the signature) with:

```rust
async fn push_balance_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let customer_id = payload["customerId"].as_str().ok_or_else(|| "balance_delta payload missing customerId".to_string())?;
    let delta = payload["delta"].as_i64().ok_or_else(|| "balance_delta payload missing delta".to_string())?;

    // Two possible idempotency marker sources: a payment (do_receive_payment,
    // Phase 2b) or a sale (do_commit_sale, this phase) -- exactly one must be
    // present, mirroring which command produced this delta. Each has its own
    // marker column/table (payments.applied_to_balance / sales.applied_to_balance)
    // since they are independent one-shot ledgers for independent rows.
    let (marker_table, marker_id): (&str, &str) = if let Some(payment_id) = payload["paymentId"].as_str() {
        ("payments", payment_id)
    } else if let Some(sale_id) = payload["saleId"].as_str() {
        ("sales", sale_id)
    } else {
        return Err("balance_delta payload missing both paymentId and saleId -- exactly one marker source is required".to_string());
    };

    let sql = format!(
        "WITH marked AS (
           UPDATE {marker_table} SET applied_to_balance = true
           WHERE id = $1::uuid AND applied_to_balance = false
           RETURNING 1
         ), updated AS (
           UPDATE customers SET balance_cents = balance_cents + $2, updated_at = now()
           WHERE id = $3::uuid AND EXISTS (SELECT 1 FROM marked)
           RETURNING 1
         )
         SELECT (SELECT COUNT(*) FROM marked)::bigint, (SELECT COUNT(*) FROM updated)::bigint"
    );
    let (marked_count, updated_count): (i64, i64) = sqlx::query_as(&sql)
        .bind(marker_id)
        .bind(delta as i32)
        .bind(customer_id)
        .fetch_one(remote)
        .await
        .map_err(|e| e.to_string())?;

    if marked_count == 1 && updated_count == 0 {
        return Err(format!(
            "push_balance_delta: {marker_table} row {marker_id} was marked applied but customer {customer_id} was not \
             found/updated -- delta may be lost, investigate before this marker suppresses any retry"
        ));
    }
    Ok(())
}
```

- [ ] **Step 3: Add `pull_sales`**

Add near `pull_ledger`, plus a new cursor constant at the top of the file (`const SALES_CURSOR_KEY: &str = "sales_last_pulled_at";`):

```rust
#[derive(Debug, sqlx::FromRow)]
struct SaleLinePullRow {
    id: String,
    sale_id: String,
    product_id: String,
    name: String,
    qty: f64,
    unit_price_cents: i32,
    unit_cost_cents: i32,
    discount_kind: Option<String>,
    discount_value: Option<f64>,
}

#[derive(Debug, sqlx::FromRow)]
struct SalePullRow {
    id: String,
    invoice_no: String,
    #[sqlx(rename = "type")]
    sale_type: String,
    customer_id: Option<String>,
    customer_name: Option<String>,
    invoice_discount_kind: Option<String>,
    invoice_discount_value: Option<f64>,
    subtotal_cents: i32,
    line_discount_cents: i32,
    invoice_discount_cents: i32,
    discount_total_cents: i32,
    tax_rate_pct: Option<f64>,
    tax_cents: i32,
    grand_total_cents: i32,
    paid_cents: i32,
    balance_cents: i32,
    payment_method: String,
    status: String,
    cashier_id: String,
    date: DateTime<Utc>,
}

// Sales are append-only and immutable once written (nothing in this codebase
// ever updates an existing sale, mirroring stock_movements/ledger/payments),
// so this is insert-if-absent, no last-write-wins, `date` as the cursor
// field -- same shape as pull_ledger/pull_stock_movements. Lines are pulled
// alongside their parent sale in the same pass (a sale and its lines are
// always written/read together, never independently).
async fn pull_sales(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SALES_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_sales: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<SalePullRow> = sqlx::query_as(
        "SELECT id::text, invoice_no, type, customer_id::text, customer_name, invoice_discount_kind,
                invoice_discount_value, subtotal_cents, line_discount_cents, invoice_discount_cents,
                discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, paid_cents, balance_cents,
                payment_method, status, cashier_id::text, date
         FROM sales WHERE date > $1 ORDER BY date",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.date > latest {
            latest = row.date;
        }

        let result = sqlx::query(
            "INSERT INTO sales (id, invoice_no, type, customer_id, customer_name, invoice_discount_kind,
                invoice_discount_value, subtotal_cents, line_discount_cents, invoice_discount_cents,
                discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, paid_cents, balance_cents,
                payment_method, status, cashier_id, date)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&row.id).bind(&row.invoice_no).bind(&row.sale_type).bind(&row.customer_id).bind(&row.customer_name)
        .bind(&row.invoice_discount_kind).bind(row.invoice_discount_value).bind(row.subtotal_cents as i64)
        .bind(row.line_discount_cents as i64).bind(row.invoice_discount_cents as i64)
        .bind(row.discount_total_cents as i64).bind(row.tax_rate_pct).bind(row.tax_cents as i64)
        .bind(row.grand_total_cents as i64).bind(row.paid_cents as i64).bind(row.balance_cents as i64)
        .bind(&row.payment_method).bind(&row.status).bind(&row.cashier_id).bind(row.date.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        if result.rows_affected() == 0 {
            continue; // already have this sale locally (e.g. it's the device that created it)
        }
        applied += 1;

        let lines: Vec<SaleLinePullRow> = sqlx::query_as(
            "SELECT id::text, sale_id::text, product_id::text, name, qty, unit_price_cents, unit_cost_cents,
                    discount_kind, discount_value
             FROM sale_lines WHERE sale_id = $1",
        )
        .bind(&row.id)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;
        for l in &lines {
            sqlx::query(
                "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents,
                                          discount_kind, discount_value)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO NOTHING",
            )
            .bind(&l.id).bind(&l.sale_id).bind(&l.product_id).bind(&l.name).bind(l.qty)
            .bind(l.unit_price_cents as i64).bind(l.unit_cost_cents as i64).bind(&l.discount_kind).bind(l.discount_value)
            .execute(local)
            .await
            .map_err(|e| e.to_string())?;
        }
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SALES_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
```

- [ ] **Step 4: Wire the new dispatch entries into `do_drain_and_push`/`do_pull_and_apply`**

In `do_drain_and_push`'s `match (entry.table_name.as_str(), entry.op.as_str())`, add:
```rust
("sales", "upsert") => push_sale_upsert(remote, &entry.entity_id, &payload).await,
```

In `do_pull_and_apply`, add after `total_applied += pull_ledger(local, remote).await?;`:
```rust
total_applied += pull_sales(local, remote).await?;
```

- [ ] **Step 5: Run existing sync tests to check nothing regressed**

```
cd src-tauri
cargo test commands::sync -- --nocapture
```
Expected: all prior sync tests still pass (`push_balance_delta`'s signature is unchanged; only its internal marker-source logic changed).

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sync.rs
git commit -m "feat(desktop): sync sales (push/pull), extend balance_delta idempotency for sale-triggered deltas"
```

---

## Task 6: Idempotency + two-device regression tests for the sale-triggered `balance_delta`

**Files:**
- Modify: `src-tauri/src/commands/sync.rs` (append to the existing `#[cfg(test)] mod sync_tests`)

**Interfaces:**
- Consumes: `do_commit_sale` (Task 3), `do_drain_and_push`/`do_pull_and_apply` (existing).

This is the highest-risk correctness area in this phase (money-affecting, exactly the bug class Phase 2b found and fixed for payments) — it gets its own dedicated task and review, matching Phase 2b's Task 5 precedent.

- [ ] **Step 1: Write a genuine red→green idempotency regression test**

Append to `sync_tests` in `src-tauri/src/commands/sync.rs`:

```rust
    async fn cleanup_sales(pool: &PgPool) {
        sqlx::query("DELETE FROM sale_lines").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM sales").execute(pool).await.unwrap();
    }

    // Regression test for the exact bug class Phase 2b found (Task 5's
    // Critical finding): if do_commit_sale ever stopped enqueueing the
    // "sales"/"upsert" entry BEFORE the "customers"/"balance_delta" entry,
    // push_balance_delta's marking UPDATE against sales.applied_to_balance
    // would match zero rows (indistinguishable from "already applied"), and
    // the customer's remote balance would silently never update. This proves
    // the full drain-and-push path actually updates the remote balance, not
    // just that the local transaction enqueues the right op names (Task 3's
    // unit test already covers that; this proves the PUSH side too).
    #[tokio::test]
    async fn commit_sale_end_to_end_drain_actually_updates_the_remote_balance() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "sale-e2e@example.com").await;

        // Seed a customer and product locally AND push them remotely first,
        // via the same drain path a real device would use -- do_commit_sale's
        // own preflight checks require both to already exist locally.
        let customer = crate::commands::customers::do_create_customer(
            &local, "E2E Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "E2E Product".to_string(), "SKU-E2E".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-E2E-1".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("E2E Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "E2E Product".to_string(), qty: 2.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 400, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 400,
            paid_cents: 100, balance_cents: 300, payment_method: "credit".to_string(), status: "partial".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        do_drain_and_push(&local, &remote).await.unwrap();

        let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
            .bind(&customer.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_balance, 300, "remote customer balance must reflect the sale's unpaid portion");

        let (remote_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
            .bind(&product.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_stock, 48.0, "50 opening stock - 2 sold = 48 remotely too");

        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Two devices each commit an independent sale for the SAME customer
    // (credit balance) while offline, then both sync -- proves the
    // balance_delta's commutative `+= delta` design (not a full-row upsert)
    // means the two devices' deltas land correctly regardless of push order,
    // exactly mirroring the existing
    // two_devices_receiving_payments_for_the_same_customer_both_land test's
    // structure for payments.
    #[tokio::test]
    async fn two_devices_committing_sales_for_the_same_customer_both_land() {
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "two-device-sale@example.com").await;

        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Shared Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Shared Product".to_string(), "SKU-SHARED".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5.0, 100.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();
        do_pull_and_apply(&device_b, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-A".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Shared Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Shared Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 0, balance_cents: 200, payment_method: "credit".to_string(), status: "credit".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_b, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-B".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Shared Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Shared Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 0, balance_cents: 200, payment_method: "credit".to_string(), status: "credit".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        // Push B first, then A -- order must not matter for a commutative delta.
        do_drain_and_push(&device_b, &remote).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
            .bind(&customer.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_balance, 400, "both devices' +200 deltas must land, regardless of push order");

        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Task 5's own review found that nothing anywhere in this plan actually
    // exercises pull_sales -- every push-side test above proves the LOCAL
    // outbox drains correctly, but none proves a SECOND device's
    // pull_and_apply actually brings a remote-only sale (and its lines) down.
    // Mirrors the existing pull_and_apply_brings_a_remote_only_category_into_local_sqlite
    // precedent, extended to also assert the pulled sale's lines round-trip,
    // not just the sale row itself.
    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite() {
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "pull-sales@example.com").await;

        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Pull Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Pull Product".to_string(), "SKU-PULL".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-PULL-1".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Pull Customer".to_string()),
            lines: vec![
                crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(), name: "Pull Product".to_string(), qty: 1.0,
                    unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
                },
                crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(), name: "Pull Product".to_string(), qty: 2.0,
                    unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
                },
            ],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 600, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 600,
            paid_cents: 600, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        // device_b never committed or pushed anything -- this is a pure pull.
        let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
        assert!(applied > 0, "pull_and_apply must report at least the pulled sale as applied");

        let (local_sale_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sales WHERE invoice_no = 'INV-PULL-1'")
            .fetch_one(&device_b)
            .await
            .unwrap();
        assert_eq!(local_sale_count, 1, "the remote-only sale must land locally on device_b");

        let (local_line_count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sale_lines WHERE sale_id = (SELECT id FROM sales WHERE invoice_no = 'INV-PULL-1')",
        )
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_line_count, 2, "both of the sale's lines must land locally too, not just the sale row");

        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }
```

- [ ] **Step 2: Run the new tests**

```
cd src-tauri
cargo test commands::sync::sync_tests -- --nocapture --test-threads=1
```
Expected: PASS (use `--test-threads=1` — these tests touch a shared dev Postgres database, matching this project's known, pre-existing, documented test-isolation flake pattern under full parallelism).

- [ ] **Step 3: Prove the first test is a genuine regression test**

Temporarily comment out the `enqueue_outbox_tx(&mut tx, "sales", "upsert", ...)` call in `do_commit_sale` (Task 3), re-run `commit_sale_end_to_end_drain_actually_updates_the_remote_balance` alone, confirm it FAILS (the remote balance assertion). Then restore the line (`git checkout -- src-tauri/src/commands/sales.rs` if already committed, or undo the edit manually) and confirm it passes again.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/commands/sync.rs
git commit -m "test(desktop): end-to-end + two-device regression tests for sale-triggered balance_delta"
```

---

## Task 7: TS repos (`sales.ts`, `devices.ts`, `settings.ts`) + Vite aliases + device-code claim on login

**Files:**
- Create: `src/data/repositories-tauri/sales.ts`
- Create: `src/data/repositories-tauri/devices.ts`
- Create: `src/data/repositories-tauri/settings.ts`
- Modify: `vite.config.ts` (three new aliases)
- Modify: `src/auth-tauri/AuthProvider.tsx` (claim device code on login)

**Interfaces:**
- Consumes: `commit_sale`, `list_sales`, `search_sales_by_invoice_no`, `get_sale`, `claim_device_code` Tauri commands (Tasks 3, 2, 4).
- Produces: `salesRepo` matching the real repo's interface (`commitSale`, `listPage`, `searchByInvoiceNo`, `get`) for `PosPage.tsx`/`InvoicesPage.tsx` to consume unmodified; `devicesRepo.getDeviceCode()`; `settingsRepo` matching `watchBusiness`/`watchInvoicing`/`saveBusiness`/`saveInvoicing`.

- [ ] **Step 1: `src/data/repositories-tauri/settings.ts`**

```ts
import {
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type InvoicingSettings,
} from "@/data/schemas";
import type { Unsubscribe } from "@/data/repositories/helpers";

// No Settings UI exists in the Tauri app yet (see the Sales/POS design spec
// §6) -- these always call back with the hardcoded defaults, matching the
// real (Firestore-backed) settingsRepo's own fallback behavior when no
// settings doc has ever been written. saveBusiness/saveInvoicing are not
// implemented: nothing in this build calls them (there is no Settings page
// to call them from), and a silent no-op would be worse than a real error if
// that ever changes without updating this file.
export const settingsRepo = {
  watchBusiness(cb: (s: BusinessSettings) => void): Unsubscribe {
    cb(DEFAULT_BUSINESS);
    return () => {};
  },
  watchInvoicing(cb: (s: InvoicingSettings) => void): Unsubscribe {
    cb(DEFAULT_INVOICING);
    return () => {};
  },
  async saveBusiness(): Promise<void> {
    throw new Error("settingsRepo.saveBusiness is not implemented in the Tauri build (no Settings page exists yet)");
  },
  async saveInvoicing(): Promise<void> {
    throw new Error("settingsRepo.saveInvoicing is not implemented in the Tauri build (no Settings page exists yet)");
  },
};
```

Check `src/data/repositories/helpers.ts` exports an `Unsubscribe` type (it's referenced by the real `settings.ts`) — if the exact export name differs, match it exactly rather than inventing a new type.

- [ ] **Step 2: `src/data/repositories-tauri/devices.ts`**

```ts
import { invoke } from "@tauri-apps/api/core";

const KEY = "novapos.deviceCode";

// Mirrors the real (Firestore-backed) devicesRepo.getDeviceCode()'s exact
// contract: cache-first via localStorage, claim once via the backend
// (do_claim_device_code, Rust) on a cache miss. sales.ts's nextInvoiceNo
// reads localStorage.getItem("novapos.deviceCode") directly (not through
// this repo) at invoice-number-generation time -- this function's whole job
// is making sure that key is populated before the first sale is committed.
export const devicesRepo = {
  async getDeviceCode(): Promise<string> {
    const cached = localStorage.getItem(KEY);
    if (cached) return cached;
    const code = await invoke<string>("claim_device_code");
    localStorage.setItem(KEY, code);
    return code;
  },
};
```

- [ ] **Step 3: `src/data/repositories-tauri/sales.ts`**

```ts
import { invoke } from "@tauri-apps/api/core";
import type { Discount } from "@/domain/money";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "@/domain/invoiceNumber";
import { computeTotals, type SaleLine } from "@/domain/sale";
import type { CustomerDoc, SaleDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

const SEQ_KEY = "novapos.deviceSeq";

// Byte-for-byte the same logic as the real (Firestore-backed) sales.ts's
// nextInvoiceNo -- it's pure localStorage + domain logic with no Firestore
// dependency, but it isn't exported from a shared non-Firestore module, so
// it's duplicated here rather than imported across the Firestore/Tauri
// boundary this whole architecture keeps separate.
export function nextInvoiceNo(prefix: string): string {
  const deviceCode = localStorage.getItem("novapos.deviceCode") ?? "X";
  const today = dateKey(new Date());
  const stored = JSON.parse(localStorage.getItem(SEQ_KEY) ?? "null") as {
    dateKey: string;
    seq: number;
  } | null;
  const next = nextDeviceSeq(stored, today);
  localStorage.setItem(SEQ_KEY, JSON.stringify(next));
  return formatInvoiceNo(prefix, new Date(), deviceCode, next.seq);
}

export interface CommitSaleInput {
  lines: SaleLine[];
  type: "retail" | "wholesale";
  customer?: WithId<CustomerDoc> | null;
  invoiceDiscount?: Discount | null;
  taxRatePct?: number | null;
  paidCents: number;
  paymentMethod: "cash" | "card" | "credit";
  cashierUid: string;
  prefix: string;
}

interface SaleRustRow {
  id: string;
  invoiceNo: string;
  type: "retail" | "wholesale";
  customerId: string | null;
  customerName: string | null;
  invoiceDiscountKind: "percent" | "fixed" | null;
  invoiceDiscountValue: number | null;
  subtotalCents: number;
  lineDiscountCents: number;
  invoiceDiscountCents: number;
  discountTotalCents: number;
  taxRatePct: number | null;
  taxCents: number;
  grandTotalCents: number;
  paidCents: number;
  balanceCents: number;
  paymentMethod: "cash" | "card" | "credit";
  status: "paid" | "partial" | "credit";
  cashierId: string;
  date: string;
  lines: {
    productId: string;
    name: string;
    qty: number;
    unitPriceCents: number;
    unitCostCents: number;
    discountKind: "percent" | "fixed" | null;
    discountValue: number | null;
  }[];
}

function toDoc(row: SaleRustRow): WithId<SaleDoc> {
  return {
    id: row.id,
    invoiceNo: row.invoiceNo,
    type: row.type,
    customerId: row.customerId ?? undefined,
    customerName: row.customerName ?? undefined,
    lines: row.lines.map((l) => ({
      productId: l.productId,
      name: l.name,
      qty: l.qty,
      unitPriceCents: l.unitPriceCents,
      unitCostCents: l.unitCostCents,
      discount: l.discountKind ? { kind: l.discountKind, value: l.discountValue! } : null,
    })),
    invoiceDiscount: row.invoiceDiscountKind
      ? { kind: row.invoiceDiscountKind, value: row.invoiceDiscountValue! }
      : null,
    subtotalCents: row.subtotalCents,
    lineDiscountCents: row.lineDiscountCents,
    invoiceDiscountCents: row.invoiceDiscountCents,
    discountTotalCents: row.discountTotalCents,
    taxRatePct: row.taxRatePct ?? undefined,
    taxCents: row.taxCents,
    grandTotalCents: row.grandTotalCents,
    currency: "LKR",
    paidCents: row.paidCents,
    balanceCents: row.balanceCents,
    paymentMethod: row.paymentMethod,
    status: row.status,
    cashierUid: row.cashierId,
    date: row.date,
  };
}

export interface SaleFilters {
  status?: "paid" | "partial" | "credit";
  customerId?: string;
  cashierUid?: string;
  dateFrom?: string;
  dateTo?: string;
}

export const salesRepo = {
  async commitSale(input: CommitSaleInput): Promise<{ id: string; invoiceNo: string }> {
    if (input.lines.length === 0) throw new Error("Cart is empty");
    if (!input.customer) throw new Error("A customer is required for every sale");
    const totals = computeTotals({
      lines: input.lines,
      invoiceDiscount: input.invoiceDiscount,
      taxRatePct: input.taxRatePct,
    });
    const paidCents = Math.min(input.paidCents, totals.grandTotalCents);
    const balanceCents = totals.grandTotalCents - paidCents;
    const invoiceNo = nextInvoiceNo(input.prefix);

    const row = await invoke<SaleRustRow>("commit_sale", {
      input: {
        invoiceNo,
        type: input.type,
        customerId: input.customer.id,
        customerName: input.customer.name,
        lines: input.lines.map((l) => ({
          productId: l.productId,
          name: l.name,
          qty: l.qty,
          unitPriceCents: l.unitPriceCents,
          unitCostCents: l.unitCostCents,
          discountKind: l.discount?.kind ?? null,
          discountValue: l.discount?.value ?? null,
        })),
        invoiceDiscountKind: input.invoiceDiscount?.kind ?? null,
        invoiceDiscountValue: input.invoiceDiscount?.value ?? null,
        subtotalCents: totals.subtotalCents,
        lineDiscountCents: totals.lineDiscountCents,
        invoiceDiscountCents: totals.invoiceDiscountCents,
        discountTotalCents: totals.discountTotalCents,
        taxRatePct: input.taxRatePct ?? null,
        taxCents: totals.taxCents,
        grandTotalCents: totals.grandTotalCents,
        paidCents,
        balanceCents,
        paymentMethod: input.paymentMethod,
        status: balanceCents === 0 ? "paid" : paidCents > 0 ? "partial" : "credit",
        cashierId: input.cashierUid,
      },
    });
    return { id: row.id, invoiceNo: row.invoiceNo };
  },

  async listPage(filters: SaleFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<SaleDoc>> {
    const [rows, cursor] = await invoke<[SaleRustRow[], unknown]>("list_sales", {
      filters: {
        status: filters.status,
        customerId: filters.customerId,
        cashierId: filters.cashierUid,
        dateFrom: filters.dateFrom,
        dateTo: filters.dateTo,
      },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByInvoiceNo(prefix: string, max = 10, cashierUid?: string): Promise<WithId<SaleDoc>[]> {
    const rows = await invoke<SaleRustRow[]>("search_sales_by_invoice_no", {
      prefix,
      max,
      cashierId: cashierUid,
    });
    return rows.map(toDoc);
  },

  async get(id: string): Promise<WithId<SaleDoc> | null> {
    const row = await invoke<SaleRustRow | null>("get_sale", { id });
    return row ? toDoc(row) : null;
  },
};
```

Before writing this file, read `src/data/repositories/helpers.ts` to confirm the exact `Cursor`/`Page`/`WithId` type names/shapes match what's imported above (they're already used this way by every other `repositories-tauri/*.ts` file in this codebase, so this should be a direct match — just verify, don't assume).

- [ ] **Step 4: Add the three new Vite aliases**

`vite.config.ts` — inside the `isTauriTarget ? [...]` array, add (after the existing `@/data/repositories/ledger` entry):

```ts
{
  find: "@/data/repositories/sales",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/sales.ts"),
},
{
  find: "@/data/repositories/settings",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/settings.ts"),
},
```
(`devices` has no alias entry — nothing under `src/features/` imports `@/data/repositories/devices` directly; it's only ever reached indirectly via `AuthProvider`, and the Tauri `AuthProvider` being edited in Step 5 below imports the Tauri devices repo directly by its real path, not through an aliased Firestore-shaped specifier.)

- [ ] **Step 5: Claim the device code on login**

Read `src/auth-tauri/AuthProvider.tsx` first to find its login success path (mirrors `src/auth/AuthProvider.tsx:42`'s `if (u?.active) void devicesRepo.getDeviceCode();`). Add the equivalent call at the same point, importing `devicesRepo` from `@/data/repositories-tauri/devices` (the real, un-aliased Tauri path — this file lives inside `auth-tauri/`, which already only ever imports Tauri-native modules directly).

- [ ] **Step 6: Verify the frontend compiles and existing tests still pass**

```
npx tsc -b --noEmit
npm test
```
Expected: `tsc` clean; no regressions (new files have no tests yet — Task 8 adds router-level coverage that exercises them).

- [ ] **Step 7: Commit**

```bash
git add src/data/repositories-tauri/sales.ts src/data/repositories-tauri/devices.ts src/data/repositories-tauri/settings.ts vite.config.ts src/auth-tauri/AuthProvider.tsx
git commit -m "feat(desktop): Tauri-backed salesRepo/devicesRepo/settingsRepo, claim device code on login"
```

---

## Task 8: Router wiring, seed data, frontend tests, manual verify

**Files:**
- Modify: `src/app-tauri/TauriLayout.tsx`
- Modify: `src/app-tauri/TauriApp.tsx`
- Modify: `src/app-tauri/TauriApp.test.tsx`
- Modify: `src-tauri/src/bin/seed.rs`

**Interfaces:**
- Consumes: `salesRepo`/`devicesRepo`/`settingsRepo` (Task 7), `PosPage`/`InvoicesPage` (real, unmodified).
- Produces: `/pos` and `/invoices` reachable in the Tauri app, seeded device code `"A"` for a fresh dev environment.

- [ ] **Step 1: Add the two routes and nav buttons**

`src/app-tauri/TauriLayout.tsx` — extend `TAURI_ROUTES`:

```ts
const TAURI_ROUTES = [
  { path: "/categories", label: "Categories" },
  { path: "/products", label: "Products" },
  { path: "/customers", label: "Customers" },
  { path: "/pos", label: "POS" },
  { path: "/invoices", label: "Invoices" },
] as const;
```

`src/app-tauri/TauriApp.tsx` — add imports and route entries:

```ts
import PosPage from "@/features/pos/PosPage";
import InvoicesPage from "@/features/invoices/InvoicesPage";
```
Inside `tauriRoutes`'s `children` array, after `{ path: "/customers", element: <CustomersPage /> }`:
```ts
{ path: "/pos", element: <PosPage /> },
{ path: "/invoices", element: <InvoicesPage /> },
```

- [ ] **Step 2: Extend `TauriApp.test.tsx`**

The current file (built by the login-router plan's Task 3) has no `@/data/repositories/sales` or `@/data/repositories/settings` mock, and no test past `/customers`. `PosPage.tsx`/`InvoicesPage.tsx` import `salesRepo` and `settingsRepo` (both now Tauri-aliased in `vite.config.ts` by Task 7, but that alias is only active under `NOVAPOS_TARGET=tauri`, never under the plain `vitest run` this file runs under) — add two mocks alongside the existing five, and one new test. Neither page imports `@/data/repositories/devices` directly (only `auth-tauri/AuthProvider.tsx` does, and that's mocked as a whole via the `@/auth/AuthProvider` → `auth-tauri/AuthProvider` redirect already in this file), so no devices mock is needed.

Add after the existing `vi.mock("@/data/repositories/ledger", ...)` line:
```ts
vi.mock("@/data/repositories/sales", async () => await import("@/data/repositories-tauri/sales"));
vi.mock("@/data/repositories/settings", async () => await import("@/data/repositories-tauri/settings"));
```

Add a new test at the end of the `describe("TauriApp routing", ...)` block, after `"switches between tabs via real route changes"`:

```tsx
  it("navigates to POS and Invoices via real route changes", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "list_customers") return Promise.resolve([[], null]);
      if (cmd === "list_sales") return Promise.resolve([[], null]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/categories"));

    await user.click(screen.getByText("POS"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/pos"));
    expect(screen.getByPlaceholderText("Scan barcode or type product name… (F2)")).toBeInTheDocument();

    await user.click(screen.getByText("Invoices"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/invoices"));
    expect(await screen.findByText("Invoices")).toBeInTheDocument();
  });
```

- [ ] **Step 3: Run the frontend suite**

```
npx vitest run src/app-tauri
npx tsc -b --noEmit
```
Expected: all pass, clean.

- [ ] **Step 4: Seed a device code for the dev environment**

`src-tauri/src/bin/seed.rs` — add after the customer seed block:

```rust
// Sales/POS phase manual verification needs a claimed device code so
// PosPage's invoice numbering doesn't fall back to "X" on a fresh seed --
// mirrors do_claim_device_code's own "first unclaimed letter wins" logic,
// but seeded directly since this binary never goes through the Tauri IPC layer.
sqlx::query("INSERT INTO devices (code) VALUES ('A') ON CONFLICT (code) DO NOTHING")
    .execute(&pool)
    .await
    .expect("insert seed device code");
println!("Seeded device code \"A\"");
```

- [ ] **Step 5: Full verification sweep**

```
npx tsc -b --noEmit
npm test
cd src-tauri && cargo test
cd .. && npm run desktop:dev
```
Manually confirm (real human, real window — matching this project's established honesty discipline about the GUI-automation gap): the POS and Invoices nav buttons appear, adding a product to the cart and completing a cash sale succeeds and redirects to Invoices showing the new invoice, and a credit sale correctly shows an increased customer balance on the Customers page afterward.

- [ ] **Step 6: Commit**

```bash
git add src/app-tauri/TauriLayout.tsx src/app-tauri/TauriApp.tsx src/app-tauri/TauriApp.test.tsx src-tauri/src/bin/seed.rs
git commit -m "feat(desktop): wire POS and Invoices into the Tauri router, seed a device code"
```

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review (most capable model — this phase touches money, stock, and sync idempotency, same bar as Phase 2b's final review) before considering this plan complete. Specifically re-verify, across task boundaries:
- The `balance_delta` marker-source branching in `push_balance_delta` (Task 5) never allows a payload with BOTH `paymentId` and `saleId` to silently prefer one over the other without at least being deterministic and documented.
- `do_commit_sale`'s preflight existence checks (customer, every line's product) all happen before ANY write in the transaction — a failure partway through must never leave a partial sale.
- The ledger amount-vs-balance asymmetry (full grand total vs. only the unpaid balance) is deliberate and matches the real app, not an accidental bug introduced during the port.
- `sale_lines` are never independently synced (no separate outbox entries, no separate pull) — verify `push_sale_upsert`/`pull_sales` are the only paths that ever touch that table remotely.
