use crate::auth::{scope_cashier_filter, SessionState};
use crate::commands::sync::enqueue_outbox_tx;
use crate::models::{Sale, SaleLine, SaleWithLines};
use crate::pagination::{decode_cursor, encode_cursor};
use chrono::Datelike;
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use std::collections::HashMap;
use tauri::State;

// Mirrors src/domain/invoiceNumber.ts's dateKey() exactly: YYMMDD from LOCAL
// device time, not UTC. summaries.date_key is a calendar-day bucket meant to
// match DashboardPage.tsx's own `dateKey(new Date())` (local-time `Date`
// getters) -- every other date/updated_at field in this codebase is
// deliberately UTC (absolute instants), but a day-bucket key needs local-day
// semantics or "today" could silently land in the wrong bucket near a local
// midnight. pub(crate) so sync.rs's pull_summaries can call this directly to
// clamp its cursor advancement to never exceed "today" (per this device's own
// clock) -- guarding against a peer device's briefly-skewed clock writing a
// future-dated date_key that would otherwise make every other device's
// cursor jump past it, permanently stranding that day's data on those other
// devices. See pull_summaries's cursor-clamp comment in sync.rs.
pub(crate) fn today_local_date_key() -> String {
    let now = chrono::Local::now();
    format!("{:02}{:02}{:02}", now.year() % 100, now.month(), now.day())
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SaleFilters {
    pub status: Option<String>,
    pub customer_id: Option<String>,
    pub cashier_id: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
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
    session: State<'_, SessionState>,
    mut filters: SaleFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<SaleWithLines>, Option<String>), String> {
    filters.cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), filters.cashier_id.as_deref())?;
    do_list_sales(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn search_sales_by_invoice_no(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    prefix: String,
    max: i64,
    cashier_id: Option<String>,
) -> Result<Vec<SaleWithLines>, String> {
    let cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), cashier_id.as_deref())?;
    do_search_sales_by_invoice_no(pool.inner(), prefix, max, cashier_id).await
}

#[tauri::command]
pub async fn get_sale(pool: State<'_, SqlitePool>, id: String) -> Result<Option<SaleWithLines>, String> {
    do_get_sale(pool.inner(), id).await
}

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
    // The real (Firestore-backed) salesRepo.commitSale DERIVES paidCents/
    // balanceCents from grandTotalCents by construction (paidCents =
    // min(input.paidCents, grandTotalCents); balanceCents = grandTotalCents -
    // paidCents), so paid + balance == grandTotal always holds. This command
    // instead trusts client-supplied fields verbatim, so it must reject an
    // inconsistent triple here -- before any write -- rather than silently
    // committing a customer balance and ledger entry that disagree with the
    // sale row.
    if input.paid_cents + input.balance_cents != input.grand_total_cents {
        return Err(format!(
            "paid_cents ({}) + balance_cents ({}) must equal grand_total_cents ({})",
            input.paid_cents, input.balance_cents, input.grand_total_cents
        ));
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
        let product = crate::commands::products::do_get_product(pool, l.product_id.clone())
            .await?
            .ok_or_else(|| format!("unknown product {}", l.product_id))?;
        if l.qty > product.stock_qty {
            return Err(format!(
                "insufficient stock for {}: {} available, {} requested",
                product.name, product.stock_qty, l.qty
            ));
        }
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

    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_sale(pool, id).await?.ok_or_else(|| "sale vanished immediately after insert".to_string())
}

#[tauri::command]
pub async fn commit_sale(pool: State<'_, SqlitePool>, input: CommitSaleInput) -> Result<SaleWithLines, String> {
    do_commit_sale(pool.inner(), input).await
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
pub async fn get_my_sales_total(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    cashier_id: String,
    date_from: String,
    date_to: String,
) -> Result<(i64, i64), String> {
    let cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), Some(cashier_id.as_str()))?
        .ok_or_else(|| "scope_cashier_filter returned None for a Some request".to_string())?;
    do_get_my_sales_total(pool.inner(), cashier_id, date_from, date_to).await
}

#[cfg(test)]
#[path = "sales_test.rs"]
mod tests;
