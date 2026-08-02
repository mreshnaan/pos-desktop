use crate::commands::sync::enqueue_outbox_tx;
use crate::models::Product;
use crate::pagination::{decode_cursor, encode_cursor};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductFilters {
    pub category_id: Option<String>,
    pub max_stock: Option<f64>,
}

pub(crate) async fn do_list_products(
    pool: &SqlitePool,
    filters: ProductFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Product>, Option<String>), String> {
    // Fetch one extra row beyond page_size so we can tell whether there is a
    // further page to cursor into, without it the last page (when it happens
    // to contain exactly page_size rows) would be indistinguishable from a
    // non-final page and would wrongly emit a next cursor.
    let fetch_size = page_size + 1;
    // Conditionally appended to every branch's WHERE clause, matching the
    // Firestore repo's `where("categoryId", "==", filters.categoryId)`
    // behavior when a category filter is present.
    const CATEGORY_CLAUSE: &str = " AND category_id = ?";
    let category_clause = if filters.category_id.is_some() { CATEGORY_CLAUSE } else { "" };
    let mut rows: Vec<Product> = if let Some(max_stock) = filters.max_stock {
        match after {
            Some(a) => {
                let cursor = decode_cursor(&a)?;
                let sort_value: f64 = cursor.sort_value.parse().map_err(|_| "invalid cursor sort_value".to_string())?;
                let sql = format!(
                    "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                            wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                     FROM products
                     WHERE active = 1 AND stock_qty <= ? AND (stock_qty, id) > (?, ?){category_clause}
                     ORDER BY stock_qty, id LIMIT ?"
                );
                let mut query = sqlx::query_as(&sql).bind(max_stock).bind(sort_value).bind(&cursor.id);
                if let Some(category_id) = &filters.category_id {
                    query = query.bind(category_id);
                }
                query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
            }
            None => {
                let sql = format!(
                    "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                            wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                     FROM products WHERE active = 1 AND stock_qty <= ?{category_clause} ORDER BY stock_qty, id LIMIT ?"
                );
                let mut query = sqlx::query_as(&sql).bind(max_stock);
                if let Some(category_id) = &filters.category_id {
                    query = query.bind(category_id);
                }
                query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
            }
        }
    } else {
        match after {
            Some(a) => {
                let cursor = decode_cursor(&a)?;
                let sql = format!(
                    "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                            wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                     FROM products
                     WHERE active = 1 AND (name, id) > (?, ?){category_clause}
                     ORDER BY name, id LIMIT ?"
                );
                let mut query = sqlx::query_as(&sql).bind(&cursor.sort_value).bind(&cursor.id);
                if let Some(category_id) = &filters.category_id {
                    query = query.bind(category_id);
                }
                query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
            }
            None => {
                let sql = format!(
                    "SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                            wholesale_price_cents, stock_qty, low_stock_threshold, stock_value_cents, active, updated_at
                     FROM products WHERE active = 1{category_clause} ORDER BY name, id LIMIT ?"
                );
                let mut query = sqlx::query_as(&sql);
                if let Some(category_id) = &filters.category_id {
                    query = query.bind(category_id);
                }
                query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
            }
        }
    };

    let has_more = (rows.len() as i64) > page_size;
    if has_more {
        rows.truncate(page_size as usize);
    }

    let next_cursor = if has_more {
        rows.last().map(|last| {
            if filters.max_stock.is_some() {
                encode_cursor(last.stock_qty, &last.id)
            } else {
                encode_cursor(&last.name, &last.id)
            }
        })
    } else {
        None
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

// Opening stock (final-review Fix 4)'s audit note. A named constant rather
// than an inline literal since it is asserted against directly in tests and
// duplicated between the local stock_movements row and its outbox payload
// below -- a single source of truth avoids the two ever drifting apart.
const OPENING_STOCK_NOTE: &str = "Opening stock";

#[allow(clippy::too_many_arguments)]
pub(crate) async fn do_create_product(
    pool: &SqlitePool,
    name: String,
    sku: String,
    category_id: String,
    unit: String,
    cost_price_cents: i64,
    retail_price_cents: i64,
    wholesale_price_cents: i64,
    low_stock_threshold: f64,
    initial_stock_qty: f64,
    created_by: String,
) -> Result<Product, String> {
    // Fail immediately, locally, with a clear message instead of letting a
    // colliding SKU succeed locally and then wedge the whole outbox forever
    // on Postgres's real UNIQUE constraint (do_drain_and_push stops at the
    // first failure by design). See final-review IMPORTANT FIX 6.
    if do_get_by_sku(pool, sku.clone()).await?.is_some() {
        return Err(format!("a product with SKU {sku:?} already exists"));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    // stock_qty IS bound directly here to initial_stock_qty (the form's
    // "Opening stock" input, see ProductFormDialog.tsx) -- a brand-new
    // product's own row has no other device racing it, so a local device may
    // write its own starting value directly. This is NOT the same thing as a
    // later edit ever touching stock_qty (do_update_product's UPDATE still
    // never does), and the value never appears in this row's own "upsert"
    // outbox payload below -- see the comment on that payload.
    sqlx::query(
        "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(&sku)
    .bind(&category_id)
    .bind(&unit)
    .bind(cost_price_cents)
    .bind(retail_price_cents)
    .bind(wholesale_price_cents)
    .bind(initial_stock_qty)
    .bind(low_stock_threshold)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    // stock_qty is deliberately absent from this payload -- push_product_upsert's
    // INSERT column list and ON CONFLICT clause on the remote side deliberately
    // exclude stock_qty entirely, so the remote row must only ever learn about
    // a nonzero opening stock via the SAME stock_delta mechanism as any other
    // stock change (below), never via this full-row upsert. See the Phase 2a
    // design spec.
    let payload = json!({
        "id": id, "name": name, "sku": sku, "categoryId": category_id, "unit": unit,
        "costPriceCents": cost_price_cents, "retailPriceCents": retail_price_cents,
        "wholesalePriceCents": wholesale_price_cents, "lowStockThreshold": low_stock_threshold,
        "active": true, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "products", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;

    // Opening stock (final-review Fix 4): "create with 0, then immediately
    // adjust by +N" implemented as create-with-N-locally plus the exact same
    // two-outbox-entry mechanism do_adjust_stock already uses below (a
    // stock_movements upsert, then a products stock_delta carrying the new
    // movement's id for push_stock_delta's idempotency check). A zero opening
    // stock -- the common/default case, and what every pre-Fix-4 test
    // exercises -- enqueues neither, exactly matching today's behavior.
    if initial_stock_qty != 0.0 {
        let movement_id = uuid::Uuid::new_v4().to_string();
        let date = chrono::Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO stock_movements (id, product_id, kind, qty_delta, note, date, by) VALUES (?, ?, 'adjustment', ?, ?, ?, ?)",
        )
        .bind(&movement_id)
        .bind(&id)
        .bind(initial_stock_qty)
        .bind(OPENING_STOCK_NOTE)
        .bind(&date)
        .bind(&created_by)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

        let movement_payload = json!({
            "id": movement_id, "productId": id, "kind": "adjustment",
            "qtyDelta": initial_stock_qty, "note": OPENING_STOCK_NOTE, "date": date, "by": created_by,
        });
        enqueue_outbox_tx(&mut tx, "stock_movements", "upsert", &movement_id, &movement_payload)
            .await
            .map_err(|e| e.to_string())?;

        let delta_payload = json!({ "productId": id, "delta": initial_stock_qty, "movementId": movement_id });
        enqueue_outbox_tx(&mut tx, "products", "stock_delta", &id, &delta_payload)
            .await
            .map_err(|e| e.to_string())?;
    }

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
    low_stock_threshold: f64,
    active: bool,
) -> Result<Product, String> {
    // Mirrors do_deactivate_product's existing pattern: without this, an
    // update whose id doesn't exist locally still committed an outbox upsert
    // (the local UPDATE matched zero rows but nothing checked that), which
    // could resurrect a row remotely for an id that was never truly created
    // locally.
    do_get_product(pool, id.clone()).await?.ok_or_else(|| format!("unknown product {id}"))?;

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
    // Read the current row's full state so the outbox payload we enqueue is
    // the FULL row, not a partial one -- do_drain_and_push (once it handles
    // products) will treat every products payload as complete and upsert it
    // as-is into the shared Postgres row, so a partial payload here would
    // silently wipe those fields remotely. This mirrors the fix applied to
    // do_deactivate_category in Phase 1's review (CRITICAL FIX 1) -- that bug
    // must not be repeated here.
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

pub(crate) async fn do_adjust_stock(
    pool: &SqlitePool,
    product_id: String,
    qty_delta: f64,
    note: String,
    by: String,
) -> Result<(), String> {
    // Mirrors do_deactivate_product's existing pattern: fail loudly instead
    // of writing a dangling stock_movements row for a product that doesn't
    // exist locally. That row would fail to push later on Postgres's FK
    // (product_id REFERENCES products(id)), wedging sync the same way a
    // duplicate SKU does (final-review IMPORTANT FIX 6's failure class).
    do_get_product(pool, product_id.clone())
        .await?
        .ok_or_else(|| format!("unknown product {product_id}"))?;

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
    // spec §4. `movementId` (final-review IMPORTANT FIX 7) lets
    // push_stock_delta use the movement row itself as an idempotency ledger,
    // so a crash-retry re-delivery of this same outbox entry can't
    // double-apply the delta remotely.
    let delta_payload = json!({ "productId": product_id, "delta": qty_delta, "movementId": movement_id });
    enqueue_outbox_tx(&mut tx, "products", "stock_delta", &product_id, &delta_payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_product(
    pool: State<'_, SqlitePool>,
    name: String,
    sku: String,
    category_id: String,
    unit: String,
    cost_price_cents: i64,
    retail_price_cents: i64,
    wholesale_price_cents: i64,
    low_stock_threshold: f64,
    initial_stock_qty: f64,
    created_by: String,
) -> Result<Product, String> {
    do_create_product(
        pool.inner(),
        name,
        sku,
        category_id,
        unit,
        cost_price_cents,
        retail_price_cents,
        wholesale_price_cents,
        low_stock_threshold,
        initial_stock_qty,
        created_by,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_product(
    pool: State<'_, SqlitePool>,
    id: String,
    name: String,
    sku: String,
    category_id: String,
    unit: String,
    cost_price_cents: i64,
    retail_price_cents: i64,
    wholesale_price_cents: i64,
    low_stock_threshold: f64,
    active: bool,
) -> Result<Product, String> {
    do_update_product(
        pool.inner(),
        id,
        name,
        sku,
        category_id,
        unit,
        cost_price_cents,
        retail_price_cents,
        wholesale_price_cents,
        low_stock_threshold,
        active,
    )
    .await
}

#[tauri::command]
pub async fn deactivate_product(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_product(pool.inner(), id).await
}

#[tauri::command]
pub async fn adjust_stock(
    pool: State<'_, SqlitePool>,
    product_id: String,
    qty_delta: f64,
    note: String,
    by: String,
) -> Result<(), String> {
    do_adjust_stock(pool.inner(), product_id, qty_delta, note, by).await
}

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

#[cfg(test)]
#[path = "products_test.rs"]
mod tests;
