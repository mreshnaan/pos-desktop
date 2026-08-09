# Quotation Documents Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a tracked "Quotation" document type — product-catalog-based, own page, own PDF (reusing the existing 9 invoice templates), convertible into a real POS sale.

**Architecture:** Mirrors the existing `Sale`/`sales` architecture end to end (schema, repo, sync, PDF) but strips everything payment/stock-related: no `paid_cents`/`balance_cents`/`payment_method`, no stock deduction, no ledger/summary writes. A `documentType: "invoice" | "quotation"` parameter threads through the existing PDF template pipeline so all 9 templates render "QUOTATION" instead of "INVOICE" and correctly omit payment rows, with zero new templates.

**Tech Stack:** Same as the rest of novapos — Tauri/Rust + SQLite (local) + Postgres (sync) on the backend, React + TanStack Query + Zod + pdfmake on the frontend.

## Global Constraints

- Quote line items reference an existing `Product` only — no freeform/custom line items (per the approved design spec).
- Lifecycle is `open` → `converted` only. `"expired"` is a derived, never-persisted display state (`status === "open" && expiresAt < today`).
- Quotations page is its own nav item, own list, own create dialog — not folded into Invoices or POS.
- Accessible to everyone (cashier + admin), not admin-gated.
- `type: "retail" | "wholesale"` on every quotation, derived from the attached customer exactly like POS (`customer?.type ?? "retail"`) — this selects which product price (`retailPriceCents` vs `wholesalePriceCents`) gets quoted.
- Quote numbering reuses `formatInvoiceNo`/`nextDeviceSeq` from `src/domain/invoiceNumber.ts` with its own separate localStorage sequence key (`novapos.deviceSeqQuote`), so it never shares state with the invoice sequence counter.
- PDF: all 9 existing templates gain a `documentType` parameter; no new template, no new font, no new Settings picker beyond two new prefix/validity fields.
- Convert-to-sale: `/pos?fromQuotation=<id>` pre-fills POS's cart (same query-param handoff pattern as `?justSold=` on Invoices); the sale is completed through POS's real, unmodified `commit_sale` path; only after that succeeds does a separate `convert_quotation_to_sale` command flip the quote's status.
- Full spec: `docs/superpowers/specs/2026-08-09-quotation-documents-design.md`.

---

### Task 1: Backend data model — migrations

**Files:**
- Create: `src-tauri/migrations/sqlite/0020_quotations.sql`
- Create: `src-tauri/migrations/postgres/0017_quotations.sql`
- Modify: `src-tauri/src/db_test.rs`

**Interfaces:**
- Produces: `quotations` table (columns: `id, quote_no, customer_id, customer_name, type, subtotal_cents, line_discount_cents, invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, status, expires_at, converted_sale_id, created_by, date, updated_at` — SQLite; Postgres adds `applied_to_balance`-style bookkeeping is NOT needed here, there is no balance) and `quotation_lines` table (`id, quotation_id, product_id, name, qty, unit_price_cents, discount_kind, discount_value`), used by every later task.

- [ ] **Step 1: Write the SQLite migration**

Create `src-tauri/migrations/sqlite/0020_quotations.sql`. Matches `sales`/`sale_lines`'s existing SQLite shape exactly (plain `text` columns, no `REFERENCES` — this codebase's SQLite tables never declare FKs, see `0008_sales.sql`):

```sql
CREATE TABLE quotations (
  id text PRIMARY KEY,
  quote_no text NOT NULL,
  customer_id text,
  customer_name text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct real,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  status text NOT NULL CHECK (status IN ('open', 'converted')) DEFAULT 'open',
  expires_at text NOT NULL,
  converted_sale_id text,
  created_by text NOT NULL,
  date text NOT NULL,
  updated_at text NOT NULL
);

CREATE TABLE quotation_lines (
  id text PRIMARY KEY,
  quotation_id text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL,
  unit_price_cents integer NOT NULL,
  discount_kind text,
  discount_value real
);
```

- [ ] **Step 2: Write the Postgres migration**

Create `src-tauri/migrations/postgres/0017_quotations.sql`. Matches `sales`/`sale_lines`'s Postgres shape (real FKs, `uuid` ids). `converted_sale_id` is `DEFERRABLE INITIALLY DEFERRED` per the design spec — not strictly required by this task's own push ordering (the quotation's own row always pushes before its later "convert" update, see Task 3), but matches this schema's existing convention for any FK that could plausibly be touched by a pull landing rows out of dependency order:

```sql
CREATE TABLE quotations (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  quote_no text NOT NULL,
  customer_id uuid REFERENCES customers(id),
  customer_name text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct double precision,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  status text NOT NULL CHECK (status IN ('open', 'converted')) DEFAULT 'open',
  expires_at timestamptz NOT NULL,
  converted_sale_id uuid REFERENCES sales(id) DEFERRABLE INITIALLY DEFERRED,
  created_by uuid NOT NULL REFERENCES users(id),
  date timestamptz NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE quotation_lines (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  quotation_id uuid NOT NULL REFERENCES quotations(id),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL,
  unit_price_cents integer NOT NULL,
  discount_kind text CHECK (discount_kind IN ('percent', 'fixed')),
  discount_value double precision
);
```

- [ ] **Step 3: Update the four migration table-list tests**

In `src-tauri/src/db_test.rs`, add `"quotation_lines"` and `"quotations"` (alphabetically sorted, matching the existing `ORDER BY name`/`ORDER BY tablename` in each query) to all four `assert_eq!` table-name vectors: `migrations_create_the_expected_tables` (line ~18), `remote_pool_migrates_the_expected_tables` (line ~64), `local_migrations_include_customers_payments_and_ledger` (line ~85), and `remote_migrations_include_customers_payments_and_ledger` (further down the file — search for the same vector shape). For example, `migrations_create_the_expected_tables` becomes:

```rust
    assert_eq!(
        names,
        vec![
            "business_settings", "categories", "customers", "devices", "invoicing_settings",
            "ledger", "outbox", "payments", "products", "purchase_lines", "purchases",
            "quotation_lines", "quotations", "sale_lines", "sales", "stock_movements",
            "summaries", "summary_by_cashier", "summary_by_product", "suppliers",
            "sync_state", "users",
        ]
    );
```

Apply the same insertion (adjusted for each vector's own table set — the two `remote_*` tests don't have `outbox`/`sync_state`) to all four tests.

- [ ] **Step 4: Run the tests**

Run: `cd src-tauri && cargo test --lib db_test -- --test-threads=1`
Expected: all 5 tests in `db_test.rs` pass (including the 2 Postgres-touching ones, which need `DATABASE_URL` set in `src-tauri/.env`).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/migrations/sqlite/0020_quotations.sql src-tauri/migrations/postgres/0017_quotations.sql src-tauri/src/db_test.rs
git commit -m "feat(desktop): add quotations/quotation_lines tables"
```

---

### Task 2: Backend commands — CRUD + convert

**Files:**
- Create: `src-tauri/src/commands/quotations.rs`
- Create: `src-tauri/src/commands/quotations_test.rs`
- Modify: `src-tauri/src/models.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `quotations`/`quotation_lines` tables (Task 1); `crate::commands::products::do_get_product` (existing, validates a product id); `crate::commands::sync::enqueue_outbox_tx` (existing).
- Produces: Tauri commands `list_quotations`, `search_quotations_by_quote_no`, `get_quotation`, `create_quotation`, `convert_quotation_to_sale` — consumed by Task 5's frontend repo. `QuotationWithLines` JSON shape (camelCase) — consumed by Task 5's `toDoc`.

- [ ] **Step 1: Add the models**

In `src-tauri/src/models.rs`, add (near the existing `Sale`/`SaleLine`/`SaleWithLines` structs):

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Quotation {
    pub id: String,
    pub quote_no: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub quotation_type: String,
    pub subtotal_cents: i64,
    pub line_discount_cents: i64,
    pub invoice_discount_cents: i64,
    pub discount_total_cents: i64,
    pub tax_rate_pct: Option<f64>,
    pub tax_cents: i64,
    pub grand_total_cents: i64,
    pub status: String,
    pub expires_at: String,
    pub converted_sale_id: Option<String>,
    pub created_by: String,
    pub date: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QuotationLine {
    pub id: String,
    pub quotation_id: String,
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_price_cents: i64,
    pub discount_kind: Option<String>,
    pub discount_value: Option<f64>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QuotationWithLines {
    #[serde(flatten)]
    pub quotation: Quotation,
    pub lines: Vec<QuotationLine>,
}
```

- [ ] **Step 2: Write `quotations.rs`**

Create `src-tauri/src/commands/quotations.rs`. Mirrors `sales.rs`'s `do_list_sales`/`do_search_sales_by_invoice_no`/`do_get_sale`/`do_commit_sale` shapes, minus every payment/stock/ledger/summary side effect:

```rust
use crate::commands::sync::enqueue_outbox_tx;
use crate::models::{Quotation, QuotationLine, QuotationWithLines};
use crate::pagination::{decode_cursor, encode_cursor};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use std::collections::HashMap;
use tauri::State;

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QuotationFilters {
    pub status: Option<String>,
    pub customer_id: Option<String>,
}

const QUOTATION_COLUMNS: &str = "id, quote_no, customer_id, customer_name, type, subtotal_cents, \
    line_discount_cents, invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents, \
    grand_total_cents, status, expires_at, converted_sale_id, created_by, date";

async fn lines_for_quotations(
    pool: &SqlitePool,
    quotation_ids: &[String],
) -> Result<HashMap<String, Vec<QuotationLine>>, String> {
    if quotation_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders = quotation_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT id, quotation_id, product_id, name, qty, unit_price_cents, discount_kind, discount_value \
         FROM quotation_lines WHERE quotation_id IN ({placeholders})"
    );
    let mut query = sqlx::query_as::<_, QuotationLine>(&sql);
    for id in quotation_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await.map_err(|e| e.to_string())?;
    let mut by_quotation: HashMap<String, Vec<QuotationLine>> = HashMap::new();
    for row in rows {
        by_quotation.entry(row.quotation_id.clone()).or_default().push(row);
    }
    Ok(by_quotation)
}

fn attach_lines(
    quotations: Vec<Quotation>,
    mut lines_by_quotation: HashMap<String, Vec<QuotationLine>>,
) -> Vec<QuotationWithLines> {
    quotations
        .into_iter()
        .map(|quotation| {
            let lines = lines_by_quotation.remove(&quotation.id).unwrap_or_default();
            QuotationWithLines { quotation, lines }
        })
        .collect()
}

pub(crate) async fn do_list_quotations(
    pool: &SqlitePool,
    filters: QuotationFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<QuotationWithLines>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let mut clauses = String::new();
    if filters.status.is_some() {
        clauses.push_str(" AND status = ?");
    }
    if filters.customer_id.is_some() {
        clauses.push_str(" AND customer_id = ?");
    }
    let cursor_clause = if after.is_some() { " AND (date, id) < (?, ?)" } else { "" };
    let sql = format!(
        "SELECT {QUOTATION_COLUMNS} FROM quotations WHERE 1=1{clauses}{cursor_clause} ORDER BY date DESC, id DESC LIMIT ?"
    );

    let mut query = sqlx::query_as::<_, Quotation>(&sql);
    if let Some(v) = &filters.status {
        query = query.bind(v);
    }
    if let Some(v) = &filters.customer_id {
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

    let quotation_ids: Vec<String> = rows.iter().map(|q| q.id.clone()).collect();
    let lines_by_quotation = lines_for_quotations(pool, &quotation_ids).await?;
    Ok((attach_lines(rows, lines_by_quotation), next_cursor))
}

pub(crate) async fn do_search_quotations_by_quote_no(
    pool: &SqlitePool,
    prefix: String,
    max: i64,
) -> Result<Vec<QuotationWithLines>, String> {
    let like_pattern = format!("{prefix}%");
    let sql = format!(
        "SELECT {QUOTATION_COLUMNS} FROM quotations WHERE quote_no LIKE ? ORDER BY date DESC LIMIT ?"
    );
    let rows = sqlx::query_as::<_, Quotation>(&sql)
        .bind(like_pattern)
        .bind(max)
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())?;

    let quotation_ids: Vec<String> = rows.iter().map(|q| q.id.clone()).collect();
    let lines_by_quotation = lines_for_quotations(pool, &quotation_ids).await?;
    Ok(attach_lines(rows, lines_by_quotation))
}

pub(crate) async fn do_get_quotation(pool: &SqlitePool, id: String) -> Result<Option<QuotationWithLines>, String> {
    let sql = format!("SELECT {QUOTATION_COLUMNS} FROM quotations WHERE id = ?");
    let quotation: Option<Quotation> =
        sqlx::query_as(&sql).bind(&id).fetch_optional(pool).await.map_err(|e| e.to_string())?;
    match quotation {
        None => Ok(None),
        Some(quotation) => {
            let lines_by_quotation = lines_for_quotations(pool, &[id]).await?;
            Ok(Some(attach_lines(vec![quotation], lines_by_quotation).into_iter().next().unwrap()))
        }
    }
}

#[tauri::command]
pub async fn list_quotations(
    pool: State<'_, SqlitePool>,
    filters: QuotationFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<QuotationWithLines>, Option<String>), String> {
    do_list_quotations(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn search_quotations_by_quote_no(
    pool: State<'_, SqlitePool>,
    prefix: String,
    max: i64,
) -> Result<Vec<QuotationWithLines>, String> {
    do_search_quotations_by_quote_no(pool.inner(), prefix, max).await
}

#[tauri::command]
pub async fn get_quotation(pool: State<'_, SqlitePool>, id: String) -> Result<Option<QuotationWithLines>, String> {
    do_get_quotation(pool.inner(), id).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateQuotationLine {
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_price_cents: i64,
    pub discount_kind: Option<String>,
    pub discount_value: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateQuotationInput {
    pub quote_no: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    #[serde(rename = "type")]
    pub quotation_type: String,
    pub lines: Vec<CreateQuotationLine>,
    pub subtotal_cents: i64,
    pub line_discount_cents: i64,
    pub invoice_discount_cents: i64,
    pub discount_total_cents: i64,
    pub tax_rate_pct: Option<f64>,
    pub tax_cents: i64,
    pub grand_total_cents: i64,
    pub expires_at: String,
    pub created_by: String,
}

// No stock deduction, no customer balance, no ledger, no summaries -- a
// quotation reserves and commits nothing. Only the row itself and its lines.
pub(crate) async fn do_create_quotation(pool: &SqlitePool, input: CreateQuotationInput) -> Result<QuotationWithLines, String> {
    if input.lines.is_empty() {
        return Err("a quotation must have at least one line".to_string());
    }
    for l in &input.lines {
        crate::commands::products::do_get_product(pool, l.product_id.clone())
            .await?
            .ok_or_else(|| format!("unknown product {}", l.product_id))?;
    }

    let id = uuid::Uuid::new_v4().to_string();
    let date = chrono::Utc::now().to_rfc3339();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO quotations (id, quote_no, customer_id, customer_name, type, subtotal_cents,
            line_discount_cents, invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents,
            grand_total_cents, status, expires_at, converted_sale_id, created_by, date, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'open', ?, NULL, ?, ?, ?)",
    )
    .bind(&id).bind(&input.quote_no).bind(&input.customer_id).bind(&input.customer_name)
    .bind(&input.quotation_type).bind(input.subtotal_cents).bind(input.line_discount_cents)
    .bind(input.invoice_discount_cents).bind(input.discount_total_cents).bind(input.tax_rate_pct)
    .bind(input.tax_cents).bind(input.grand_total_cents).bind(&input.expires_at)
    .bind(&input.created_by).bind(&date).bind(&date)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let line_ids: Vec<String> = input.lines.iter().map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let lines_json: Vec<serde_json::Value> = input
        .lines
        .iter()
        .zip(&line_ids)
        .map(|(l, line_id)| {
            json!({
                "id": line_id, "productId": l.product_id, "name": l.name, "qty": l.qty,
                "unitPriceCents": l.unit_price_cents, "discountKind": l.discount_kind, "discountValue": l.discount_value,
            })
        })
        .collect();

    let payload = json!({
        "id": id, "quoteNo": input.quote_no, "customerId": input.customer_id, "customerName": input.customer_name,
        "type": input.quotation_type, "subtotalCents": input.subtotal_cents, "lineDiscountCents": input.line_discount_cents,
        "invoiceDiscountCents": input.invoice_discount_cents, "discountTotalCents": input.discount_total_cents,
        "taxRatePct": input.tax_rate_pct, "taxCents": input.tax_cents, "grandTotalCents": input.grand_total_cents,
        "status": "open", "expiresAt": input.expires_at, "convertedSaleId": null,
        "createdBy": input.created_by, "date": date, "updatedAt": date, "lines": lines_json,
    });
    enqueue_outbox_tx(&mut tx, "quotations", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;

    for (l, line_id) in input.lines.iter().zip(&line_ids) {
        sqlx::query(
            "INSERT INTO quotation_lines (id, quotation_id, product_id, name, qty, unit_price_cents, discount_kind, discount_value)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(line_id).bind(&id).bind(&l.product_id).bind(&l.name).bind(l.qty)
        .bind(l.unit_price_cents).bind(&l.discount_kind).bind(l.discount_value)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    do_get_quotation(pool, id).await?.ok_or_else(|| "quotation vanished immediately after insert".to_string())
}

#[tauri::command]
pub async fn create_quotation(pool: State<'_, SqlitePool>, input: CreateQuotationInput) -> Result<QuotationWithLines, String> {
    do_create_quotation(pool.inner(), input).await
}

pub(crate) async fn do_convert_quotation_to_sale(
    pool: &SqlitePool,
    quotation_id: String,
    sale_id: String,
) -> Result<(), String> {
    let updated_at = chrono::Utc::now().to_rfc3339();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    let result = sqlx::query(
        "UPDATE quotations SET status = 'converted', converted_sale_id = ?, updated_at = ? WHERE id = ? AND status = 'open'",
    )
    .bind(&sale_id).bind(&updated_at).bind(&quotation_id)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    if result.rows_affected() == 0 {
        return Err(format!("quotation {quotation_id} was not open (already converted, or does not exist)"));
    }

    let payload = json!({ "id": quotation_id, "convertedSaleId": sale_id, "updatedAt": updated_at });
    enqueue_outbox_tx(&mut tx, "quotations", "convert", &quotation_id, &payload).await.map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn convert_quotation_to_sale(
    pool: State<'_, SqlitePool>,
    quotation_id: String,
    sale_id: String,
) -> Result<(), String> {
    do_convert_quotation_to_sale(pool.inner(), quotation_id, sale_id).await
}

#[cfg(test)]
#[path = "quotations_test.rs"]
mod tests;
```

- [ ] **Step 3: Register the module**

In `src-tauri/src/commands/mod.rs`, add (alphabetically, between `products` and `remote_config`):
```rust
pub mod quotations;
```

In `src-tauri/src/lib.rs`, add to the `tauri::generate_handler![...]` list (alongside the existing `commands::sales::*` entries):
```rust
            commands::quotations::list_quotations,
            commands::quotations::search_quotations_by_quote_no,
            commands::quotations::get_quotation,
            commands::quotations::create_quotation,
            commands::quotations::convert_quotation_to_sale,
```

- [ ] **Step 4: Write the tests**

Create `src-tauri/src/commands/quotations_test.rs`:

```rust
#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

async fn seed_product(pool: &sqlx::SqlitePool) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
            wholesale_price_cents, stock_qty, low_stock_threshold, active)
         VALUES (?, 'Widget', ?, NULL, 'pcs', 100, 200, 150, 10, 2, 1)",
    )
    .bind(&id)
    .bind(format!("SKU-{id}"))
    .execute(pool)
    .await
    .unwrap();
    id
}

fn sample_input(product_id: &str) -> CreateQuotationInput {
    CreateQuotationInput {
        quote_no: "QUO-260809-A001".to_string(),
        customer_id: None,
        customer_name: Some("Walk-in".to_string()),
        quotation_type: "retail".to_string(),
        lines: vec![CreateQuotationLine {
            product_id: product_id.to_string(),
            name: "Widget".to_string(),
            qty: 2.0,
            unit_price_cents: 200,
            discount_kind: None,
            discount_value: None,
        }],
        subtotal_cents: 400,
        line_discount_cents: 0,
        invoice_discount_cents: 0,
        discount_total_cents: 0,
        tax_rate_pct: None,
        tax_cents: 0,
        grand_total_cents: 400,
        expires_at: "2026-08-23T00:00:00.000Z".to_string(),
        created_by: "u1".to_string(),
    }
}

#[tokio::test]
async fn create_quotation_writes_locally_and_enqueues_an_outbox_entry() {
    let pool = setup_test_db().await;
    let product_id = seed_product(&pool).await;

    let result = do_create_quotation(&pool, sample_input(&product_id)).await.unwrap();

    assert_eq!(result.quotation.status, "open");
    assert_eq!(result.lines.len(), 1);
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'quotations'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn create_quotation_rejects_an_unknown_product() {
    let pool = setup_test_db().await;
    let mut input = sample_input("nonexistent-product");
    input.lines[0].product_id = "nonexistent-product".to_string();

    let result = do_create_quotation(&pool, input).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_quotation_rejects_an_empty_line_list() {
    let pool = setup_test_db().await;
    let mut input = sample_input("unused");
    input.lines = vec![];

    let result = do_create_quotation(&pool, input).await;

    assert_eq!(result.unwrap_err(), "a quotation must have at least one line");
}

#[tokio::test]
async fn convert_quotation_to_sale_sets_status_and_converted_sale_id() {
    let pool = setup_test_db().await;
    let product_id = seed_product(&pool).await;
    let created = do_create_quotation(&pool, sample_input(&product_id)).await.unwrap();

    do_convert_quotation_to_sale(&pool, created.quotation.id.clone(), "sale-1".to_string()).await.unwrap();

    let fetched = do_get_quotation(&pool, created.quotation.id).await.unwrap().unwrap();
    assert_eq!(fetched.quotation.status, "converted");
    assert_eq!(fetched.quotation.converted_sale_id, Some("sale-1".to_string()));
}

#[tokio::test]
async fn convert_quotation_to_sale_rejects_converting_twice() {
    let pool = setup_test_db().await;
    let product_id = seed_product(&pool).await;
    let created = do_create_quotation(&pool, sample_input(&product_id)).await.unwrap();
    do_convert_quotation_to_sale(&pool, created.quotation.id.clone(), "sale-1".to_string()).await.unwrap();

    let result = do_convert_quotation_to_sale(&pool, created.quotation.id, "sale-2".to_string()).await;

    assert!(result.is_err());
}
```

- [ ] **Step 5: Run the tests**

Run: `cd src-tauri && cargo test --lib commands::quotations -- --test-threads=1`
Expected: 5/5 pass.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/quotations.rs src-tauri/src/commands/quotations_test.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs src-tauri/src/models.rs
git commit -m "feat(desktop): add quotation create/list/search/get/convert commands"
```

---

### Task 3: Backend sync — push/pull

**Files:**
- Create: `src-tauri/src/commands/sync/quotations.rs`
- Create: `src-tauri/src/commands/sync/quotations_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`
- Modify: `src-tauri/src/commands/sync/test_support.rs`

**Interfaces:**
- Consumes: `quotations`/`quotation_lines` tables (Task 1); outbox entries enqueued by Task 2 (`table_name="quotations"`, `op="upsert"` or `op="convert"`).
- Produces: `push_quotation_upsert`, `push_quotation_convert`, `pull_quotations` — wired into `do_drain_and_push`/`do_pull_and_apply`.

- [ ] **Step 1: Write `sync/quotations.rs`**

Create `src-tauri/src/commands/sync/quotations.rs`. `push_quotation_upsert`/`pull_quotations` mirror `sync/sales.rs`'s transactional shape exactly (sale-and-lines-in-one-transaction, so a peer's pull never observes a partial quotation). `push_quotation_convert` is new — a small, idempotent delta update (a second push of the same convert entry just re-sets the same final state, no special marker needed):

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const QUOTATIONS_CURSOR_KEY: &str = "quotations_last_pulled_at";

pub(super) async fn push_quotation_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let quote_no = payload["quoteNo"].as_str().ok_or_else(|| "quotations payload missing quoteNo".to_string())?;
    let customer_id = payload["customerId"].as_str();
    let customer_name = payload["customerName"].as_str();
    let quotation_type = payload["type"].as_str().ok_or_else(|| "quotations payload missing type".to_string())?;
    let subtotal_cents = payload["subtotalCents"].as_i64().ok_or_else(|| "quotations payload missing subtotalCents".to_string())?;
    let line_discount_cents = payload["lineDiscountCents"].as_i64().ok_or_else(|| "quotations payload missing lineDiscountCents".to_string())?;
    let invoice_discount_cents = payload["invoiceDiscountCents"].as_i64().ok_or_else(|| "quotations payload missing invoiceDiscountCents".to_string())?;
    let discount_total_cents = payload["discountTotalCents"].as_i64().ok_or_else(|| "quotations payload missing discountTotalCents".to_string())?;
    let tax_rate_pct = payload["taxRatePct"].as_f64();
    let tax_cents = payload["taxCents"].as_i64().ok_or_else(|| "quotations payload missing taxCents".to_string())?;
    let grand_total_cents = payload["grandTotalCents"].as_i64().ok_or_else(|| "quotations payload missing grandTotalCents".to_string())?;
    let status = payload["status"].as_str().ok_or_else(|| "quotations payload missing status".to_string())?;
    let expires_at = payload["expiresAt"].as_str().ok_or_else(|| "quotations payload missing expiresAt".to_string())?;
    let created_by = payload["createdBy"].as_str().ok_or_else(|| "quotations payload missing createdBy".to_string())?;
    let date = payload["date"].as_str().ok_or_else(|| "quotations payload missing date".to_string())?;
    let lines = payload["lines"].as_array().ok_or_else(|| "quotations payload missing lines".to_string())?;

    let mut tx = remote.begin().await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO quotations (id, quote_no, customer_id, customer_name, type, subtotal_cents,
            line_discount_cents, invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents,
            grand_total_cents, status, expires_at, created_by, date)
         VALUES ($1::uuid, $2, $3::uuid, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14::timestamptz, $15::uuid, $16::timestamptz)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(entity_id).bind(quote_no).bind(customer_id).bind(customer_name).bind(quotation_type)
    .bind(subtotal_cents as i32).bind(line_discount_cents as i32).bind(invoice_discount_cents as i32)
    .bind(discount_total_cents as i32).bind(tax_rate_pct).bind(tax_cents as i32).bind(grand_total_cents as i32)
    .bind(status).bind(expires_at).bind(created_by).bind(date)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    for l in lines {
        let line_id = l["id"].as_str().ok_or_else(|| "quotation line missing id".to_string())?;
        let product_id = l["productId"].as_str().ok_or_else(|| "quotation line missing productId".to_string())?;
        let name = l["name"].as_str().ok_or_else(|| "quotation line missing name".to_string())?;
        let qty = l["qty"].as_f64().ok_or_else(|| "quotation line missing qty".to_string())?;
        let unit_price_cents = l["unitPriceCents"].as_i64().ok_or_else(|| "quotation line missing unitPriceCents".to_string())?;
        let discount_kind = l["discountKind"].as_str();
        let discount_value = l["discountValue"].as_f64();

        sqlx::query(
            "INSERT INTO quotation_lines (id, quotation_id, product_id, name, qty, unit_price_cents, discount_kind, discount_value)
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6, $7, $8)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(line_id).bind(entity_id).bind(product_id).bind(name).bind(qty)
        .bind(unit_price_cents as i32).bind(discount_kind).bind(discount_value)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) async fn push_quotation_convert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let id = payload["id"].as_str().ok_or_else(|| "quotation convert payload missing id".to_string())?;
    let converted_sale_id = payload["convertedSaleId"].as_str().ok_or_else(|| "quotation convert payload missing convertedSaleId".to_string())?;

    sqlx::query("UPDATE quotations SET status = 'converted', converted_sale_id = $1::uuid WHERE id = $2::uuid")
        .bind(converted_sale_id)
        .bind(id)
        .execute(remote)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct QuotationLinePullRow {
    id: String,
    quotation_id: String,
    product_id: String,
    name: String,
    qty: f64,
    unit_price_cents: i32,
    discount_kind: Option<String>,
    discount_value: Option<f64>,
}

#[derive(Debug, sqlx::FromRow)]
struct QuotationPullRow {
    id: String,
    quote_no: String,
    customer_id: Option<String>,
    customer_name: Option<String>,
    #[sqlx(rename = "type")]
    quotation_type: String,
    subtotal_cents: i32,
    line_discount_cents: i32,
    invoice_discount_cents: i32,
    discount_total_cents: i32,
    tax_rate_pct: Option<f64>,
    tax_cents: i32,
    grand_total_cents: i32,
    status: String,
    expires_at: DateTime<Utc>,
    converted_sale_id: Option<String>,
    created_by: String,
    date: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

// Unlike sales (append-only), a quotation CAN change after its first pull
// (open -> converted), so this is upsert-by-updated_at (last-write-wins),
// same shape as pull_categories/pull_products -- not the insert-if-absent
// shape sales/purchases use.
pub(super) async fn pull_quotations(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(QUOTATIONS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_quotations: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<QuotationPullRow> = sqlx::query_as(
        "SELECT id::text, quote_no, customer_id::text, customer_name, type, subtotal_cents, line_discount_cents,
                invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, status,
                expires_at, converted_sale_id::text, created_by::text, date, updated_at
         FROM quotations WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.updated_at > latest {
            latest = row.updated_at;
        }

        let lines: Vec<QuotationLinePullRow> = sqlx::query_as(
            "SELECT id::text, quotation_id::text, product_id::text, name, qty, unit_price_cents, discount_kind, discount_value
             FROM quotation_lines WHERE quotation_id = $1::uuid",
        )
        .bind(&row.id)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;

        let mut tx = local.begin().await.map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO quotations (id, quote_no, customer_id, customer_name, type, subtotal_cents,
                line_discount_cents, invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents,
                grand_total_cents, status, expires_at, converted_sale_id, created_by, date, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET status = excluded.status, converted_sale_id = excluded.converted_sale_id,
               updated_at = excluded.updated_at",
        )
        .bind(&row.id).bind(&row.quote_no).bind(&row.customer_id).bind(&row.customer_name).bind(&row.quotation_type)
        .bind(row.subtotal_cents as i64).bind(row.line_discount_cents as i64).bind(row.invoice_discount_cents as i64)
        .bind(row.discount_total_cents as i64).bind(row.tax_rate_pct).bind(row.tax_cents as i64)
        .bind(row.grand_total_cents as i64).bind(&row.status).bind(row.expires_at.to_rfc3339())
        .bind(&row.converted_sale_id).bind(&row.created_by).bind(row.date.to_rfc3339()).bind(row.updated_at.to_rfc3339())
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        applied += 1;

        for l in &lines {
            sqlx::query(
                "INSERT INTO quotation_lines (id, quotation_id, product_id, name, qty, unit_price_cents, discount_kind, discount_value)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO NOTHING",
            )
            .bind(&l.id).bind(&l.quotation_id).bind(&l.product_id).bind(&l.name).bind(l.qty)
            .bind(l.unit_price_cents as i64).bind(&l.discount_kind).bind(l.discount_value)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
        }

        tx.commit().await.map_err(|e| e.to_string())?;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(QUOTATIONS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
```

- [ ] **Step 2: Wire into `sync/mod.rs`**

In `src-tauri/src/commands/sync/mod.rs`:

Add the module declaration (alphabetically, with the other `mod` lines):
```rust
mod quotations;
```
And its test-module registration:
```rust
#[cfg(test)]
#[path = "quotations_test.rs"]
mod quotations_test;
```

In `do_drain_and_push`'s match block, add two new arms (alongside the existing `("sales", "upsert")` arm):
```rust
            ("quotations", "upsert") => quotations::push_quotation_upsert(remote, &entry.entity_id, &payload).await,
            ("quotations", "convert") => quotations::push_quotation_convert(remote, &payload).await,
```

In `do_pull_and_apply`, add (alongside the existing `sales::pull_sales` line):
```rust
    total_applied += quotations::pull_quotations(local, remote).await?;
```

- [ ] **Step 3: Add the cleanup helper**

In `src-tauri/src/commands/sync/test_support.rs`, add (alongside `cleanup_invoicing_settings`):
```rust
pub(crate) async fn cleanup_quotations(pool: &PgPool) {
    sqlx::query("DELETE FROM quotations").execute(pool).await.unwrap();
}
```

- [ ] **Step 4: Write the sync tests**

Create `src-tauri/src/commands/sync/quotations_test.rs`:

```rust
#![cfg(test)]

use super::quotations::*;
use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply};
use crate::db::test_helpers::setup_test_db;

fn payload(id: &str, quote_no: &str, status: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "quoteNo": quote_no, "customerId": null, "customerName": "Walk-in",
        "type": "retail", "subtotalCents": 400, "lineDiscountCents": 0, "invoiceDiscountCents": 0,
        "discountTotalCents": 0, "taxRatePct": null, "taxCents": 0, "grandTotalCents": 400,
        "status": status, "expiresAt": "2026-08-23T00:00:00.000Z", "createdBy": "u1",
        "date": "2026-08-09T10:00:00.000Z", "updatedAt": "2026-08-09T10:00:00.000Z",
        "lines": [],
    })
}

#[tokio::test]
async fn drain_and_push_sends_a_pending_quotation_to_postgres_and_clears_the_outbox() {
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_quotations(&remote).await;

    let mut tx = local.begin().await.unwrap();
    crate::commands::sync::enqueue_outbox_tx(&mut tx, "quotations", "upsert", "q1", &payload("q1", "QUO-1", "open"))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 1);
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM quotations WHERE quote_no = 'QUO-1'")
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(count, 1);

    cleanup_quotations(&remote).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_quotation_into_local_sqlite() {
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_quotations(&remote).await;
    push_quotation_upsert(&remote, "q2", &payload("q2", "QUO-2", "open")).await.unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (status,): (String,) = sqlx::query_as("SELECT status FROM quotations WHERE id = 'q2'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(status, "open");

    cleanup_quotations(&remote).await;
}

#[tokio::test]
async fn push_quotation_convert_updates_status_and_converted_sale_id() {
    let remote = test_remote_pool().await;
    cleanup_quotations(&remote).await;
    push_quotation_upsert(&remote, "q3", &payload("q3", "QUO-3", "open")).await.unwrap();

    push_quotation_convert(&remote, &serde_json::json!({ "id": "q3", "convertedSaleId": "11111111-1111-1111-1111-111111111111" }))
        .await
        .unwrap();

    let (status, converted): (String, Option<String>) =
        sqlx::query_as("SELECT status, converted_sale_id::text FROM quotations WHERE id = 'q3'")
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(status, "converted");
    assert!(converted.is_some());

    cleanup_quotations(&remote).await;
}
```

- [ ] **Step 5: Run the tests**

Run: `cd src-tauri && cargo test --lib commands::sync::quotations_test -- --test-threads=1`
Expected: 3/3 pass. These are Postgres-touching, so `DATABASE_URL` must be set.

- [ ] **Step 6: Run the full backend suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all pass (rerun once if the known pre-existing `categories_test` shared-Postgres flake appears).

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/commands/sync/quotations.rs src-tauri/src/commands/sync/quotations_test.rs src-tauri/src/commands/sync/mod.rs src-tauri/src/commands/sync/test_support.rs
git commit -m "feat(desktop): sync quotations push/pull, including the convert delta"
```

---

### Task 4: Frontend schema + Settings fields

**Files:**
- Modify: `src/data/schemas.ts`
- Test: `src/data/schemas.test.ts` (create if it doesn't already exist — check first)

**Interfaces:**
- Produces: `quotationLineSchema`, `quotationSchema`, `QuotationDoc` type — consumed by Task 5 (repo), Task 7 (form), Task 8 (PDF adapter). `InvoicingSettings.quotePrefix`/`quoteValidityDays` fields — consumed by Task 5 (numbering) and Task 9 (Settings UI).

- [ ] **Step 1: Add the quotation schemas**

In `src/data/schemas.ts`, add after `saleSchema`'s `export type SaleDoc = ...` line:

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
  // No invoiceDiscount field here (unlike saleSchema) -- the backend never
  // stores which discount kind/value produced invoiceDiscountCents, only
  // the resulting total, and nothing reads it back (PDF templates only ever
  // render the numeric discountTotalCents). Discount is still an INPUT to
  // quotationsRepo.create (drives computeTotals client-side) -- see
  // CreateQuotationInput in Task 5 -- just not part of the persisted doc.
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
export type QuotationDoc = z.infer<typeof quotationSchema>;
```

- [ ] **Step 2: Add the two Settings fields**

In `invoicingSettingsSchema`, add after `prefix: z.string().min(1).max(6),`:
```ts
  quotePrefix: z.string().min(1).max(6),
  quoteValidityDays: z.number().int().min(1).max(365),
```

In `DEFAULT_INVOICING`, add after `prefix: "INV",`:
```ts
  quotePrefix: "QUO",
  quoteValidityDays: 14,
```

- [ ] **Step 3: Run the existing schema-adjacent tests**

Run: `npx vitest run src/data/schemas.test.ts src/features/settings/InvoicingTab.test.tsx`
Expected: both pass unmodified. `InvoicingTab.tsx` builds its form as `useForm({ resolver: zodResolver(invoicingSettingsSchema), values: settings })` with `settings` state defaulting to `DEFAULT_INVOICING` (via `settingsRepo.watchInvoicing`'s `row ?? DEFAULT_INVOICING` fallback) — since `DEFAULT_INVOICING` already carries valid `quotePrefix`/`quoteValidityDays`, the two new required schema fields are always present in the form's live data even before Task 9 adds UI controls for them, so nothing here breaks. `src/data/schemas.test.ts` already exists in this codebase (pre-dates this branch) — do not create a new file; this step doesn't add any quotation-specific tests to it, it only confirms nothing regressed.

- [ ] **Step 4: Typecheck**

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: errors only in files Task 5+ will touch (repos/components not yet updated to the new fields) — no errors inside `schemas.ts` itself.

- [ ] **Step 5: Commit**

```bash
git add src/data/schemas.ts
git commit -m "feat(desktop): add quotation schema and quote prefix/validity settings fields"
```

---

### Task 4b: Backend persistence for the quote prefix/validity settings

**Discovered during Task 4's review**: Task 4 only added `quotePrefix`/`quoteValidityDays` to the *frontend* Zod schema. The `invoicing_settings` table, its Rust commands, and its sync push/pull never gained matching columns/fields — without this task, Task 9's Settings UI would build a form the backend can't actually persist (either a compile error in `settings.ts`'s already-explicit field-by-field `invoke()` call, or the values silently never reaching the database). This task closes that gap using the exact pattern the existing `accent_color`/`font_family`/etc. fields already established (`0012_invoicing_customization.sql`/`0015_invoicing_customization.sql`).

**Files:**
- Create: `src-tauri/migrations/postgres/0018_quote_settings.sql`
- Create: `src-tauri/migrations/sqlite/0022_quote_settings.sql`
- Modify: `src-tauri/src/models.rs`
- Modify: `src-tauri/src/commands/settings.rs`
- Modify: `src-tauri/src/commands/settings_test.rs`
- Modify: `src-tauri/src/commands/sync/settings.rs`
- Modify: `src-tauri/src/commands/sync/settings_test.rs`
- Modify: `src-tauri/src/db_test.rs` (only if it asserts specific `invoicing_settings` columns — check first; the existing table-list tests assert table *names* only, not column lists, so this is likely a no-op check)
- Modify: `src/data/repositories/settings.ts`
- Modify: `src/data/repositories/settings.test.ts`

**Interfaces:**
- Consumes: `quotePrefix`/`quoteValidityDays` on `InvoicingSettings`/`invoicingSettingsSchema` (Task 4).
- Produces: a full round trip for both fields — Settings UI (Task 9) save → local SQLite → outbox → Postgres → pull → back into any other device's local SQLite.

- [ ] **Step 1: Postgres migration**

Create `src-tauri/migrations/postgres/0018_quote_settings.sql`:
```sql
ALTER TABLE invoicing_settings ADD COLUMN quote_prefix text NOT NULL DEFAULT 'QUO';
ALTER TABLE invoicing_settings ADD COLUMN quote_validity_days integer NOT NULL DEFAULT 14;
```

- [ ] **Step 2: SQLite migration**

Create `src-tauri/migrations/sqlite/0022_quote_settings.sql`:
```sql
ALTER TABLE invoicing_settings ADD COLUMN quote_prefix text NOT NULL DEFAULT 'QUO';
ALTER TABLE invoicing_settings ADD COLUMN quote_validity_days integer NOT NULL DEFAULT 14;
```

- [ ] **Step 3: Extend the `InvoicingSettings` Rust struct**

In `src-tauri/src/models.rs`, add two fields to the existing `InvoicingSettings` struct, right after `pub prefix: String,`:
```rust
    pub quote_prefix: String,
    pub quote_validity_days: i32,
```

- [ ] **Step 4: Extend `settings.rs`**

In `src-tauri/src/commands/settings.rs`:

`do_get_invoicing_settings`'s `SELECT` — add `quote_prefix, quote_validity_days` to the column list (right after `prefix,`):
```rust
    sqlx::query_as(
        "SELECT template, prefix, quote_prefix, quote_validity_days, tax_enabled, tax_rate_pct, currency,
                accent_color, font_family, show_business_contact, show_footer_note,
                show_tax_breakdown, show_cashier_name
         FROM invoicing_settings WHERE id = ?",
    )
```

`do_save_invoicing_settings` — add two parameters right after `prefix: String,`:
```rust
    quote_prefix: String,
    quote_validity_days: i32,
```
and thread them through its `INSERT ... ON CONFLICT DO UPDATE` (add `quote_prefix, quote_validity_days` to the column list right after `prefix`, add two more `?` placeholders in the matching position, add `.bind(&quote_prefix).bind(quote_validity_days)` right after `.bind(&prefix)`, and add `quote_prefix = excluded.quote_prefix, quote_validity_days = excluded.quote_validity_days,` to the `DO UPDATE SET` clause right after `prefix = excluded.prefix,`), and add them to the outbox `payload` JSON (`"quotePrefix": quote_prefix, "quoteValidityDays": quote_validity_days,` right after `"prefix": prefix,`).

`save_invoicing_settings` (the `#[tauri::command]` wrapper) — add the same two parameters right after `prefix: String,` and pass them through to `do_save_invoicing_settings` in the same position.

- [ ] **Step 5: Update `settings_test.rs`**

In `src-tauri/src/commands/settings_test.rs`, `save_invoicing_settings_round_trips_and_a_second_save_overwrites_in_place` calls `do_save_invoicing_settings` positionally twice. Add `"QUO".to_string(), 14,` as two new arguments right after `"INV".to_string(),` in the first call, and `"EST".to_string(), 30,` right after `"SHOP".to_string(),` in the second call. Add matching assertions:
```rust
    assert_eq!(saved.quote_prefix, "QUO");
    assert_eq!(saved.quote_validity_days, 14);
```
right after `assert_eq!(saved.template, "template1");`, and:
```rust
    assert_eq!(resaved.quote_prefix, "EST");
    assert_eq!(resaved.quote_validity_days, 30);
```
right after `assert_eq!(resaved.template, "template2");`.

- [ ] **Step 6: Extend `sync/settings.rs`**

In `src-tauri/src/commands/sync/settings.rs`:

`push_invoicing_settings_upsert` — add after the `prefix` extraction:
```rust
    let quote_prefix = payload["quotePrefix"].as_str().ok_or_else(|| "invoicing_settings payload missing quotePrefix".to_string())?;
    let quote_validity_days = payload["quoteValidityDays"].as_i64().ok_or_else(|| "invoicing_settings payload missing quoteValidityDays".to_string())?;
```
Add `quote_prefix, quote_validity_days` to the `INSERT` column list right after `prefix,`, add two more `$N` placeholders in the matching position (renumber every placeholder after them by 2), add `quote_prefix = excluded.quote_prefix, quote_validity_days = excluded.quote_validity_days,` to `ON CONFLICT ... DO UPDATE SET` right after `prefix = excluded.prefix,`, and add `.bind(quote_prefix).bind(quote_validity_days as i32)` right after `.bind(prefix)`.

`InvoicingSettingsPullRow` — add `quote_prefix: String, quote_validity_days: i32,` right after `prefix: String,`.

`pull_invoicing_settings` — add `quote_prefix, quote_validity_days` to the `SELECT` column list right after `prefix,`, add `quote_prefix, quote_validity_days` to the local `INSERT` column list right after `prefix,` (with two more `?` placeholders in the matching position), add `quote_prefix = excluded.quote_prefix, quote_validity_days = excluded.quote_validity_days,` to its own `ON CONFLICT DO UPDATE SET`, and add `.bind(&row.quote_prefix).bind(row.quote_validity_days)` right after `.bind(&row.prefix)`.

- [ ] **Step 7: Update `sync/settings_test.rs`**

In `src-tauri/src/commands/sync/settings_test.rs`, the `payload` in `push_invoicing_settings_upsert_writes_the_new_style_fields` (or equivalently-named test) needs `"quotePrefix": "QUO", "quoteValidityDays": 14,` added right after `"prefix": "INV",`.

- [ ] **Step 8: Extend `settings.ts`**

In `src/data/repositories/settings.ts`'s `saveInvoicing`, add two lines to the explicit `invoke()` argument object, right after `prefix: clean.prefix,`:
```ts
      quotePrefix: clean.quotePrefix,
      quoteValidityDays: clean.quoteValidityDays,
```

- [ ] **Step 9: Fix the `settings.test.ts` fixture**

Task 4's review found `npx tsc -p tsconfig.app.json --noEmit` already reports one error at `src/data/repositories/settings.test.ts:132` — a test fixture object missing the two new required fields. Open that file, find the fixture, and add `quotePrefix: "QUO", quoteValidityDays: 14,` (or matching values already used by that specific fixture) so it satisfies `InvoicingSettings`.

- [ ] **Step 10: Run the tests**

Run: `cd src-tauri && cargo test --lib commands::settings -- --test-threads=1` and `cargo test --lib commands::sync::settings_test -- --test-threads=1`
Expected: all pass, including the two new assertions added in Step 5.

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all pass (rerun once if the known pre-existing `categories_test` shared-Postgres flake appears).

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors (the `settings.test.ts:132` error from Task 4's review is now fixed).

- [ ] **Step 11: Commit**

```bash
git add src-tauri/migrations/postgres/0018_quote_settings.sql src-tauri/migrations/sqlite/0022_quote_settings.sql src-tauri/src/models.rs src-tauri/src/commands/settings.rs src-tauri/src/commands/settings_test.rs src-tauri/src/commands/sync/settings.rs src-tauri/src/commands/sync/settings_test.rs src/data/repositories/settings.ts src/data/repositories/settings.test.ts
git commit -m "feat(desktop): persist quote prefix/validity settings end to end"
```

---

### Task 5: Frontend repository

**Files:**
- Create: `src/data/repositories/quotations.ts`
- Create: `src/data/repositories/quotations.test.ts`

**Interfaces:**
- Consumes: `create_quotation`/`list_quotations`/`search_quotations_by_quote_no`/`get_quotation`/`convert_quotation_to_sale` Tauri commands (Task 2); `quotationSchema`/`QuotationDoc` (Task 4); `computeTotals` (existing, `src/domain/sale.ts`); `formatInvoiceNo`/`nextDeviceSeq`/`dateKey` (existing, `src/domain/invoiceNumber.ts`).
- Produces: `quotationsRepo` — consumed by Task 6 (list page), Task 7 (form), Task 10 (convert-to-sale).

- [ ] **Step 1: Write `quotations.ts`**

Create `src/data/repositories/quotations.ts`. `nextQuoteNo` mirrors `salesRepo`'s `nextInvoiceNo` exactly but with its own separate localStorage sequence key:

```ts
import { invoke } from "@tauri-apps/api/core";
import type { Discount } from "@/domain/money";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "@/domain/invoiceNumber";
import { computeTotals, type SaleLine } from "@/domain/sale";
import type { CustomerDoc, QuotationDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "./helpers";

const SEQ_KEY = "novapos.deviceSeqQuote";

export function nextQuoteNo(prefix: string): string {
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

// SaleLine minus unitCostCents -- a quotation tracks no cost/profit data, so
// nothing upstream (the form, Task 7) should have to fabricate one just to
// satisfy SaleLine's shape.
export type QuotationLineInput = Omit<SaleLine, "unitCostCents">;

export interface CreateQuotationInput {
  lines: QuotationLineInput[];
  type: "retail" | "wholesale";
  customer?: WithId<CustomerDoc> | null;
  invoiceDiscount?: Discount | null;
  taxRatePct?: number | null;
  expiresAt: string;
  createdBy: string;
  prefix: string;
}

interface QuotationRustRow {
  id: string;
  quoteNo: string;
  type: "retail" | "wholesale";
  customerId: string | null;
  customerName: string | null;
  subtotalCents: number;
  lineDiscountCents: number;
  invoiceDiscountCents: number;
  discountTotalCents: number;
  taxRatePct: number | null;
  taxCents: number;
  grandTotalCents: number;
  status: "open" | "converted";
  expiresAt: string;
  convertedSaleId: string | null;
  createdBy: string;
  date: string;
  lines: {
    productId: string;
    name: string;
    qty: number;
    unitPriceCents: number;
    discountKind: "percent" | "fixed" | null;
    discountValue: number | null;
  }[];
}

function toDoc(row: QuotationRustRow): WithId<QuotationDoc> {
  return {
    id: row.id,
    quoteNo: row.quoteNo,
    type: row.type,
    customerId: row.customerId ?? undefined,
    customerName: row.customerName ?? undefined,
    lines: row.lines.map((l) => ({
      productId: l.productId,
      name: l.name,
      qty: l.qty,
      unitPriceCents: l.unitPriceCents,
      discount: l.discountKind ? { kind: l.discountKind, value: l.discountValue! } : null,
    })),
    subtotalCents: row.subtotalCents,
    lineDiscountCents: row.lineDiscountCents,
    invoiceDiscountCents: row.invoiceDiscountCents,
    discountTotalCents: row.discountTotalCents,
    taxRatePct: row.taxRatePct ?? undefined,
    taxCents: row.taxCents,
    grandTotalCents: row.grandTotalCents,
    status: row.status,
    expiresAt: row.expiresAt,
    convertedSaleId: row.convertedSaleId ?? undefined,
    createdBy: row.createdBy,
    date: row.date,
  };
}

export interface QuotationFilters {
  status?: "open" | "converted";
  customerId?: string;
}

export const quotationsRepo = {
  async create(input: CreateQuotationInput): Promise<{ id: string; quoteNo: string }> {
    if (input.lines.length === 0) throw new Error("Quote is empty");
    // computeTotals only reads unitCostCents for costTotalCents/profitCents,
    // both discarded below (destructured out) -- quotations don't track
    // cost, so 0 is a safe filler that never reaches subtotalCents/taxCents/
    // grandTotalCents, the only fields this function actually uses.
    const totals = computeTotals({
      lines: input.lines.map((l) => ({ ...l, unitCostCents: 0 })),
      invoiceDiscount: input.invoiceDiscount,
      taxRatePct: input.taxRatePct,
    });
    const quoteNo = nextQuoteNo(input.prefix);

    const row = await invoke<QuotationRustRow>("create_quotation", {
      input: {
        quoteNo,
        customerId: input.customer?.id ?? null,
        customerName: input.customer?.name ?? null,
        type: input.type,
        lines: input.lines.map((l) => ({
          productId: l.productId,
          name: l.name,
          qty: l.qty,
          unitPriceCents: l.unitPriceCents,
          discountKind: l.discount?.kind ?? null,
          discountValue: l.discount?.value ?? null,
        })),
        subtotalCents: totals.subtotalCents,
        lineDiscountCents: totals.lineDiscountCents,
        invoiceDiscountCents: totals.invoiceDiscountCents,
        discountTotalCents: totals.discountTotalCents,
        taxRatePct: input.taxRatePct ?? null,
        taxCents: totals.taxCents,
        grandTotalCents: totals.grandTotalCents,
        expiresAt: input.expiresAt,
        createdBy: input.createdBy,
      },
    });
    return { id: row.id, quoteNo: row.quoteNo };
  },

  async listPage(filters: QuotationFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<QuotationDoc>> {
    const [rows, cursor] = await invoke<[QuotationRustRow[], unknown]>("list_quotations", {
      filters: { status: filters.status, customerId: filters.customerId },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByQuoteNo(prefix: string, max = 10): Promise<WithId<QuotationDoc>[]> {
    const rows = await invoke<QuotationRustRow[]>("search_quotations_by_quote_no", { prefix, max });
    return rows.map(toDoc);
  },

  async get(id: string): Promise<WithId<QuotationDoc> | null> {
    const row = await invoke<QuotationRustRow | null>("get_quotation", { id });
    return row ? toDoc(row) : null;
  },

  async convertToSale(quotationId: string, saleId: string): Promise<void> {
    await invoke<void>("convert_quotation_to_sale", { quotationId, saleId });
  },
};
```

- [ ] **Step 2: Write the failing tests**

Create `src/data/repositories/quotations.test.ts`. Mocks `@tauri-apps/api/core`'s `invoke`, matching this codebase's existing repo-test convention (see `src/data/repositories/customers.test.ts` for the exact `vi.mock` shape used across all repo tests):

```ts
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { nextQuoteNo, quotationsRepo } from "./quotations";

describe("nextQuoteNo", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("produces a distinct sequence from nextInvoiceNo's own key", () => {
    localStorage.setItem("novapos.deviceCode", "A");
    const first = nextQuoteNo("QUO");
    const second = nextQuoteNo("QUO");
    expect(first).not.toBe(second);
    expect(localStorage.getItem("novapos.deviceSeq")).toBeNull();
  });
});

describe("quotationsRepo.create", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    localStorage.clear();
  });

  it("throws when there are no lines", async () => {
    await expect(
      quotationsRepo.create({ lines: [], type: "retail", expiresAt: "2026-08-23", createdBy: "u1", prefix: "QUO" }),
    ).rejects.toThrow("Quote is empty");
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("computes totals and calls create_quotation with them", async () => {
    invokeMock.mockResolvedValue({
      id: "q1", quoteNo: "QUO-260809-X001", type: "retail", customerId: null, customerName: null,
      subtotalCents: 200, lineDiscountCents: 0, invoiceDiscountCents: 0, discountTotalCents: 0,
      taxRatePct: null, taxCents: 0, grandTotalCents: 200, status: "open", expiresAt: "2026-08-23",
      convertedSaleId: null, createdBy: "u1", date: "2026-08-09T00:00:00.000Z", lines: [],
    });

    const result = await quotationsRepo.create({
      lines: [{ productId: "p1", name: "Widget", qty: 2, unitPriceCents: 100 }],
      type: "retail",
      expiresAt: "2026-08-23",
      createdBy: "u1",
      prefix: "QUO",
    });

    expect(result).toEqual({ id: "q1", quoteNo: "QUO-260809-X001" });
    expect(invokeMock).toHaveBeenCalledWith(
      "create_quotation",
      expect.objectContaining({ input: expect.objectContaining({ subtotalCents: 200, grandTotalCents: 200 }) }),
    );
  });
});
```

- [ ] **Step 3: Run the tests**

Run: `npx vitest run src/data/repositories/quotations.test.ts`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add src/data/repositories/quotations.ts src/data/repositories/quotations.test.ts
git commit -m "feat(desktop): add quotationsRepo"
```

---

### Task 6: Frontend Quotations page + nav

**Files:**
- Create: `src/features/quotations/QuotationsPage.tsx`
- Create: `src/features/quotations/quotationColumns.tsx`
- Create: `src/features/quotations/QuotationsPage.test.tsx`
- Modify: `src/components/layout/AppSidebar.tsx`
- Modify: `src/app/App.tsx`

**Interfaces:**
- Consumes: `quotationsRepo` (Task 5), `useInfiniteList` (existing, `src/data/useInfiniteList.ts`), `DataTable` (existing, `src/ui/DataTable.tsx`).
- Produces: `/quotations` route, "Quotations" nav item — the page itself is extended by Task 7 (create dialog) and Task 10 (convert button).

- [ ] **Step 1: Write the columns**

Create `src/features/quotations/quotationColumns.tsx`. "Expired" is derived here (never read off a stored field), matching the Global Constraints:

```tsx
import type { ColumnDef } from "@tanstack/react-table";
import type { QuotationDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

type DisplayStatus = "Open" | "Expired" | "Converted";

function displayStatus(q: WithId<QuotationDoc>): DisplayStatus {
  if (q.status === "converted") return "Converted";
  return q.expiresAt < new Date().toISOString() ? "Expired" : "Open";
}

const STATUS_VARIANT: Record<DisplayStatus, "default" | "secondary" | "destructive"> = {
  Open: "default",
  Expired: "destructive",
  Converted: "secondary",
};

export function buildQuotationColumns(opts: {
  onView: (r: WithId<QuotationDoc>) => void;
  onConvert: (r: WithId<QuotationDoc>) => void;
}): ColumnDef<WithId<QuotationDoc>, any>[] {
  return [
    { accessorKey: "quoteNo", header: "Quote #" },
    {
      accessorKey: "date",
      header: "Date",
      cell: ({ getValue }) => getValue<string>().slice(0, 10),
    },
    {
      accessorKey: "customerName",
      header: "Customer",
      cell: ({ getValue }) => getValue<string | undefined>() ?? "Walk-in",
    },
    {
      id: "status",
      header: "Status",
      cell: ({ row }) => {
        const s = displayStatus(row.original);
        return <Badge variant={STATUS_VARIANT[s]}>{s}</Badge>;
      },
    },
    {
      accessorKey: "expiresAt",
      header: "Expires",
      cell: ({ getValue }) => getValue<string>().slice(0, 10),
    },
    {
      accessorKey: "grandTotalCents",
      header: "Total",
      cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
    },
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <div className="flex justify-end gap-2">
          <Button size="sm" variant="outline" onClick={() => opts.onView(row.original)}>
            View
          </Button>
          {row.original.status === "open" && (
            <Button size="sm" onClick={() => opts.onConvert(row.original)}>
              Convert to Sale
            </Button>
          )}
        </div>
      ),
    },
  ];
}
```

- [ ] **Step 2: Write the page**

Create `src/features/quotations/QuotationsPage.tsx`. This task's own deliverable is a working, independently testable list page with "Convert to Sale" navigation — no create flow yet (Task 7 adds a "New quotation" button and its dialog as pure additions to this same file; Task 8 adds a Download PDF action). `viewing` state is captured now (the columns' "View" button needs somewhere to put its selection) even though nothing yet reads it — Task 8 is what renders from it.

```tsx
import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQueryClient } from "@tanstack/react-query";
import { quotationsRepo } from "@/data/repositories/quotations";
import type { QuotationDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { DataTable } from "@/ui/DataTable";
import { useInfiniteList } from "@/data/useInfiniteList";
import { buildQuotationColumns } from "./quotationColumns";

export default function QuotationsPage() {
  const qc = useQueryClient();
  const nav = useNavigate();
  // Read starting in Task 8's Download PDF action -- not destructured yet
  // since tsconfig.app.json's noUnusedLocals rejects an unread binding.
  const [, setViewing] = useState<WithId<QuotationDoc> | null>(null);

  const paged = useInfiniteList(["quotations"], (after) => quotationsRepo.listPage({}, after));
  const invalidate = () => void qc.invalidateQueries({ queryKey: ["quotations"] });

  const columns = useMemo(
    () =>
      buildQuotationColumns({
        onView: (r) => setViewing(r),
        onConvert: (r) => nav(`/pos?fromQuotation=${r.id}`),
      }),
    [nav],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Quotations</h1>
        <Button variant="outline" onClick={invalidate}>
          Refresh
        </Button>
      </div>
      <DataTable
        columns={columns}
        data={paged.rows}
        onEndReached={() => {
          if (paged.hasNextPage && !paged.isFetchingNextPage) void paged.fetchNextPage();
        }}
        loadingMore={paged.isFetchingNextPage}
      />
    </div>
  );
}
```
(`invalidate` needs a real caller in this task itself, not just a declaration Task 7 will later use — `tsconfig.app.json` has `noUnusedLocals: true`, so an unused const fails the build. A "Refresh" button, matching `InvoicesPage.tsx`'s own existing pattern, is the natural fit.)

- [ ] **Step 3: Add the route and nav item**

In `src/components/layout/AppSidebar.tsx`:
- Add `FileSpreadsheet` to the `lucide-react` import list.
- Add a new entry to `ROUTES`, right after Invoices:
```ts
  { path: "/quotations", label: "Quotations", icon: FileSpreadsheet, adminOnly: false },
```

In `src/app/App.tsx`:
- Add `import QuotationsPage from "@/features/quotations/QuotationsPage";` alongside the other page imports.
- Add a new route to `appRoutes`, right after the `/invoices` entry:
```ts
      { path: "/quotations", element: <QuotationsPage /> },
```

- [ ] **Step 4: Write the page test**

Create `src/features/quotations/QuotationsPage.test.tsx`, matching `src/features/invoices/InvoicesPage.test.tsx`'s existing setup (mock `quotationsRepo`, render inside a `QueryClientProvider` + `MemoryRouter`):

```tsx
import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("@/data/repositories/quotations", () => ({
  quotationsRepo: {
    listPage: vi.fn().mockResolvedValue({
      rows: [
        {
          id: "q1", quoteNo: "QUO-260809-A001", type: "retail", customerName: "Ahmed Traders",
          lines: [], subtotalCents: 500, lineDiscountCents: 0, invoiceDiscountCents: 0,
          discountTotalCents: 0, taxCents: 0, grandTotalCents: 500, status: "open",
          expiresAt: "2099-01-01T00:00:00.000Z", createdBy: "u1", date: "2026-08-09T10:00:00.000Z",
        },
      ],
      cursor: null,
    }),
  },
}));

import QuotationsPage from "./QuotationsPage";

describe("QuotationsPage", () => {
  it("lists quotations with their quote number and status", async () => {
    const qc = new QueryClient();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <QuotationsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    expect(await screen.findByText("QUO-260809-A001")).toBeInTheDocument();
    expect(screen.getByText("Ahmed Traders")).toBeInTheDocument();
    expect(screen.getByText("Open")).toBeInTheDocument();
  });
});
```

- [ ] **Step 5: Run the tests**

Run: `npx vitest run src/features/quotations`
Expected: PASS.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 6: Commit**

```bash
git add src/features/quotations/QuotationsPage.tsx src/features/quotations/quotationColumns.tsx src/features/quotations/QuotationsPage.test.tsx src/components/layout/AppSidebar.tsx src/app/App.tsx
git commit -m "feat(desktop): add Quotations page, nav item, and route"
```

---

### Task 7: Frontend Quote form (create dialog)

**Files:**
- Create: `src/features/quotations/QuotationFormDialog.tsx`
- Create: `src/features/quotations/QuotationLinesEditor.tsx`
- Create: `src/features/quotations/QuotationFormDialog.test.tsx`
- Modify: `src/features/quotations/QuotationsPage.tsx`

**Interfaces:**
- Consumes: `quotationsRepo.create` (Task 5); `productsRepo.searchByName`, `customersRepo.searchByName` (existing); `SearchCombobox` (existing, `src/ui/SearchCombobox.tsx`); `DEFAULT_INVOICING`-sourced `quoteValidityDays` via `settingsRepo.watchInvoicing` (existing).
- Produces: adds a "New quotation" button and its create dialog to `QuotationsPage.tsx` (Task 6's page, unmodified otherwise).

- [ ] **Step 1: Write the lines editor**

Create `src/features/quotations/QuotationLinesEditor.tsx`. Modeled on `src/features/purchases/PurchaseLinesEditor.tsx`'s exact interaction shape, but priced by `type` (retail/wholesale tier) instead of cost price — matching `cartStore.ts`'s existing `retailPriceCents`/`wholesalePriceCents` selection:

```tsx
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { productsRepo } from "@/data/repositories/products";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { MoneyInput, MoneyText } from "@/ui/money";

export interface QuotationEditorLine {
  product: WithId<ProductDoc> | null;
  productId: string;
  name: string;
  qty: number;
  unitPriceCents: number;
}

export function QuotationLinesEditor({
  lines,
  onChange,
  type,
}: {
  lines: QuotationEditorLine[];
  onChange: (lines: QuotationEditorLine[]) => void;
  type: "retail" | "wholesale";
}) {
  const set = (i: number, patch: Partial<QuotationEditorLine>) =>
    onChange(lines.map((l, j) => (j === i ? { ...l, ...patch } : l)));

  return (
    <div className="space-y-2">
      {lines.map((l, i) => (
        <div key={i} className="grid grid-cols-[1fr_90px_130px_100px_36px] items-center gap-2">
          <SearchCombobox<WithId<ProductDoc>>
            value={l.product}
            onSelect={(p) =>
              p &&
              set(i, {
                product: p,
                productId: p.id,
                name: p.name,
                unitPriceCents: type === "wholesale" ? p.wholesalePriceCents : p.retailPriceCents,
              })
            }
            search={(prefix) => productsRepo.searchByName(prefix)}
            getLabel={(p) => p.name}
            placeholder="Search product…"
          />
          <Input
            type="number"
            step="any"
            min="0"
            value={l.qty || ""}
            placeholder="Qty"
            onChange={(e) => set(i, { qty: Number(e.target.value) })}
          />
          <MoneyInput valueCents={l.unitPriceCents} onCents={(c) => set(i, { unitPriceCents: c })} />
          <div className="text-right text-sm">
            <MoneyText cents={Math.round(l.qty * l.unitPriceCents) || 0} />
          </div>
          <Button type="button" variant="ghost" size="sm" onClick={() => onChange(lines.filter((_, j) => j !== i))}>
            ✕
          </Button>
        </div>
      ))}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() => onChange([...lines, { product: null, productId: "", name: "", qty: 0, unitPriceCents: 0 }])}
      >
        + Add line
      </Button>
    </div>
  );
}
```

- [ ] **Step 2: Write the form dialog**

Create `src/features/quotations/QuotationFormDialog.tsx`:

```tsx
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { quotationsRepo } from "@/data/repositories/quotations";
import { customersRepo } from "@/data/repositories/customers";
import { settingsRepo } from "@/data/repositories/settings";
import { useAuth } from "@/auth/AuthProvider";
import { DEFAULT_INVOICING, type CustomerDoc, type InvoicingSettings } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { MoneyText } from "@/ui/money";
import { QuotationLinesEditor, type QuotationEditorLine } from "./QuotationLinesEditor";

function defaultExpiry(validityDays: number): string {
  const d = new Date();
  d.setDate(d.getDate() + validityDays);
  return d.toISOString().slice(0, 10);
}

export function QuotationFormDialog({
  open,
  onClose,
  onSaved,
}: {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { uid } = useAuth();
  const [invoicing, setInvoicing] = useState<InvoicingSettings>(DEFAULT_INVOICING);
  const [customer, setCustomer] = useState<WithId<CustomerDoc> | null>(null);
  const [lines, setLines] = useState<QuotationEditorLine[]>([]);
  const [expiresAt, setExpiresAt] = useState("");

  useEffect(() => settingsRepo.watchInvoicing(setInvoicing), []);

  // Mirrors PurchaseFormDialog.tsx's own reset-on-open effect -- this dialog
  // stays mounted for the whole Quotations session, so an abandoned draft
  // would otherwise bleed into the next "New quotation" open.
  useEffect(() => {
    if (open) {
      setCustomer(null);
      setLines([]);
      setExpiresAt(defaultExpiry(invoicing.quoteValidityDays));
    }
  }, [open, invoicing.quoteValidityDays]);

  const type = customer?.type ?? "retail";
  const total = lines.reduce((s, l) => s + (Math.round(l.qty * l.unitPriceCents) || 0), 0);
  const valid = lines.length > 0 && lines.every((l) => l.productId && l.qty > 0) && !!expiresAt;

  async function save() {
    try {
      await quotationsRepo.create({
        lines: lines.map(({ product: _p, ...line }) => line),
        type,
        customer,
        expiresAt: new Date(expiresAt).toISOString(),
        createdBy: uid!,
        prefix: invoicing.quotePrefix,
      });
      toast.success("Quotation saved");
      onSaved();
      onClose();
    } catch (e) {
      toast.error(String(e));
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>New quotation</DialogTitle>
        </DialogHeader>
        <div className="space-y-3">
          <div>
            <Label>Customer (optional)</Label>
            <SearchCombobox<WithId<CustomerDoc>>
              value={customer}
              onSelect={setCustomer}
              allowClear
              search={(prefix) => customersRepo.searchByName(prefix)}
              getLabel={(c) => `${c.name} (${c.type})`}
              placeholder="Search customer…"
            />
          </div>
          <QuotationLinesEditor lines={lines} onChange={setLines} type={type} />
          <div>
            <Label htmlFor="quoteExpiresAt">Valid until</Label>
            <Input id="quoteExpiresAt" type="date" value={expiresAt} onChange={(e) => setExpiresAt(e.target.value)} />
          </div>
          <div className="flex items-center justify-between border-t pt-3">
            <span className="font-semibold">
              Total: <MoneyText cents={total} />
            </span>
            <Button disabled={!valid} onClick={() => void save()}>
              Save quotation
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
```

- [ ] **Step 3: Wire the dialog into `QuotationsPage.tsx`**

In `src/features/quotations/QuotationsPage.tsx`:
- Add `import { QuotationFormDialog } from "./QuotationFormDialog";` and `import { Button } from "@/components/ui/button";`.
- Add a `formOpen` state, alongside the existing `viewing` state: `const [formOpen, setFormOpen] = useState(false);`.
- Add a "New quotation" button to the existing header row, alongside the "Refresh" button Task 6 already added:
```tsx
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Quotations</h1>
        <div className="flex gap-2">
          <Button onClick={() => setFormOpen(true)}>New quotation</Button>
          <Button variant="outline" onClick={invalidate}>
            Refresh
          </Button>
        </div>
      </div>
```
- Add the dialog itself right after the closing `<DataTable ... />` tag:
```tsx
      <QuotationFormDialog open={formOpen} onClose={() => setFormOpen(false)} onSaved={invalidate} />
```
(`viewing` state stays set-but-not-yet-rendered-from until Task 8 adds a Download PDF action driven by it.)

- [ ] **Step 4: Write the form test**

Create `src/features/quotations/QuotationFormDialog.test.tsx`:

```tsx
import { describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const createMock = vi.fn().mockResolvedValue({ id: "q1", quoteNo: "QUO-260809-A001" });
vi.mock("@/data/repositories/quotations", () => ({ quotationsRepo: { create: (...a: unknown[]) => createMock(...a) } }));
vi.mock("@/data/repositories/settings", () => ({
  settingsRepo: {
    watchInvoicing: (cb: (s: unknown) => void) => {
      cb({ quotePrefix: "QUO", quoteValidityDays: 14 });
      return () => {};
    },
  },
}));
vi.mock("@/auth/AuthProvider", () => ({ useAuth: () => ({ uid: "u1" }) }));

import { QuotationFormDialog } from "./QuotationFormDialog";

describe("QuotationFormDialog", () => {
  it("disables Save while there are no lines", () => {
    render(<QuotationFormDialog open onClose={() => {}} onSaved={() => {}} />);
    expect(screen.getByRole("button", { name: "Save quotation" })).toBeDisabled();
  });

  it("defaults the expiry date from quoteValidityDays", () => {
    render(<QuotationFormDialog open onClose={() => {}} onSaved={() => {}} />);
    const input = screen.getByLabelText("Valid until") as HTMLInputElement;
    expect(input.value).not.toBe("");
  });
});
```

- [ ] **Step 5: Run the tests**

Run: `npx vitest run src/features/quotations`
Expected: PASS.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 6: Commit**

```bash
git add src/features/quotations/QuotationFormDialog.tsx src/features/quotations/QuotationLinesEditor.tsx src/features/quotations/QuotationFormDialog.test.tsx src/features/quotations/QuotationsPage.tsx
git commit -m "feat(desktop): add quotation creation dialog"
```

---

### Task 8: PDF integration — `documentType` across all 9 templates

**Files:**
- Modify: `src/invoicing/templates/types.ts`
- Modify: `src/invoicing/templates/shared.ts`
- Modify: `src/invoicing/templates/template1.ts` through `template9.ts`
- Modify: `src/invoicing/templates/templates.test.ts`
- Modify: `src/invoicing/printService.ts`
- Modify: `src/features/quotations/QuotationsPage.tsx`

**Interfaces:**
- Produces: `PrintableSale` type, `documentHeading`/`documentWord` helpers, `InvoiceTemplate`'s new `documentType` parameter, `downloadQuotationPdf`/`quotationToPrintable` — consumed by `QuotationsPage`'s detail dialog (this task) and any future print entry point.

- [ ] **Step 1: Widen the template signature**

In `src/invoicing/templates/types.ts`, replace the whole file:

```ts
import type { TDocumentDefinitions } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings } from "@/data/schemas";
import type { SaleLine } from "@/domain/sale";
import type { Cents } from "@/domain/money";

// A structural subset of SaleDoc -- every field an InvoiceTemplate actually
// reads. SaleDoc satisfies this automatically (it's a strict superset), so
// every existing call site (printService.ts) needs no changes. A quotation
// is adapted into this same shape (see shared.ts's quotationToPrintable)
// instead of templates gaining a second, parallel set of field names to
// read -- paidCents/balanceCents are optional here because a quotation has
// neither; templates must not render them when absent.
export interface PrintableSale {
  invoiceNo: string;
  type: "retail" | "wholesale";
  customerName?: string;
  lines: SaleLine[];
  subtotalCents: Cents;
  discountTotalCents: Cents;
  taxRatePct?: number;
  taxCents: Cents;
  grandTotalCents: Cents;
  paidCents?: Cents;
  balanceCents?: Cents;
  date: string;
}

export type InvoiceTemplate = (
  sale: PrintableSale,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
  documentType: "invoice" | "quotation",
) => TDocumentDefinitions;
```

- [ ] **Step 2: Add the shared heading helpers and the quotation adapter**

In `src/invoicing/templates/shared.ts`, add (near the top, after the imports):

```ts
export function documentWord(documentType: "invoice" | "quotation"): "Invoice" | "Quotation" {
  return documentType === "quotation" ? "Quotation" : "Invoice";
}

export function documentHeading(documentType: "invoice" | "quotation", spaced = false): string {
  const word = documentType === "quotation" ? "QUOTATION" : "INVOICE";
  return spaced ? word.split("").join(" ") : word;
}
```

And add, near the bottom of the file (this is what `QuotationsPage`'s detail dialog and any future print entry point will call to turn a `QuotationDoc` into what `InvoiceTemplate` expects):

```ts
import type { QuotationDoc } from "@/data/schemas";

export function quotationToPrintable(quote: QuotationDoc): PrintableSale {
  return {
    invoiceNo: quote.quoteNo,
    type: quote.type,
    customerName: quote.customerName,
    lines: quote.lines,
    subtotalCents: quote.subtotalCents,
    discountTotalCents: quote.discountTotalCents,
    taxRatePct: quote.taxRatePct,
    taxCents: quote.taxCents,
    grandTotalCents: quote.grandTotalCents,
    date: quote.date,
  };
}
```
(Add `import type { PrintableSale } from "./types";` to this file's existing import block.)

- [ ] **Step 3: Update every template's signature and heading**

For **each** of `template1.ts` through `template9.ts`:
1. Change the function signature from `(sale, business, invoicing, cashierName) => {` to `(sale, business, invoicing, cashierName, documentType) => {`.
2. Import `documentHeading`/`documentWord` from `./shared` (add to the existing `from "./shared"` import list).
3. Replace the literal heading text with a call to `documentHeading`/`documentWord`, matching each template's own casing/spacing exactly:

   - `template1.ts:35`: `{ text: "INVOICE", ... }` → `{ text: documentHeading(documentType), ... }`
   - `template2.ts:84`: `text: "I N V O I C E",` → `text: documentHeading(documentType, true),`
   - `template2.ts:118`: `{ text: "Invoice No.", ... }` → `` { text: `${documentWord(documentType)} No.`, ... } ``
   - `template2.ts:122`: `{ text: "Invoice Date", ... }` → `` { text: `${documentWord(documentType)} Date`, ... } ``
   - `template3.ts:90`: `text: "INVOICE",` → `text: documentHeading(documentType),`
   - `template3.ts:136`: `` text: `Invoice date: ${sale.date.slice(0, 10)}`, `` → `` text: `${documentWord(documentType)} date: ${sale.date.slice(0, 10)}`, ``
   - `template4.ts:21`: `{ text: "INVOICE", ... }` → `{ text: documentHeading(documentType), ... }`
   - `template5.ts:25`: `{ text: "I N V O I C E", ... }` → `{ text: documentHeading(documentType, true), ... }`
   - `template5.ts:63`: `{ text: "INVOICE NO:", ... }` → `` { text: `${documentWord(documentType).toUpperCase()} NO:`, ... } ``
   - `template6.ts:36`: `{ text: "INVOICE", ... }` → `{ text: documentHeading(documentType), ... }`
   - `template7.ts:44`: `{ text: "INVOICE", ... }` → `{ text: documentHeading(documentType), ... }`
   - `template8.ts:23`: `{ text: "I N V O I C E", ... }` → `{ text: documentHeading(documentType, true), ... }`
   - `template8.ts:36`: `{ text: "INVOICE NO:", ... }` → `` { text: `${documentWord(documentType).toUpperCase()} NO:`, ... } ``
   - `template9.ts:35`: `{ text: "INVOICE", ... }` → `{ text: documentHeading(documentType), ... }`
   - `template9.ts:61`: `{ text: "Invoice No:", ... }` → `` { text: `${documentWord(documentType)} No:`, ... } ``

- [ ] **Step 4: Omit the Paid/Balance rows for quotations in templates 1, 2, 3**

Only these three templates render `sale.paidCents`/`sale.balanceCents` (confirmed by grep — templates 4-9 never render them). In each, wrap the existing `["Paid", ...]` row and its following conditional `...(sale.balanceCents > 0 ? [...] : [])` spread in a `documentType === "invoice"` guard.

`template1.ts` (around line 112), change:
```ts
            ["Paid", { text: formatMoney(sale.paidCents), alignment: "right" as const }],
            ...(sale.balanceCents > 0
              ? [[
                  "Balance",
                  { text: formatMoney(sale.balanceCents), alignment: "right" as const, color: "red" },
                ]]
              : []),
```
to:
```ts
            ...(documentType === "invoice"
              ? [
                  ["Paid", { text: formatMoney(sale.paidCents!), alignment: "right" as const }],
                  ...(sale.balanceCents! > 0
                    ? [[
                        "Balance",
                        { text: formatMoney(sale.balanceCents!), alignment: "right" as const, color: "red" },
                      ]]
                    : []),
                ]
              : []),
```
(Read the exact surrounding code in each file first — the table row array syntax and any styling props vary slightly between template1/2/3; preserve each template's own existing cell styling, only change the conditional wrapping and add the `!` non-null assertions since `paidCents`/`balanceCents` are now optional in `PrintableSale`.) Apply the equivalent change in `template2.ts` (around line 183) and `template3.ts` (around line 273).

- [ ] **Step 5: Update `templates.test.ts`**

Rewrite `src/invoicing/templates/templates.test.ts` to pass `documentType` at every call site and add quotation-specific assertions:

```ts
import { describe, expect, it } from "vitest";
import { TEMPLATES } from "./index";
import type { InvoicingSettings } from "@/data/schemas";
import { DEFAULT_INVOICING } from "@/data/schemas";
import type { PrintableSale } from "./types";

const sale: PrintableSale = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [
    {
      productId: "p",
      name: "Rice",
      qty: 2,
      unitPriceCents: 110000,
      unitCostCents: 90000,
      discount: null,
    },
  ],
  subtotalCents: 220000,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 220000,
  paidCents: 220000,
  balanceCents: 0,
  date: "2026-07-20T10:00:00.000Z",
};

const quote: PrintableSale = { ...sale, invoiceNo: "QUO-260720-A001" };
delete (quote as { paidCents?: number }).paidCents;
delete (quote as { balanceCents?: number }).balanceCents;

describe("invoice templates", () => {
  for (const [name, tpl] of Object.entries(TEMPLATES)) {
    it(`${name} renders invoice number and totals`, () => {
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, DEFAULT_INVOICING, undefined, "invoice"));
      expect(def).toContain("INV-260720-A001");
      expect(def).toContain("Rs 2,200.00");
      expect(def).toContain("Nova Mart");
    });

    it(`${name} respects showBusinessContact = false`, () => {
      const business = { name: "Nova Mart", address: "Hidden Address", phone: "0000000000" };
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showBusinessContact: false };
      const def = JSON.stringify(tpl(sale, business, invoicing, undefined, "invoice"));
      expect(def).not.toContain("Hidden Address");
      expect(def).not.toContain("0000000000");
    });

    it(`${name} respects showCashierName = true with a provided name`, () => {
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showCashierName: true };
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, invoicing, "Jane Cashier", "invoice"));
      expect(def).toContain("Jane Cashier");
    });

    it(`${name} uses the accent color`, () => {
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, accentColor: "#ff5500" };
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, invoicing, undefined, "invoice"));
      expect(def).toContain("#ff5500");
    });

    it(`${name} renders the business logo when set`, () => {
      const business = { name: "Nova Mart", logoDataUrl: "data:image/png;base64,FAKE_LOGO_BYTES" };
      const def = JSON.stringify(tpl(sale, business, DEFAULT_INVOICING, undefined, "invoice"));
      expect(def).toContain("FAKE_LOGO_BYTES");
    });

    it(`${name} renders QUOTATION (not INVOICE) for a quotation document`, () => {
      const def = JSON.stringify(tpl(quote, { name: "Nova Mart" }, DEFAULT_INVOICING, undefined, "quotation"));
      expect(def.toUpperCase()).toContain("QUOTATION");
      expect(def).toContain("QUO-260720-A001");
    });
  }
});
```

- [ ] **Step 6: Update `printService.ts`**

In `src/invoicing/printService.ts`:
- Pass `"invoice"` as the 5th argument at both existing `TEMPLATES[invoicing.template](...)` call sites (in `downloadInvoicePdf` and `printInvoicePdf`).
- Add a new exported function, mirroring `downloadInvoicePdf` exactly but for quotations:
```ts
import { quotationToPrintable } from "./templates/shared";
import type { QuotationDoc } from "@/data/schemas";

export async function downloadQuotationPdf(
  quote: QuotationDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
): Promise<void> {
  const filename = `${quote.quoteNo}.pdf`;
  try {
    const def = TEMPLATES[invoicing.template](quotationToPrintable(quote), business, invoicing, undefined, "quotation");
    const buffer = await pdfMake.createPdf(def).getBuffer();
    const savedPath = await invoke<string>("save_bytes_to_downloads", {
      bytes: Array.from(buffer),
      filename,
    });
    toast.success(`Saved ${savedPath}`);
  } catch (e) {
    toast.error(`Failed to save quotation PDF: ${e instanceof Error ? e.message : String(e)}`);
  }
}
```

- [ ] **Step 7: Add the quotation detail dialog and a Download PDF action**

In `src/features/quotations/QuotationsPage.tsx`, first change `const [, setViewing] = useState<WithId<QuotationDoc> | null>(null);` back to `const [viewing, setViewing] = useState<WithId<QuotationDoc> | null>(null);` — this task is what finally reads `viewing`, so it needs the binding. Then add an inline print action wired to it (right after the closing `<QuotationFormDialog ... />` tag Task 7 added):
```tsx
      {viewing && (
        <Button
          variant="outline"
          onClick={() => void downloadQuotationPdf(viewing, business, invoicing)}
        >
          Download PDF
        </Button>
      )}
```
Add `business`/`invoicing` state to the page the same way `InvoicesPage.tsx` does (`useState(DEFAULT_BUSINESS)`/`useState(DEFAULT_INVOICING)` + `settingsRepo.watchBusiness`/`watchInvoicing` in a `useEffect`), and import `downloadQuotationPdf` from `@/invoicing/printService`. (A full modal detail view matching `InvoiceDetailDialog` is explicitly out of scope for this plan — this inline action is enough to prove the PDF pipeline works end-to-end; a richer detail dialog can follow later without touching the PDF plumbing this task builds.)

- [ ] **Step 8: Run the full frontend suite**

Run: `npx vitest run`
Expected: all pass, including the extended `templates.test.ts` (54 test cases: 6 assertions × 9 templates).

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 9: Commit**

```bash
git add src/invoicing/templates/types.ts src/invoicing/templates/shared.ts src/invoicing/templates/template1.ts src/invoicing/templates/template2.ts src/invoicing/templates/template3.ts src/invoicing/templates/template4.ts src/invoicing/templates/template5.ts src/invoicing/templates/template6.ts src/invoicing/templates/template7.ts src/invoicing/templates/template8.ts src/invoicing/templates/template9.ts src/invoicing/templates/templates.test.ts src/invoicing/printService.ts src/features/quotations/QuotationsPage.tsx
git commit -m "feat(desktop): render QUOTATION documents through the existing invoice templates"
```

---

### Task 9: Settings UI

**Files:**
- Modify: `src/features/settings/InvoicingTab.tsx`
- Modify: `src/features/settings/InvoicingTab.test.tsx`

**Interfaces:**
- Consumes: `quotePrefix`/`quoteValidityDays` fields on `invoicingSettingsSchema` (Task 4).

- [ ] **Step 1: Add the two fields**

In `src/features/settings/InvoicingTab.tsx`, add right after the existing invoice-prefix field block (`invPrefix`):
```tsx
      <div>
        <Label htmlFor="quotePrefix">Quotation number prefix</Label>
        <Input id="quotePrefix" {...form.register("quotePrefix")} />
        {form.formState.errors.quotePrefix && (
          <p className="text-sm text-red-600">{form.formState.errors.quotePrefix.message}</p>
        )}
      </div>
      <div>
        <Label htmlFor="quoteValidityDays">Quote validity (days)</Label>
        <Input
          id="quoteValidityDays"
          type="number"
          min={1}
          max={365}
          {...form.register("quoteValidityDays", { valueAsNumber: true })}
        />
        {form.formState.errors.quoteValidityDays && (
          <p className="text-sm text-red-600">{form.formState.errors.quoteValidityDays.message}</p>
        )}
      </div>
```

- [ ] **Step 2: Extend the test**

In `src/features/settings/InvoicingTab.test.tsx`, add a test alongside the existing prefix-persistence test:
```tsx
  it("persists the quote prefix and validity fields", async () => {
    const user = userEvent.setup();
    render(<InvoicingTab />);

    const quotePrefixInput = await screen.findByLabelText("Quotation number prefix");
    await user.clear(quotePrefixInput);
    await user.type(quotePrefixInput, "EST");

    const validityInput = screen.getByLabelText("Quote validity (days)");
    await user.clear(validityInput);
    await user.type(validityInput, "30");

    await user.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => {
      expect(saveInvoicingMock).toHaveBeenCalledWith(
        expect.objectContaining({ quotePrefix: "EST", quoteValidityDays: 30 }),
      );
    });
  });
```
(Match this test's exact mock/setup names — `saveInvoicingMock`, the render helper, `waitFor` import — to whatever the existing prefix test in this same file already uses; read that test first and copy its scaffolding rather than guessing.)

- [ ] **Step 3: Run the tests**

Run: `npx vitest run src/features/settings/InvoicingTab.test.tsx`
Expected: PASS (this also resolves the expected failure noted in Task 4 Step 3).

- [ ] **Step 4: Commit**

```bash
git add src/features/settings/InvoicingTab.tsx src/features/settings/InvoicingTab.test.tsx
git commit -m "feat(desktop): add quotation prefix and validity settings fields to Invoicing tab"
```

---

### Task 10: Convert to Sale — POS pre-fill

**Files:**
- Modify: `src/features/pos/PosPage.tsx`
- Modify: `src/features/pos/PosPage.test.tsx`

**Interfaces:**
- Consumes: `quotationsRepo.get`/`convertToSale` (Task 5); `cartStore` (existing — `addProduct`/`setCustomer`/`clear` etc., read but not modified).

- [ ] **Step 1: Add the pre-fill effect**

In `src/features/pos/PosPage.tsx`:
- Add `import { useSearchParams } from "react-router-dom";` (merge with the existing `react-router-dom` import).
- Add `import { quotationsRepo } from "@/data/repositories/quotations";`.
- Add `import { customersRepo } from "@/data/repositories/customers";` if not already imported (it already is, per the existing file).
- Add state and an effect, right after the existing `useEffect(() => settingsRepo.watchBusiness(...), [])`:
```tsx
  const [searchParams, setSearchParams] = useSearchParams();
  const [fromQuotationId, setFromQuotationId] = useState<string | null>(null);

  useEffect(() => {
    const fromQuotation = searchParams.get("fromQuotation");
    if (!fromQuotation) return;
    void (async () => {
      const quote = await quotationsRepo.get(fromQuotation);
      if (!quote) {
        toast.error("Could not find that quotation");
        return;
      }
      cart.clear();
      for (const line of quote.lines) {
        const product = await productsRepo.get(line.productId);
        if (product) cart.addProduct(product, line.qty);
      }
      if (quote.customerId) {
        const customer = await customersRepo.searchByName(quote.customerName ?? "");
        const match = customer.find((c) => c.id === quote.customerId);
        if (match) cart.setCustomer(match);
      }
      setFromQuotationId(quote.id);
      const next = new URLSearchParams(searchParams);
      next.delete("fromQuotation");
      setSearchParams(next, { replace: true });
    })();
  }, [searchParams]);
```
(This requires `cartStore`'s `addProduct` to accept an optional starting quantity — check its current signature in `src/features/pos/cartStore.ts` first: if `addProduct(p: WithId<ProductDoc>)` currently always adds exactly 1 unit and has no quantity parameter, extend it to `addProduct(p: WithId<ProductDoc>, qty = 1)`, incrementing by `qty` instead of a hardcoded `1` — check every existing call site of `addProduct` in `PosPage.tsx`/`cartStore.test.ts` still passes with the new optional parameter defaulting to the old behavior.)
- Add `import { productsRepo } from "@/data/repositories/products";` if not already present.

- [ ] **Step 2: Call `convertToSale` on successful commit**

In `PosPage.tsx`'s `complete()` function, right after the existing `if (result) nav(...)` line, add:
```tsx
      if (result && fromQuotationId) {
        await quotationsRepo.convertToSale(fromQuotationId, result.id);
        setFromQuotationId(null);
      }
```

- [ ] **Step 3: Update the existing test**

In `src/features/pos/PosPage.test.tsx`, add a test mocking `quotationsRepo.get` and asserting the cart is pre-filled when the page mounts with `?fromQuotation=q1` in its route (match this file's existing router-mocking setup — likely `MemoryRouter initialEntries={["/pos?fromQuotation=q1"]}`, read the file's current test setup first and follow its exact pattern for mocking `productsRepo`/`cart` state rather than guessing a new one).

- [ ] **Step 4: Run the tests**

Run: `npx vitest run src/features/pos`
Expected: PASS.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 5: Commit**

```bash
git add src/features/pos/PosPage.tsx src/features/pos/PosPage.test.tsx
git commit -m "feat(desktop): pre-fill POS cart from a quotation and mark it converted on sale"
```

---

### Task 11: E2E coverage and full regression pass

**Files:**
- Create: `e2e/specs/11-quotations.spec.ts`

**Interfaces:**
- Consumes: all of Tasks 1-10.

- [ ] **Step 1: Write the spec**

Create `e2e/specs/11-quotations.spec.ts`, following `e2e/specs/06-purchases.spec.ts`'s structure (real product/category setup, then exercise the new feature, then clean up):

```ts
import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, createCategory, createProduct, removeProduct, removeCategory } from "../helpers";

test("create a quotation, see it listed as Open, convert it to a sale via POS, see it Converted", async () => {
  const page = await connectToApp();
  await login(page);

  const categoryName = `E2E Quote Category ${Date.now()}`;
  await createCategory(page, categoryName);
  const productName = `E2E Quote Product ${Date.now()}`;
  await createProduct(page, {
    name: productName,
    sku: `E2E-QUO-${Date.now()}`,
    categoryName,
    retailPrice: "75.00",
    wholesalePrice: "60.00",
    openingStock: "10",
  });

  await navigateTo(page, "Quotations");
  await page.getByRole("button", { name: "New quotation" }).click();
  await page.getByPlaceholder("Search product…").click();
  await page.getByPlaceholder("Search product…").fill(productName);
  await page.getByRole("option", { name: new RegExp(productName) }).click();
  await page.locator("input[placeholder='Qty']").fill("2");
  await page.getByRole("button", { name: "Save quotation" }).click();
  await expect(page.getByText("Quotation saved")).toBeVisible({ timeout: 10_000 });

  const row = page.getByRole("row", { name: /QUO-/ });
  await expect(row).toBeVisible({ timeout: 10_000 });
  await expect(row.getByText("Open")).toBeVisible();

  await row.getByRole("button", { name: "Convert to Sale" }).click();
  await expect(page).toHaveURL(/\/pos/);
  await expect(page.getByRole("row", { name: new RegExp(productName) })).toBeVisible({ timeout: 10_000 });

  await page.getByRole("button", { name: "Pay (F9)" }).click();
  await page.getByRole("button", { name: "CASH" }).click();
  await page.locator("#amount-tendered").fill("150.00");
  await page.getByRole("button", { name: "Complete sale (Enter)" }).click();
  await expect(page.getByRole("dialog")).toBeVisible({ timeout: 15_000 });
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();

  await navigateTo(page, "Quotations");
  const convertedRow = page.getByRole("row", { name: /QUO-/ });
  await expect(convertedRow.getByText("Converted")).toBeVisible({ timeout: 10_000 });

  await removeProduct(page, productName);
  await removeCategory(page, categoryName);
});
```

- [ ] **Step 2: Run this spec alone**

Run: `npm run test:e2e -- --reporter=list --grep "11-quotations"`
Expected: PASS.

- [ ] **Step 3: Run the full backend and frontend suites**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all pass (rerun once if the known pre-existing `categories_test` shared-Postgres flake appears).

Run: `npx vitest run`
Expected: all pass.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 4: Run the full e2e suite**

Run: `npm run test:e2e -- --reporter=list`
Expected: all 14 specs pass (13 existing + this new one) — final end-to-end proof quotations coexist correctly with the rest of the app.

- [ ] **Step 5: Commit**

```bash
git add e2e/specs/11-quotations.spec.ts
git commit -m "test(desktop): add e2e coverage for quotation creation and conversion to sale"
```
