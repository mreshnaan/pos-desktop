use crate::auth::{require_admin, SessionState};
use crate::commands::sync::enqueue_outbox_tx;
use crate::models::{Purchase, PurchaseLine, PurchaseWithLines};
use crate::pagination::{decode_cursor, encode_cursor};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use std::collections::HashMap;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordPurchaseLine {
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_cost_cents: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordPurchaseInput {
    pub supplier_id: Option<String>,
    pub supplier_name: Option<String>,
    pub lines: Vec<RecordPurchaseLine>,
    pub created_by: String,
}

const PURCHASE_COLUMNS: &str = "id, supplier_id, supplier_name, total_cents, date, created_by";

async fn lines_for_purchases(pool: &SqlitePool, purchase_ids: &[String]) -> Result<HashMap<String, Vec<PurchaseLine>>, String> {
    if purchase_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders = purchase_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT id, purchase_id, product_id, name, qty, unit_cost_cents FROM purchase_lines WHERE purchase_id IN ({placeholders})"
    );
    let mut query = sqlx::query_as::<_, PurchaseLine>(&sql);
    for id in purchase_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await.map_err(|e| e.to_string())?;
    let mut by_purchase: HashMap<String, Vec<PurchaseLine>> = HashMap::new();
    for row in rows {
        by_purchase.entry(row.purchase_id.clone()).or_default().push(row);
    }
    Ok(by_purchase)
}

fn attach_lines(purchases: Vec<Purchase>, mut lines_by_purchase: HashMap<String, Vec<PurchaseLine>>) -> Vec<PurchaseWithLines> {
    purchases
        .into_iter()
        .map(|purchase| {
            let lines = lines_by_purchase.remove(&purchase.id).unwrap_or_default();
            PurchaseWithLines { purchase, lines }
        })
        .collect()
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseFilters {
    pub supplier_id: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

pub(crate) async fn do_list_purchases(
    pool: &SqlitePool,
    filters: PurchaseFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<PurchaseWithLines>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let mut clauses = String::new();
    if filters.supplier_id.is_some() {
        clauses.push_str(" AND supplier_id = ?");
    }
    if filters.date_from.is_some() {
        clauses.push_str(" AND date >= ?");
    }
    if filters.date_to.is_some() {
        clauses.push_str(" AND date <= ?");
    }
    let cursor_clause = if after.is_some() { " AND (date, id) < (?, ?)" } else { "" };
    let sql = format!("SELECT {PURCHASE_COLUMNS} FROM purchases WHERE 1=1{clauses}{cursor_clause} ORDER BY date DESC, id DESC LIMIT ?");

    let mut query = sqlx::query_as::<_, Purchase>(&sql);
    if let Some(v) = &filters.supplier_id { query = query.bind(v); }
    if let Some(v) = &filters.date_from { query = query.bind(v); }
    if let Some(v) = &filters.date_to { query = query.bind(v); }
    if let Some(a) = &after {
        let cursor = decode_cursor(a)?;
        query = query.bind(cursor.sort_value).bind(cursor.id);
    }
    let mut rows = query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let has_more = (rows.len() as i64) > page_size;
    rows.truncate(page_size as usize);
    let next_cursor = if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.date, &last.id)) };

    let purchase_ids: Vec<String> = rows.iter().map(|p| p.id.clone()).collect();
    let lines_by_purchase = lines_for_purchases(pool, &purchase_ids).await?;
    Ok((attach_lines(rows, lines_by_purchase), next_cursor))
}

pub(crate) async fn do_get_purchase(pool: &SqlitePool, id: String) -> Result<Option<PurchaseWithLines>, String> {
    let sql = format!("SELECT {PURCHASE_COLUMNS} FROM purchases WHERE id = ?");
    let purchase: Option<Purchase> = sqlx::query_as(&sql).bind(&id).fetch_optional(pool).await.map_err(|e| e.to_string())?;
    match purchase {
        None => Ok(None),
        Some(purchase) => {
            let lines_by_purchase = lines_for_purchases(pool, &[id]).await?;
            Ok(Some(attach_lines(vec![purchase], lines_by_purchase).into_iter().next().unwrap()))
        }
    }
}

#[tauri::command]
pub async fn list_purchases(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    filters: PurchaseFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<PurchaseWithLines>, Option<String>), String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_list_purchases(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn get_purchase(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    id: String,
) -> Result<Option<PurchaseWithLines>, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_get_purchase(pool.inner(), id).await
}

// Direct Rust port of src/domain/costing.ts's weightedAverageCost -- same
// formula, same edge case (oldQty <= 0 returns addCostCents directly, i.e. a
// brand-new product's first purchase just sets its cost, no averaging).
fn weighted_average_cost(old_qty: f64, old_cost_cents: i64, add_qty: f64, add_cost_cents: i64) -> i64 {
    if old_qty <= 0.0 {
        return add_cost_cents;
    }
    ((old_qty * old_cost_cents as f64 + add_qty * add_cost_cents as f64) / (old_qty + add_qty)).round() as i64
}

pub(crate) async fn do_record_purchase(pool: &SqlitePool, input: RecordPurchaseInput) -> Result<PurchaseWithLines, String> {
    if input.lines.is_empty() {
        return Err("a purchase must have at least one line".to_string());
    }
    if input.lines.iter().any(|l| l.qty <= 0.0) {
        return Err("purchase qty must be > 0".to_string());
    }
    if let Some(supplier_id) = &input.supplier_id {
        crate::commands::suppliers::do_get_supplier(pool, supplier_id.clone())
            .await?
            .ok_or_else(|| format!("unknown supplier {supplier_id}"))?;
    }
    let mut current_products = Vec::with_capacity(input.lines.len());
    for l in &input.lines {
        let product = crate::commands::products::do_get_product(pool, l.product_id.clone())
            .await?
            .ok_or_else(|| format!("unknown product {}", l.product_id))?;
        current_products.push(product);
    }

    let id = uuid::Uuid::new_v4().to_string();
    let date = chrono::Utc::now().to_rfc3339();
    let total_cents: i64 = input.lines.iter().map(|l| (l.qty * l.unit_cost_cents as f64).round() as i64).sum();

    // Line ids are generated up front (not inside the loop below) so the SAME
    // id is used for each line's local INSERT and its entry in the purchase's
    // outbox "lines" array -- push_purchase_upsert (Task 5) reads an "id" per
    // line and uses it as the remote row's primary key, so a push retry after
    // a partial failure must always resend the identical ids. Mirrors
    // do_commit_sale's identical line_ids/lines_json pattern exactly.
    let line_ids: Vec<String> = input.lines.iter().map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let lines_json: Vec<serde_json::Value> = input
        .lines
        .iter()
        .zip(&line_ids)
        .map(|(l, line_id)| {
            json!({ "id": line_id, "productId": l.product_id, "name": l.name, "qty": l.qty, "unitCostCents": l.unit_cost_cents })
        })
        .collect();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query("INSERT INTO purchases (id, supplier_id, supplier_name, total_cents, date, created_by) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&id).bind(&input.supplier_id).bind(&input.supplier_name).bind(total_cents).bind(&date).bind(&input.created_by)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    // "lines" is nested inside this SAME payload -- purchase_lines rows are
    // not independently synced, exactly mirroring sale_lines/do_commit_sale.
    // See push_purchase_upsert (Task 5), which reads this array to also
    // insert the remote purchase_lines rows in the same push.
    let purchase_payload = json!({
        "id": id, "supplierId": input.supplier_id, "supplierName": input.supplier_name,
        "totalCents": total_cents, "date": date, "createdBy": input.created_by, "lines": lines_json,
    });
    enqueue_outbox_tx(&mut tx, "purchases", "upsert", &id, &purchase_payload).await.map_err(|e| e.to_string())?;

    for ((l, current), line_id) in input.lines.iter().zip(&current_products).zip(&line_ids) {
        sqlx::query("INSERT INTO purchase_lines (id, purchase_id, product_id, name, qty, unit_cost_cents) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(line_id).bind(&id).bind(&l.product_id).bind(&l.name).bind(l.qty).bind(l.unit_cost_cents)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        let new_cost = weighted_average_cost(current.stock_qty, current.cost_price_cents, l.qty, l.unit_cost_cents);

        sqlx::query("UPDATE products SET stock_qty = stock_qty + ?, cost_price_cents = ? WHERE id = ?")
            .bind(l.qty).bind(new_cost).bind(&l.product_id)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        let movement_id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO stock_movements (id, product_id, kind, qty_delta, ref_id, date, by) VALUES (?, ?, 'purchase', ?, ?, ?, ?)")
            .bind(&movement_id).bind(&l.product_id).bind(l.qty).bind(&id).bind(&date).bind(&input.created_by)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;
        let movement_payload = json!({
            "id": movement_id, "productId": l.product_id, "kind": "purchase",
            "qtyDelta": l.qty, "refId": id, "date": date, "by": input.created_by,
        });
        enqueue_outbox_tx(&mut tx, "stock_movements", "upsert", &movement_id, &movement_payload).await.map_err(|e| e.to_string())?;

        let delta_payload = json!({ "productId": l.product_id, "delta": l.qty, "movementId": movement_id });
        enqueue_outbox_tx(&mut tx, "products", "stock_delta", &l.product_id, &delta_payload).await.map_err(|e| e.to_string())?;

        // Weighted-average cost travels as an ordinary FULL-ROW products
        // upsert -- matches the real app's own accepted client-computed-cost
        // race (design spec §5), not a server-recomputed delta. Every other
        // field is carried unchanged from the preflight-fetched row; only
        // cost_price_cents (and updated_at) reflect this purchase's effect.
        // stock_qty is deliberately absent -- only stock_delta may change it.
        let product_payload = json!({
            "id": current.id, "name": current.name, "sku": current.sku, "categoryId": current.category_id,
            "unit": current.unit, "costPriceCents": new_cost, "retailPriceCents": current.retail_price_cents,
            "wholesalePriceCents": current.wholesale_price_cents, "lowStockThreshold": current.low_stock_threshold,
            "active": current.active, "updatedAt": chrono::Utc::now().to_rfc3339(),
        });
        enqueue_outbox_tx(&mut tx, "products", "upsert", &l.product_id, &product_payload).await.map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    do_get_purchase(pool, id).await?.ok_or_else(|| "purchase vanished immediately after insert".to_string())
}

#[tauri::command]
pub async fn record_purchase(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    input: RecordPurchaseInput,
) -> Result<PurchaseWithLines, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_record_purchase(pool.inner(), input).await
}

#[cfg(test)]
#[path = "purchases_test.rs"]
mod tests;
