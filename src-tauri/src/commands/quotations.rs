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
