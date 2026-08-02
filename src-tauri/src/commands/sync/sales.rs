use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const SALES_CURSOR_KEY: &str = "sales_last_pulled_at";

// sale_lines travel nested inside this SAME payload (the "lines" array) and
// are pushed as one unit -- there is no separate sale_lines outbox entry
// (see do_commit_sale, Task 3). A sale is created once and never edited
// after the fact by this codebase, so ON CONFLICT (id) DO NOTHING is
// appropriate, mirroring push_payment_upsert/push_stock_movement_upsert.
//
// Review Fix (Task 5 Important finding): the `sales` INSERT and every
// `sale_lines` INSERT below used to be separate, un-transacted statements
// against `remote` -- a peer device's pull_and_apply, racing in the narrow
// window between the sale row committing and its lines committing, could
// read the sale with zero or partial lines. Because pull_sales only
// re-fetches lines the FIRST time it sees a given sale locally
// (`rows_affected() == 1` on that device's own local insert -- see
// pull_sales below), that peer would never backfill the missing lines on a
// later pull either. Wrapping the sale row and all its lines in one Postgres
// transaction (`remote.begin()` / `.execute(&mut *tx)` / `tx.commit()`,
// mirroring do_commit_sale's own transactional shape in commands/sales.rs)
// guarantees any peer's pull always observes either the complete sale or
// nothing at all. See push_sale_upsert_pushes_the_sale_and_all_its_lines_together below.
pub(super) async fn push_sale_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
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

    let mut tx = remote.begin().await.map_err(|e| e.to_string())?;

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
    .execute(&mut *tx)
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
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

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
//
// Review Fix (Task 5 Important finding): the per-sale `sales` INSERT and its
// `sale_lines` INSERTs below used to be separate, un-transacted (autocommitting)
// statements against `local`. If the process crashed (or a line insert
// errored) between the sale committing and its lines committing, the sale
// would exist locally with no lines -- and because the `rows_affected() == 0`
// check just below only re-fetches lines the FIRST time a sale is inserted
// locally, a retry would see the sale row already present, skip it, and never
// backfill the missing lines, ever. Wrapping each sale's local INSERT and all
// its sale_lines INSERTs in one SQLite transaction (`local.begin()` /
// `.execute(&mut *tx)` / `tx.commit()` per sale) guarantees a sale is only
// ever locally visible together with all of its lines.
pub(super) async fn pull_sales(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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

        // Lines are fetched from remote BEFORE the local transaction opens --
        // remote is a separate pool/connection from local, so there is nothing
        // to gain by delaying this read, and it keeps the local transaction as
        // short as possible.
        let lines: Vec<SaleLinePullRow> = sqlx::query_as(
            "SELECT id::text, sale_id::text, product_id::text, name, qty, unit_price_cents, unit_cost_cents,
                    discount_kind, discount_value
             FROM sale_lines WHERE sale_id = $1::uuid",
        )
        .bind(&row.id)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;

        let mut tx = local.begin().await.map_err(|e| e.to_string())?;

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
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

        if result.rows_affected() == 0 {
            // already have this sale locally (e.g. it's the device that
            // created it) -- nothing to commit, but still release the
            // transaction cleanly rather than leaving it open.
            tx.commit().await.map_err(|e| e.to_string())?;
            continue;
        }
        applied += 1;

        for l in &lines {
            sqlx::query(
                "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents,
                                          discount_kind, discount_value)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO NOTHING",
            )
            .bind(&l.id).bind(&l.sale_id).bind(&l.product_id).bind(&l.name).bind(l.qty)
            .bind(l.unit_price_cents as i64).bind(l.unit_cost_cents as i64).bind(&l.discount_kind).bind(l.discount_value)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
        }

        tx.commit().await.map_err(|e| e.to_string())?;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SALES_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
