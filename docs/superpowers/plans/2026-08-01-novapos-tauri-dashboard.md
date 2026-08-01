# Dashboard Phase Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port the Dashboard page to the Tauri desktop app, building the real maintained `summaries` aggregate table (parent + per-cashier + per-product child tables) that the Sales/POS phase deliberately deferred, so admin "today" stats are backed by the same architecture as the original Firestore app.

**Architecture:** `do_commit_sale` gains three more local increment-or-insert writes (day/cashier/product aggregates) plus one more outbox entry per sale, using SQLite/Postgres's native `INSERT ... ON CONFLICT DO UPDATE SET x = x + excluded.x` upsert-increment syntax. Sync gains a `push_summary_delta` (idempotent via a new `sales.applied_to_summary` marker) and a `pull_summaries` (overwrite semantics — pulling an aggregate is not itself an increment, unlike every other pull in this codebase so far).

**Tech Stack:** Tauri 2, Rust, sqlx (SQLite local + Postgres remote), React, react-router-dom, Vitest/RTL, TanStack Query.

## Global Constraints

- Zero modifications to reused feature files: `src/features/dashboard/*`, `src/features/reports/reportMath.ts`.
- No Reports UI is wired in this phase (`src/features/reports/ReportsPage.tsx` stays unrouted) — only `mergeSummaries` is reused, since `DashboardPage.tsx` already imports it directly.
- Every local write that touches more than one table happens inside one `sqlx::Transaction`, with outbox entries enqueued in the SAME transaction (established pattern, `src-tauri/src/commands/sync.rs:16-34`).
- `date_key` (the `summaries` primary key, format `YYMMDD`) MUST be computed from **local** device time (`chrono::Local::now()`), not UTC — it is a calendar-day bucket meant to match `DashboardPage.tsx`'s own `dateKey(new Date())` (local-time `Date` getters), not an absolute instant. Every other `date`/`updated_at` field in this codebase uses UTC deliberately (absolute instants, timezone-independent); `date_key` is the one exception, and mixing this up would make "today" on the Dashboard silently disagree with which day a sale's summary landed in near a local midnight.
- A regular field-edit outbox payload must never carry a value only a delta-op may change — re-verify for the new `summary_delta` payload (nothing else may ever write directly to `summaries`/`summary_by_cashier`/`summary_by_product`).
- New Postgres migrations go in `src-tauri/migrations/postgres/`, new SQLite migrations in `src-tauri/migrations/sqlite/` — append-only numbered files, never edit an existing one. Current tips: `postgres/0007_sales.sql`, `sqlite/0008_sales.sql`.
- Tauri command parameter names are plain Rust snake_case; the IPC layer auto-converts to/from camelCase JS keys automatically.

---

## Task 1: Migrations — `summaries`, `summary_by_cashier`, `summary_by_product` tables

**Files:**
- Create: `src-tauri/migrations/postgres/0008_summaries.sql`
- Create: `src-tauri/migrations/sqlite/0009_summaries.sql`
- Modify: `src-tauri/src/db.rs` (four existing table-list regression tests)

**Interfaces:**
- Produces: `summaries`, `summary_by_cashier`, `summary_by_product` tables (both databases), `sales.applied_to_summary` (Postgres-only idempotency marker column, mirroring `applied_to_balance`).

- [ ] **Step 1: Write the Postgres migration**

`src-tauri/migrations/postgres/0008_summaries.sql`:

```sql
CREATE TABLE summaries (
  date_key text PRIMARY KEY,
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
  cashier_id uuid NOT NULL REFERENCES users(id),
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

-- Server-side idempotency marker for the summary_delta push path, mirroring
-- sales.applied_to_balance exactly (see migrations/postgres/0007_sales.sql).
-- Every sale gets exactly one summary_delta outbox entry, so this is a valid
-- one-shot marker regardless of whether the sale also produced a
-- balance_delta (a fully-paid sale still affects the day's totals).
ALTER TABLE sales ADD COLUMN applied_to_summary boolean NOT NULL DEFAULT false;
```

- [ ] **Step 2: Write the SQLite migration**

`src-tauri/migrations/sqlite/0009_summaries.sql`:

```sql
CREATE TABLE summaries (
  date_key text PRIMARY KEY,
  sales_count integer NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  net_cents integer NOT NULL DEFAULT 0,
  cost_cents integer NOT NULL DEFAULT 0,
  profit_cents integer NOT NULL DEFAULT 0,
  discount_cents integer NOT NULL DEFAULT 0,
  tax_cents integer NOT NULL DEFAULT 0
);

CREATE TABLE summary_by_cashier (
  date_key text NOT NULL,
  cashier_id text NOT NULL,
  count integer NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, cashier_id)
);

CREATE TABLE summary_by_product (
  date_key text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, product_id)
);

-- No applied_to_summary column here -- Postgres-only push-path concern,
-- same reasoning as sales.applied_to_balance's own SQLite omission.
```

- [ ] **Step 3: Update the four table-list regression tests**

`src-tauri/src/db.rs` — there are four tests asserting exact table lists (`migrations_create_the_expected_tables`, `local_migrations_include_customers_payments_and_ledger` — both SQLite; `remote_pool_migrates_the_expected_tables`, `remote_migrations_include_customers_payments_and_ledger` — both Postgres). Update BOTH SQLite lists to:

```rust
vec![
    "categories", "customers", "devices", "ledger", "outbox", "payments",
    "products", "sale_lines", "sales", "stock_movements", "summaries",
    "summary_by_cashier", "summary_by_product", "sync_state",
]
```

Update BOTH Postgres lists to:

```rust
vec![
    "categories", "customers", "devices", "ledger", "payments",
    "products", "sale_lines", "sales", "stock_movements", "summaries",
    "summary_by_cashier", "summary_by_product", "users",
]
```

- [ ] **Step 4: Run migrations and the updated tests**

```
cd src-tauri
cargo test db::tests -- --nocapture
```
Expected: 5 passed (all four table-list tests plus `migrations_leave_the_products_sku_index_in_place`). The Postgres-touching tests apply `0008_summaries.sql` to the shared dev database as a side effect (see the Sales/POS phase's Task 1 precedent for why no separate "apply migration" command exists).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/migrations/postgres/0008_summaries.sql src-tauri/migrations/sqlite/0009_summaries.sql src-tauri/src/db.rs
git commit -m "feat(desktop): add summaries, summary_by_cashier, summary_by_product tables"
```

---

## Task 2: `do_commit_sale` — write to the summaries aggregate

**Files:**
- Modify: `src-tauri/src/commands/sales.rs`

**Interfaces:**
- Consumes: nothing new (extends the existing, already-reviewed `do_commit_sale`).
- Produces: three new local writes + one new outbox entry per sale, consumed by Task 4's `push_summary_delta`.

- [ ] **Step 1: Write the failing tests**

Append to the existing `#[cfg(test)] mod tests { ... }` block in `src-tauri/src/commands/sales.rs`, after the existing `commit_sale_*` tests:

```rust
    #[tokio::test]
    async fn commit_sale_increments_todays_summary() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-SUM-1".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 2.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 1000, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1000,
            paid_cents: 1000, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();

        let today_key = crate::commands::sales::today_local_date_key();
        let (sales_count, revenue_cents, net_cents, cost_cents, profit_cents): (i64, i64, i64, i64, i64) =
            sqlx::query_as(
                "SELECT sales_count, revenue_cents, net_cents, cost_cents, profit_cents FROM summaries WHERE date_key = ?",
            )
            .bind(&today_key)
            .fetch_one(&pool)
            .await
            .unwrap();

        assert_eq!(sales_count, 1);
        assert_eq!(revenue_cents, 1000);
        assert_eq!(net_cents, 1000, "no discounts/tax on this sale, so net == subtotal");
        assert_eq!(cost_cents, 600, "2 units * 300 unit_cost_cents (line() helper's default)");
        assert_eq!(profit_cents, 400, "1000 net - 600 cost");
    }

    #[tokio::test]
    async fn commit_sale_two_sales_same_day_accumulate() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        for invoice_no in ["INV-SUM-A", "INV-SUM-B"] {
            do_commit_sale(&pool, CommitSaleInput {
                invoice_no: invoice_no.to_string(), sale_type: "retail".to_string(),
                customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
                lines: vec![line(&product_id, 1.0)],
                invoice_discount_kind: None, invoice_discount_value: None,
                subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
                tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
                paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
                cashier_id: "user-1".to_string(),
            }).await.unwrap();
        }

        let today_key = crate::commands::sales::today_local_date_key();
        let (sales_count, revenue_cents): (i64, i64) =
            sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = ?")
                .bind(&today_key)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(sales_count, 2);
        assert_eq!(revenue_cents, 1000);
    }

    #[tokio::test]
    async fn commit_sale_updates_per_cashier_and_per_product_summaries() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-SUM-C".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 3.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 1500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1500,
            paid_cents: 1500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "cashier-xyz".to_string(),
        }).await.unwrap();

        let today_key = crate::commands::sales::today_local_date_key();
        let (cashier_count, cashier_revenue): (i64, i64) = sqlx::query_as(
            "SELECT count, revenue_cents FROM summary_by_cashier WHERE date_key = ? AND cashier_id = ?",
        )
        .bind(&today_key)
        .bind("cashier-xyz")
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(cashier_count, 1);
        assert_eq!(cashier_revenue, 1500);

        let (product_qty, product_revenue): (f64, i64) = sqlx::query_as(
            "SELECT qty, revenue_cents FROM summary_by_product WHERE date_key = ? AND product_id = ?",
        )
        .bind(&today_key)
        .bind(&product_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(product_qty, 3.0);
        assert_eq!(product_revenue, 1500);
    }

    #[tokio::test]
    async fn commit_sale_enqueues_a_summary_delta_outbox_entry() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;

        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-SUM-D".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();

        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'summaries' AND op = 'summary_delta'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 1);
    }
```

- [ ] **Step 2: Run to verify failure**

```
cd src-tauri
cargo test commands::sales::tests::commit_sale_increments_todays_summary -- --nocapture
```
Expected: FAIL — `summaries` table has no local rows yet / `today_local_date_key` not defined.

- [ ] **Step 3: Add `today_local_date_key` and extend `do_commit_sale`**

Add near the top of `src-tauri/src/commands/sales.rs` (after the existing imports):

```rust
use chrono::Datelike;

// Mirrors src/domain/invoiceNumber.ts's dateKey() exactly: YYMMDD from LOCAL
// device time, not UTC. summaries.date_key is a calendar-day bucket meant to
// match DashboardPage.tsx's own `dateKey(new Date())` (local-time `Date`
// getters) -- every other date/updated_at field in this codebase is
// deliberately UTC (absolute instants), but a day-bucket key needs local-day
// semantics or "today" could silently land in the wrong bucket near a local
// midnight. pub(crate) so sync.rs's pull_summaries cursor logic (Task 4) can
// reuse the exact same format when comparing against pulled date_keys.
pub(crate) fn today_local_date_key() -> String {
    let now = chrono::Local::now();
    format!("{:02}{:02}{:02}", now.year() % 100, now.month(), now.day())
}
```

Inside `do_commit_sale`, add the following block right after the existing ledger `enqueue_outbox_tx` call (the last statement before `tx.commit()`):

```rust
    // Summary aggregate: every sale affects the day's totals regardless of
    // payment status (unlike balance_cents, which only increments for an
    // unpaid portion) -- matches the real commitSale's unconditional summary
    // write exactly (src/data/repositories/sales.ts).
    let date_key = today_local_date_key();
    let net_cents = input.subtotal_cents - input.discount_total_cents;
    let cost_cents: i64 = input.lines.iter().map(|l| (l.qty * l.unit_cost_cents as f64).round() as i64).sum();
    let profit_cents = net_cents - cost_cents;

    sqlx::query(
        "INSERT INTO summaries (date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents)
         VALUES (?, 1, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(date_key) DO UPDATE SET
           sales_count = sales_count + excluded.sales_count,
           revenue_cents = revenue_cents + excluded.revenue_cents,
           net_cents = net_cents + excluded.net_cents,
           cost_cents = cost_cents + excluded.cost_cents,
           profit_cents = profit_cents + excluded.profit_cents,
           discount_cents = discount_cents + excluded.discount_cents,
           tax_cents = tax_cents + excluded.tax_cents",
    )
    .bind(&date_key).bind(input.grand_total_cents).bind(net_cents).bind(cost_cents).bind(profit_cents)
    .bind(input.discount_total_cents).bind(input.tax_cents)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO summary_by_cashier (date_key, cashier_id, count, revenue_cents)
         VALUES (?, ?, 1, ?)
         ON CONFLICT(date_key, cashier_id) DO UPDATE SET
           count = count + excluded.count,
           revenue_cents = revenue_cents + excluded.revenue_cents",
    )
    .bind(&date_key).bind(&input.cashier_id).bind(input.grand_total_cents)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let mut product_deltas_json: Vec<serde_json::Value> = Vec::new();
    for l in &input.lines {
        let line_revenue_cents = (l.qty * l.unit_price_cents as f64).round() as i64;
        sqlx::query(
            "INSERT INTO summary_by_product (date_key, product_id, name, qty, revenue_cents)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(date_key, product_id) DO UPDATE SET
               qty = qty + excluded.qty,
               revenue_cents = revenue_cents + excluded.revenue_cents",
        )
        .bind(&date_key).bind(&l.product_id).bind(&l.name).bind(l.qty).bind(line_revenue_cents)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        product_deltas_json.push(json!({
            "productId": l.product_id, "name": l.name, "qtyDelta": l.qty, "revenueCentsDelta": line_revenue_cents,
        }));
    }

    // Enqueued LAST -- nothing depends on the summary existing remotely, and
    // the marker (sales.applied_to_summary) only needs THIS sale's own row,
    // which was already enqueued first at the top of this function.
    let summary_delta_payload = json!({
        "dateKey": date_key, "saleId": id,
        "salesCountDelta": 1, "revenueCentsDelta": input.grand_total_cents, "netCentsDelta": net_cents,
        "costCentsDelta": cost_cents, "profitCentsDelta": profit_cents,
        "discountCentsDelta": input.discount_total_cents, "taxCentsDelta": input.tax_cents,
        "cashierId": input.cashier_id, "cashierCountDelta": 1, "cashierRevenueCentsDelta": input.grand_total_cents,
        "products": product_deltas_json,
    });
    enqueue_outbox_tx(&mut tx, "summaries", "summary_delta", &date_key, &summary_delta_payload)
        .await.map_err(|e| e.to_string())?;
```

- [ ] **Step 4: Run the tests to verify they pass**

```
cd src-tauri
cargo test commands::sales::tests -- --nocapture
```
Expected: PASS (all prior tests plus these 4 new ones).

- [ ] **Step 5: Run the full suite to check for regressions**

```
cd src-tauri
cargo test --lib
```
Expected: no regressions.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sales.rs
git commit -m "feat(desktop): do_commit_sale writes to the summaries aggregate"
```

---

## Task 3: Read commands — `get_daily_summaries`, `get_my_sales_total`

**Files:**
- Modify: `src-tauri/src/commands/sales.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `pub(crate) async fn do_get_daily_summaries(pool, from_key: String, to_key: String) -> Result<Vec<DailySummary>, String>`, `pub(crate) async fn do_get_my_sales_total(pool, cashier_id: String, date_from: String, date_to: String) -> Result<(i64, i64), String>` — consumed by Task 6's TS repos.

- [ ] **Step 1: Add the `DailySummary` model**

Append to `src-tauri/src/models.rs`:

```rust
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CashierSummary {
    pub cashier_id: String,
    pub count: i64,
    pub revenue_cents: i64,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProductSummary {
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub revenue_cents: i64,
}

// Assembled in Rust from three tables (summaries + summary_by_cashier +
// summary_by_product), not a single FromRow -- mirrors SaleWithLines's own
// "not derived from one flat SQL row" shape. `byCashier`/`products` are
// arrays here (not the nested Record<id, ...> maps the TS DailySummaryDoc
// type uses) -- the TS repo layer (Task 6) converts array -> Record when
// building the DailySummaryDoc the real mergeSummaries()/DashboardPage.tsx
// already expect.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DailySummary {
    pub date_key: String,
    pub sales_count: i64,
    pub revenue_cents: i64,
    pub net_cents: i64,
    pub cost_cents: i64,
    pub profit_cents: i64,
    pub discount_cents: i64,
    pub tax_cents: i64,
    pub by_cashier: Vec<CashierSummary>,
    pub products: Vec<ProductSummary>,
}
```

- [ ] **Step 2: Write the failing tests**

Append to `sales.rs`'s existing test module:

```rust
    #[tokio::test]
    async fn get_daily_summaries_assembles_cashier_and_product_breakdowns() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;
        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: "INV-RANGE-1".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();

        let today_key = today_local_date_key();
        let days = do_get_daily_summaries(&pool, today_key.clone(), today_key.clone()).await.unwrap();

        assert_eq!(days.len(), 1);
        assert_eq!(days[0].sales_count, 1);
        assert_eq!(days[0].by_cashier.len(), 1);
        assert_eq!(days[0].by_cashier[0].cashier_id, "user-1");
        assert_eq!(days[0].products.len(), 1);
        assert_eq!(days[0].products[0].qty, 1.0);
    }

    #[tokio::test]
    async fn get_daily_summaries_returns_empty_for_a_day_with_no_sales() {
        let pool = setup_test_db().await;
        let days = do_get_daily_summaries(&pool, "990101".to_string(), "990101".to_string()).await.unwrap();
        assert!(days.is_empty());
    }

    #[tokio::test]
    async fn get_my_sales_total_sums_only_the_given_cashiers_sales_in_range() {
        let pool = setup_test_db().await;
        let (customer_id, product_id) = setup_customer_and_product(&pool).await;
        for (invoice_no, cashier) in [("INV-MINE-1", "cashier-a"), ("INV-MINE-2", "cashier-b")] {
            do_commit_sale(&pool, CommitSaleInput {
                invoice_no: invoice_no.to_string(), sale_type: "retail".to_string(),
                customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
                lines: vec![line(&product_id, 1.0)],
                invoice_discount_kind: None, invoice_discount_value: None,
                subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
                tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
                paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
                cashier_id: cashier.to_string(),
            }).await.unwrap();
        }

        let (count, revenue) = do_get_my_sales_total(
            &pool, "cashier-a".to_string(), "2020-01-01T00:00:00Z".to_string(), "2099-01-01T00:00:00Z".to_string(),
        ).await.unwrap();

        assert_eq!(count, 1);
        assert_eq!(revenue, 500);
    }
```

- [ ] **Step 3: Run to verify failure**

```
cd src-tauri
cargo test commands::sales::tests::get_daily_summaries -- --nocapture
```
Expected: FAIL — functions not defined.

- [ ] **Step 4: Implement**

Add to `src-tauri/src/commands/sales.rs`:

```rust
use crate::models::{CashierSummary, DailySummary, ProductSummary};

pub(crate) async fn do_get_daily_summaries(
    pool: &SqlitePool,
    from_key: String,
    to_key: String,
) -> Result<Vec<DailySummary>, String> {
    #[derive(sqlx::FromRow)]
    struct SummaryRow {
        date_key: String,
        sales_count: i64,
        revenue_cents: i64,
        net_cents: i64,
        cost_cents: i64,
        profit_cents: i64,
        discount_cents: i64,
        tax_cents: i64,
    }
    let rows: Vec<SummaryRow> = sqlx::query_as(
        "SELECT date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents
         FROM summaries WHERE date_key >= ? AND date_key <= ? ORDER BY date_key",
    )
    .bind(&from_key).bind(&to_key)
    .fetch_all(pool).await.map_err(|e| e.to_string())?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let by_cashier: Vec<CashierSummary> = sqlx::query_as::<_, (String, i64, i64)>(
            "SELECT cashier_id, count, revenue_cents FROM summary_by_cashier WHERE date_key = ?",
        )
        .bind(&r.date_key)
        .fetch_all(pool).await.map_err(|e| e.to_string())?
        .into_iter()
        .map(|(cashier_id, count, revenue_cents)| CashierSummary { cashier_id, count, revenue_cents })
        .collect();

        let products: Vec<ProductSummary> = sqlx::query_as::<_, (String, String, f64, i64)>(
            "SELECT product_id, name, qty, revenue_cents FROM summary_by_product WHERE date_key = ?",
        )
        .bind(&r.date_key)
        .fetch_all(pool).await.map_err(|e| e.to_string())?
        .into_iter()
        .map(|(product_id, name, qty, revenue_cents)| ProductSummary { product_id, name, qty, revenue_cents })
        .collect();

        out.push(DailySummary {
            date_key: r.date_key, sales_count: r.sales_count, revenue_cents: r.revenue_cents,
            net_cents: r.net_cents, cost_cents: r.cost_cents, profit_cents: r.profit_cents,
            discount_cents: r.discount_cents, tax_cents: r.tax_cents, by_cashier, products,
        });
    }
    Ok(out)
}

pub(crate) async fn do_get_my_sales_total(
    pool: &SqlitePool,
    cashier_id: String,
    date_from: String,
    date_to: String,
) -> Result<(i64, i64), String> {
    let (count, revenue): (i64, Option<i64>) = sqlx::query_as(
        "SELECT COUNT(*), SUM(grand_total_cents) FROM sales WHERE cashier_id = ? AND date >= ? AND date <= ?",
    )
    .bind(&cashier_id).bind(&date_from).bind(&date_to)
    .fetch_one(pool).await.map_err(|e| e.to_string())?;
    Ok((count, revenue.unwrap_or(0)))
}

#[tauri::command]
pub async fn get_daily_summaries(
    pool: State<'_, SqlitePool>,
    from_key: String,
    to_key: String,
) -> Result<Vec<DailySummary>, String> {
    do_get_daily_summaries(pool.inner(), from_key, to_key).await
}

#[tauri::command]
pub async fn get_my_sales_total(
    pool: State<'_, SqlitePool>,
    cashier_id: String,
    date_from: String,
    date_to: String,
) -> Result<(i64, i64), String> {
    do_get_my_sales_total(pool.inner(), cashier_id, date_from, date_to).await
}
```

- [ ] **Step 5: Run tests**

```
cd src-tauri
cargo test commands::sales::tests -- --nocapture
```
Expected: PASS.

- [ ] **Step 6: Register the commands**

`src-tauri/src/lib.rs` — add after `commands::devices::claim_device_code,`:
```rust
commands::sales::get_daily_summaries,
commands::sales::get_my_sales_total,
```

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/commands/sales.rs src-tauri/src/models.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): get_daily_summaries and get_my_sales_total read commands"
```

---

## Task 4: Sync — `push_summary_delta`, `pull_summaries`

**Files:**
- Modify: `src-tauri/src/commands/sync.rs`

**Interfaces:**
- Consumes: `crate::commands::sales::today_local_date_key` (Task 2).
- Produces: `push_summary_delta`, `pull_summaries` registered into `do_drain_and_push`/`do_pull_and_apply`.

- [ ] **Step 1: Add `push_summary_delta`**

Add after `push_sale_upsert` in `src-tauri/src/commands/sync.rs`:

```rust
// Idempotency marker: sales.applied_to_summary (mirrors sales.applied_to_balance's
// two-CTE mark-then-conditionally-update shape), but here THREE tables get
// incremented in one push (summaries, summary_by_cashier, one row per product
// line in summary_by_product) instead of one -- all inside a single Postgres
// transaction, wrapped in the SAME marking check so a re-delivered outbox
// entry can't double-apply any of the three.
async fn push_summary_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let date_key = payload["dateKey"].as_str().ok_or_else(|| "summary_delta payload missing dateKey".to_string())?;
    let sale_id = payload["saleId"].as_str().ok_or_else(|| "summary_delta payload missing saleId".to_string())?;
    let sales_count_delta = payload["salesCountDelta"].as_i64().ok_or_else(|| "summary_delta payload missing salesCountDelta".to_string())?;
    let revenue_cents_delta = payload["revenueCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing revenueCentsDelta".to_string())?;
    let net_cents_delta = payload["netCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing netCentsDelta".to_string())?;
    let cost_cents_delta = payload["costCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing costCentsDelta".to_string())?;
    let profit_cents_delta = payload["profitCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing profitCentsDelta".to_string())?;
    let discount_cents_delta = payload["discountCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing discountCentsDelta".to_string())?;
    let tax_cents_delta = payload["taxCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing taxCentsDelta".to_string())?;
    let cashier_id = payload["cashierId"].as_str().ok_or_else(|| "summary_delta payload missing cashierId".to_string())?;
    let cashier_count_delta = payload["cashierCountDelta"].as_i64().ok_or_else(|| "summary_delta payload missing cashierCountDelta".to_string())?;
    let cashier_revenue_cents_delta = payload["cashierRevenueCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing cashierRevenueCentsDelta".to_string())?;
    let products = payload["products"].as_array().ok_or_else(|| "summary_delta payload missing products".to_string())?;

    let (marked_count,): (i64,) = sqlx::query_as(
        "WITH marked AS (
           UPDATE sales SET applied_to_summary = true
           WHERE id = $1::uuid AND applied_to_summary = false
           RETURNING 1
         )
         SELECT (SELECT COUNT(*) FROM marked)::bigint",
    )
    .bind(sale_id)
    .fetch_one(remote)
    .await
    .map_err(|e| e.to_string())?;

    if marked_count == 0 {
        return Ok(()); // already applied -- safe no-op, matches push_stock_delta's legacy-fallback-free redelivery handling
    }

    let mut tx = remote.begin().await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO summaries (date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (date_key) DO UPDATE SET
           sales_count = sales_count + excluded.sales_count,
           revenue_cents = revenue_cents + excluded.revenue_cents,
           net_cents = net_cents + excluded.net_cents,
           cost_cents = cost_cents + excluded.cost_cents,
           profit_cents = profit_cents + excluded.profit_cents,
           discount_cents = discount_cents + excluded.discount_cents,
           tax_cents = tax_cents + excluded.tax_cents",
    )
    .bind(date_key).bind(sales_count_delta as i32).bind(revenue_cents_delta as i32).bind(net_cents_delta as i32)
    .bind(cost_cents_delta as i32).bind(profit_cents_delta as i32).bind(discount_cents_delta as i32).bind(tax_cents_delta as i32)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO summary_by_cashier (date_key, cashier_id, count, revenue_cents)
         VALUES ($1, $2::uuid, $3, $4)
         ON CONFLICT (date_key, cashier_id) DO UPDATE SET
           count = count + excluded.count,
           revenue_cents = revenue_cents + excluded.revenue_cents",
    )
    .bind(date_key).bind(cashier_id).bind(cashier_count_delta as i32).bind(cashier_revenue_cents_delta as i32)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    for p in products {
        let product_id = p["productId"].as_str().ok_or_else(|| "summary_delta product missing productId".to_string())?;
        let name = p["name"].as_str().ok_or_else(|| "summary_delta product missing name".to_string())?;
        let qty_delta = p["qtyDelta"].as_f64().ok_or_else(|| "summary_delta product missing qtyDelta".to_string())?;
        let revenue_cents_delta = p["revenueCentsDelta"].as_i64().ok_or_else(|| "summary_delta product missing revenueCentsDelta".to_string())?;

        sqlx::query(
            "INSERT INTO summary_by_product (date_key, product_id, name, qty, revenue_cents)
             VALUES ($1, $2::uuid, $3, $4, $5)
             ON CONFLICT (date_key, product_id) DO UPDATE SET
               qty = qty + excluded.qty,
               revenue_cents = revenue_cents + excluded.revenue_cents",
        )
        .bind(date_key).bind(product_id).bind(name).bind(qty_delta).bind(revenue_cents_delta as i32)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}
```

- [ ] **Step 2: Add `pull_summaries`**

Add near `pull_sales`, plus a new cursor constant at the top of the file (`const SUMMARIES_CURSOR_KEY: &str = "summaries_last_pulled_date_key";`):

```rust
// UNLIKE every other pull_* in this file, this is not last-write-wins on a
// per-row updated_at, and not append-only insert-if-absent either --
// summaries/summary_by_cashier/summary_by_product are mutable AGGREGATES
// whose current value is already the authoritative total (every write to
// them is itself an increment, never a plain field edit -- see
// push_summary_delta). Pulling one just means overwriting the local row with
// the remote row's current totals verbatim. Cursor is date_key itself (a
// small, sparse space -- at most one row per calendar day), not a timestamp:
// today's row is always re-pulled every sync (cheap, matches the real
// Firestore summaries/{YYMMDD}-doc-per-day design the same way).
async fn pull_summaries(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SUMMARIES_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since_key = cursor.map(|(v,)| v).unwrap_or_else(|| "000000".to_string());

    #[derive(sqlx::FromRow)]
    struct RemoteSummaryRow {
        date_key: String,
        sales_count: i32,
        revenue_cents: i32,
        net_cents: i32,
        cost_cents: i32,
        profit_cents: i32,
        discount_cents: i32,
        tax_cents: i32,
    }
    let rows: Vec<RemoteSummaryRow> = sqlx::query_as(
        "SELECT date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents
         FROM summaries WHERE date_key >= $1 ORDER BY date_key",
    )
    .bind(&since_key)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest_key = since_key.clone();
    for row in &rows {
        if row.date_key > latest_key {
            latest_key = row.date_key.clone();
        }

        sqlx::query(
            "INSERT INTO summaries (date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(date_key) DO UPDATE SET
               sales_count = excluded.sales_count, revenue_cents = excluded.revenue_cents,
               net_cents = excluded.net_cents, cost_cents = excluded.cost_cents,
               profit_cents = excluded.profit_cents, discount_cents = excluded.discount_cents,
               tax_cents = excluded.tax_cents",
        )
        .bind(&row.date_key).bind(row.sales_count as i64).bind(row.revenue_cents as i64).bind(row.net_cents as i64)
        .bind(row.cost_cents as i64).bind(row.profit_cents as i64).bind(row.discount_cents as i64).bind(row.tax_cents as i64)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        let cashiers: Vec<(String, i32, i32)> = sqlx::query_as(
            "SELECT cashier_id::text, count, revenue_cents FROM summary_by_cashier WHERE date_key = $1",
        )
        .bind(&row.date_key)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;
        for (cashier_id, count, revenue_cents) in cashiers {
            sqlx::query(
                "INSERT INTO summary_by_cashier (date_key, cashier_id, count, revenue_cents) VALUES (?, ?, ?, ?)
                 ON CONFLICT(date_key, cashier_id) DO UPDATE SET count = excluded.count, revenue_cents = excluded.revenue_cents",
            )
            .bind(&row.date_key).bind(&cashier_id).bind(count as i64).bind(revenue_cents as i64)
            .execute(local).await.map_err(|e| e.to_string())?;
        }

        let products: Vec<(String, String, f64, i32)> = sqlx::query_as(
            "SELECT product_id::text, name, qty, revenue_cents FROM summary_by_product WHERE date_key = $1",
        )
        .bind(&row.date_key)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;
        for (product_id, name, qty, revenue_cents) in products {
            sqlx::query(
                "INSERT INTO summary_by_product (date_key, product_id, name, qty, revenue_cents) VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(date_key, product_id) DO UPDATE SET name = excluded.name, qty = excluded.qty, revenue_cents = excluded.revenue_cents",
            )
            .bind(&row.date_key).bind(&product_id).bind(&name).bind(qty).bind(revenue_cents as i64)
            .execute(local).await.map_err(|e| e.to_string())?;
        }

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SUMMARIES_CURSOR_KEY)
        .bind(&latest_key)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
```

- [ ] **Step 3: Wire the new dispatch entries**

In `do_drain_and_push`'s match statement, add after `("sales", "upsert") => push_sale_upsert(...)`:
```rust
("summaries", "summary_delta") => push_summary_delta(remote, &payload).await,
```

In `do_pull_and_apply`, add after `total_applied += pull_sales(local, remote).await?;`:
```rust
total_applied += pull_summaries(local, remote).await?;
```

- [ ] **Step 4: Run existing sync tests to check nothing regressed**

```
cd src-tauri
cargo test commands::sync -- --nocapture --test-threads=1
```
Expected: all prior sync tests still pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync.rs
git commit -m "feat(desktop): sync summaries (push_summary_delta, pull_summaries)"
```

---

## Task 5: Idempotency + two-device regression tests for `summary_delta`

**Files:**
- Modify: `src-tauri/src/commands/sync.rs` (append to `#[cfg(test)] mod sync_tests`)

**Interfaces:**
- Consumes: `do_commit_sale` (Task 2), `do_drain_and_push`/`do_pull_and_apply` (existing + Task 4).

Dedicated task for the highest-risk area again, matching the Sales/POS phase's Task 6 precedent (which caught a genuine `::uuid`-cast production bug in `pull_sales` purely by writing the pull test this phase would otherwise have skipped).

- [ ] **Step 1: Write the tests**

Append to `sync_tests`:

```rust
    async fn cleanup_summaries(pool: &PgPool) {
        sqlx::query("DELETE FROM summary_by_product").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM summary_by_cashier").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM summaries").execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn commit_sale_end_to_end_drain_actually_updates_the_remote_summary() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "summary-e2e@example.com").await;

        let customer = crate::commands::customers::do_create_customer(
            &local, "Summary Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "Summary Product".to_string(), "SKU-SUM-E2E".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-SUM-E2E".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Summary Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Summary Product".to_string(), qty: 2.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 400, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 400,
            paid_cents: 400, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        do_drain_and_push(&local, &remote).await.unwrap();

        let today_key = crate::commands::sales::today_local_date_key();
        let (remote_sales_count, remote_revenue): (i32, i32) =
            sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = $1")
                .bind(&today_key)
                .fetch_one(&remote)
                .await
                .unwrap();
        assert_eq!(remote_sales_count, 1);
        assert_eq!(remote_revenue, 400);

        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    #[tokio::test]
    async fn two_devices_committing_sales_the_same_day_both_land_in_the_shared_summary() {
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "two-device-summary@example.com").await;

        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Shared Summary Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Shared Summary Product".to_string(), "SKU-SUM-SHARED".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5.0, 100.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();
        do_pull_and_apply(&device_b, &remote).await.unwrap();

        for (device, invoice_no) in [(&device_a, "INV-SUM-A"), (&device_b, "INV-SUM-B")] {
            crate::commands::sales::do_commit_sale(device, crate::commands::sales::CommitSaleInput {
                invoice_no: invoice_no.to_string(), sale_type: "retail".to_string(),
                customer_id: Some(customer.id.clone()), customer_name: Some("Shared Summary Customer".to_string()),
                lines: vec![crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(), name: "Shared Summary Product".to_string(), qty: 1.0,
                    unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
                }],
                invoice_discount_kind: None, invoice_discount_value: None,
                subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
                tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
                paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
                cashier_id: user_id.clone(),
            }).await.unwrap();
        }

        // Push B first, then A -- order must not matter for a commutative delta.
        do_drain_and_push(&device_b, &remote).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        let today_key = crate::commands::sales::today_local_date_key();
        let (remote_sales_count, remote_revenue): (i32, i32) =
            sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = $1")
                .bind(&today_key)
                .fetch_one(&remote)
                .await
                .unwrap();
        assert_eq!(remote_sales_count, 2, "both devices' sales must be counted, regardless of push order");
        assert_eq!(remote_revenue, 400);

        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_summary_and_its_breakdowns_into_local_sqlite() {
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "pull-summary@example.com").await;

        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Pull Summary Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Pull Summary Product".to_string(), "SKU-SUM-PULL".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-SUM-PULL".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Pull Summary Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Pull Summary Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        // device_b never commits or pushes anything -- pure pull.
        let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
        assert!(applied > 0);

        let today_key = crate::commands::sales::today_local_date_key();
        let (local_sales_count,): (i64,) =
            sqlx::query_as("SELECT sales_count FROM summaries WHERE date_key = ?")
                .bind(&today_key)
                .fetch_one(&device_b)
                .await
                .unwrap();
        assert_eq!(local_sales_count, 1);

        let (local_cashier_count,): (i64,) = sqlx::query_as(
            "SELECT count FROM summary_by_cashier WHERE date_key = ? AND cashier_id = ?",
        )
        .bind(&today_key)
        .bind(&user_id)
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_cashier_count, 1);

        let (local_product_qty,): (f64,) = sqlx::query_as(
            "SELECT qty FROM summary_by_product WHERE date_key = ? AND product_id = ?",
        )
        .bind(&today_key)
        .bind(&product.id)
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_product_qty, 1.0);

        cleanup_summaries(&remote).await;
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
Expected: PASS.

- [ ] **Step 3: Prove the first test is a genuine regression test**

Temporarily comment out the `enqueue_outbox_tx(&mut tx, "summaries", "summary_delta", ...)` call in `do_commit_sale` (Task 2), re-run `commit_sale_end_to_end_drain_actually_updates_the_remote_summary` alone, confirm it FAILS. Restore via `git checkout -- src-tauri/src/commands/sales.rs`, confirm it passes again.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/commands/sync.rs
git commit -m "test(desktop): end-to-end + two-device + pull regression tests for summary_delta"
```

---

## Task 6: TS repos — `summaries.ts`, extend `sales.ts` with `getMySalesTotal`

**Files:**
- Create: `src/data/repositories-tauri/summaries.ts`
- Modify: `src/data/repositories-tauri/sales.ts`
- Modify: `vite.config.ts`

**Interfaces:**
- Consumes: `get_daily_summaries`, `get_my_sales_total` Tauri commands (Task 3).
- Produces: `summariesRepo.getRange` matching the real repo's interface, `salesRepo.getMySalesTotal` matching `DashboardPage.tsx`'s call exactly.

- [ ] **Step 1: `src/data/repositories-tauri/summaries.ts`**

```ts
import { invoke } from "@tauri-apps/api/core";
import type { DailySummaryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

interface CashierSummaryRow {
  cashierId: string;
  count: number;
  revenueCents: number;
}
interface ProductSummaryRow {
  productId: string;
  name: string;
  qty: number;
  revenueCents: number;
}
interface DailySummaryRustRow {
  dateKey: string;
  salesCount: number;
  revenueCents: number;
  netCents: number;
  costCents: number;
  profitCents: number;
  discountCents: number;
  taxCents: number;
  byCashier: CashierSummaryRow[];
  products: ProductSummaryRow[];
}

// Rust returns byCashier/products as arrays (no ordering/dedup ambiguity
// concerns in Rust); the real DailySummaryDoc type expects nested
// Record<id, {...}> maps (mirroring Firestore's native map-field shape) --
// converted here, once, at the repo boundary.
function toDoc(row: DailySummaryRustRow): WithId<DailySummaryDoc> {
  return {
    id: row.dateKey,
    salesCount: row.salesCount,
    revenueCents: row.revenueCents,
    netCents: row.netCents,
    costCents: row.costCents,
    profitCents: row.profitCents,
    discountCents: row.discountCents,
    taxCents: row.taxCents,
    byCashier: Object.fromEntries(
      row.byCashier.map((c) => [c.cashierId, { count: c.count, revenueCents: c.revenueCents }]),
    ),
    products: Object.fromEntries(
      row.products.map((p) => [p.productId, { name: p.name, qty: p.qty, revenueCents: p.revenueCents }]),
    ),
  };
}

export const summariesRepo = {
  async getRange(fromKey: string, toKey: string): Promise<WithId<DailySummaryDoc>[]> {
    const rows = await invoke<DailySummaryRustRow[]>("get_daily_summaries", { fromKey, toKey });
    return rows.map(toDoc);
  },
};
```

Before writing this, read `src/data/schemas.ts`'s `DailySummaryDoc` interface directly to confirm field names match exactly (it should — `salesCount`/`revenueCents`/`netCents`/`costCents`/`profitCents`/`discountCents`/`taxCents`/`byCashier`/`products` — but verify rather than assume, since this interface predates every Tauri phase and this plan's author read it from memory, not fresh).

- [ ] **Step 2: Extend `src/data/repositories-tauri/sales.ts`**

Add to the `salesRepo` object (after `get`, as the last method):

```ts
  async getMySalesTotal(
    cashierUid: string,
    dateFrom: string,
    dateTo: string,
  ): Promise<{ count: number; revenueCents: number }> {
    const [count, revenueCents] = await invoke<[number, number]>("get_my_sales_total", {
      cashierId: cashierUid,
      dateFrom,
      dateTo,
    });
    return { count, revenueCents };
  },
```

- [ ] **Step 3: Add the Vite alias**

`vite.config.ts` — inside the `isTauriTarget ? [...] : []` array, add (after the existing `@/data/repositories/users` entry):

```ts
// src/features/dashboard/DashboardPage.tsx (real, unmodified feature code)
// imports summariesRepo from this Firestore-backed path for its admin
// "today" stat cards -- same "zero changes to feature code" swap as every
// alias above, redirecting to the Tauri/SQLite-backed summaries repo instead.
{
  find: "@/data/repositories/summaries",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/summaries.ts"),
},
```

- [ ] **Step 4: Verify**

```
npx tsc -b --noEmit
npm test
```
Expected: `tsc` clean, no regressions.

- [ ] **Step 5: Commit**

```bash
git add src/data/repositories-tauri/summaries.ts src/data/repositories-tauri/sales.ts vite.config.ts
git commit -m "feat(desktop): Tauri-backed summariesRepo, salesRepo.getMySalesTotal"
```

---

## Task 7: Router wiring, frontend tests, manual verify

**Files:**
- Modify: `src/app-tauri/TauriLayout.tsx`
- Modify: `src/app-tauri/TauriApp.tsx`
- Modify: `src/app-tauri/TauriApp.test.tsx`

**Interfaces:**
- Consumes: `summariesRepo`/`salesRepo.getMySalesTotal` (Task 6), `DashboardPage`/`StatCard`/`LowStockList` (real, unmodified).

- [ ] **Step 1: Add the route and nav button, change the index redirect**

`src/app-tauri/TauriLayout.tsx` — extend `TAURI_ROUTES`, adding Dashboard FIRST (matching the real app's nav order, where Dashboard is the landing page):

```ts
const TAURI_ROUTES = [
  { path: "/dashboard", label: "Dashboard" },
  { path: "/categories", label: "Categories" },
  { path: "/products", label: "Products" },
  { path: "/customers", label: "Customers" },
  { path: "/pos", label: "POS" },
  { path: "/invoices", label: "Invoices" },
] as const;
```

`src/app-tauri/TauriApp.tsx` — add the import and route, and change the index redirect target:

```ts
import DashboardPage from "@/features/dashboard/DashboardPage";
```
Inside `tauriRoutes`'s `children` array, change:
```ts
{ index: true, element: <Navigate to="/categories" replace /> },
```
to:
```ts
{ index: true, element: <Navigate to="/dashboard" replace /> },
```
and add, as the first entry in `children` (before `/categories`):
```ts
{ path: "/dashboard", element: <DashboardPage /> },
```

- [ ] **Step 2: Extend `TauriApp.test.tsx`**

Add a new mock after the existing `@/data/repositories/users` mock:
```ts
vi.mock("@/data/repositories/summaries", async () => await import("@/data/repositories-tauri/summaries"));
```

Change the FIRST test's expectations, since the index route now redirects to `/dashboard` instead of `/categories` — read the current file first (it renders at `"/categories"` directly in the first test, which doesn't depend on the index redirect at all, so that test is unaffected; only a render at `"/"` would be). Add one new test:

```tsx
  it("navigates to Dashboard and the index route redirects there", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));
    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
  });
```

Note: `DashboardPage.tsx` calls `productsRepo.listPage({ maxStock: 10 }, undefined, 20)` for its low-stock card, and `customersRepo.getTotalDues()` — both already mocked via the existing `@/data/repositories/products`/`@/data/repositories/customers` mocks in this file. Confirmed the exact Tauri command names by reading `src/data/repositories-tauri/products.ts`/`customers.ts` directly: `listPage` invokes `"list_products"` (already handled by the test's `invokeMock` case above), `getTotalDues` invokes `"get_total_dues"` (also already included above) — no further `invokeMock` cases are needed beyond what Step 2's code block already has.

- [ ] **Step 3: Run the frontend suite**

```
npx vitest run src/app-tauri
npx tsc -b --noEmit
npm test
```
Expected: all pass, clean.

- [ ] **Step 4: Full verification sweep**

```
npx tsc -b --noEmit
npm test
cd src-tauri && cargo test --lib
cd .. && npm run desktop:dev
```
Manually confirm (real human, real window, matching this project's established honesty discipline): the app now opens to Dashboard by default, the admin stat cards show real numbers after a sale is committed via POS, and the low-stock list matches what Products shows.

- [ ] **Step 5: Commit**

```bash
git add src/app-tauri/TauriLayout.tsx src/app-tauri/TauriApp.tsx src/app-tauri/TauriApp.test.tsx
git commit -m "feat(desktop): wire Dashboard into the Tauri router as the new landing page"
```

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review (most capable model — this phase touches `do_commit_sale` again, a money-critical function, plus a new multi-table aggregate sync path) before considering this plan complete. Specifically re-verify, across task boundaries:
- `date_key` is computed identically (local time, `YYMMDD`) everywhere it's used — `do_commit_sale`'s write, `pull_summaries`'s cursor comparisons, and the frontend's own `dateKey(new Date())` — a mismatch anywhere in this chain would make "today" silently disagree between admin's Dashboard and the actual data.
- `push_summary_delta`'s three-table transaction and its idempotency marker check happen in the correct order (marker check first, as a fast no-op path for redelivery, before opening the transaction at all).
- No other outbox entry or dispatch-table arm was disturbed by these changes.
- The extended `do_commit_sale` still passes every one of its Sales/POS-phase tests (money invariant, line-id consistency, empty-lines/unknown-product rejection) — this task added new local writes to an already-reviewed, money-critical function, so regression risk here is real, not hypothetical.
