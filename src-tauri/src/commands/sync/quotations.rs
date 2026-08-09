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

    // Without bumping updated_at here, a peer that already pulled this
    // quotation before it converted would never see the conversion --
    // pull_quotations' cursor is `WHERE updated_at > $cursor`, and Postgres
    // never touches this column on its own. Uses the server's own now()
    // (not a client-supplied timestamp) so it's guaranteed to be later than
    // push_quotation_upsert's own DEFAULT now() at creation -- a client
    // clock could otherwise land earlier than the server's insert time and
    // never clear the cursor.
    sqlx::query("UPDATE quotations SET status = 'converted', converted_sale_id = $1::uuid, updated_at = now() WHERE id = $2::uuid")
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
