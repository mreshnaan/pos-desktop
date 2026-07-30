use crate::commands::sync::enqueue_outbox_tx;
use crate::models::Product;
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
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
                let sort_value: i64 = cursor.sort_value.parse().map_err(|_| "invalid cursor sort_value".to_string())?;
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
    low_stock_threshold: i64,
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

    // stock_qty is deliberately absent -- a brand-new product always starts
    // at 0 locally (bound as a literal above, not a parameter), and it never
    // appears in the outbox payload either. See Task 4 brief / Phase 2a
    // design spec: only adjust_stock's "stock_delta" op may ever change it.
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
    qty_delta: i64,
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
    low_stock_threshold: i64,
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
    low_stock_threshold: i64,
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
    qty_delta: i64,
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
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;
    use uuid::Uuid;

    const DEFAULT_TEST_CATEGORY_ID: &str = "cat-1";

    async fn insert_test_product(pool: &SqlitePool, name: &str, sku: &str, stock_qty: i64) -> String {
        insert_test_product_with_category(pool, name, sku, stock_qty, DEFAULT_TEST_CATEGORY_ID).await
    }

    async fn insert_test_product_with_category(
        pool: &SqlitePool,
        name: &str,
        sku: &str,
        stock_qty: i64,
        category_id: &str,
    ) -> String {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at)
             VALUES (?, ?, ?, ?, 'pcs', 100, 200, 150, ?, 5, 1, ?)",
        )
        .bind(&id)
        .bind(name)
        .bind(sku)
        .bind(category_id)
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

    #[tokio::test]
    async fn get_product_finds_the_matching_product_by_id() {
        let pool = setup_test_db().await;
        let id = insert_test_product(&pool, "Findable By Id", "SKU-ID", 1).await;

        let found = do_get_product(&pool, id).await.unwrap();

        assert_eq!(found.unwrap().name, "Findable By Id");
    }

    #[tokio::test]
    async fn get_product_returns_none_for_an_unknown_id() {
        let pool = setup_test_db().await;
        let found = do_get_product(&pool, Uuid::new_v4().to_string()).await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn filters_by_category_id_returns_only_matching_category_products() {
        let pool = setup_test_db().await;
        insert_test_product_with_category(&pool, "Category A Item", "SKU-CA", 10, "cat-a").await;
        insert_test_product_with_category(&pool, "Category B Item", "SKU-CB", 10, "cat-b").await;

        let (page, cursor) = do_list_products(
            &pool,
            ProductFilters { category_id: Some("cat-a".to_string()), max_stock: None },
            None,
            10,
        )
        .await
        .unwrap();

        assert_eq!(page.len(), 1);
        assert_eq!(page[0].name, "Category A Item");
        assert!(cursor.is_none());
    }

    #[tokio::test]
    async fn creates_a_product_with_zero_starting_stock() {
        let pool = setup_test_db().await;
        let product = do_create_product(
            &pool,
            "New Product".to_string(),
            "SKU-NEW".to_string(),
            "cat-1".to_string(),
            "pcs".to_string(),
            100,
            200,
            150,
            5,
        )
        .await
        .unwrap();

        assert_eq!(product.stock_qty, 0);
        assert_eq!(product.name, "New Product");
    }

    // Regression test for final-review IMPORTANT FIX 6: a second local create
    // with a colliding SKU used to succeed locally (SQLite had no UNIQUE
    // constraint on sku), then fail permanently on push against Postgres's
    // real UNIQUE constraint, wedging the whole outbox forever since
    // do_drain_and_push stops at the first failure. This asserts the SECOND
    // create is rejected immediately, locally, with a clear error -- and that
    // only one row ever lands in the local products table.
    #[tokio::test]
    async fn create_rejects_a_duplicate_sku_instead_of_wedging_sync_later() {
        let pool = setup_test_db().await;
        do_create_product(
            &pool, "First".to_string(), "DUP".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5,
        )
        .await
        .unwrap();

        let second = do_create_product(
            &pool, "Second".to_string(), "DUP".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5,
        )
        .await;

        let err = second.expect_err("a duplicate SKU must be rejected, not silently created");
        assert!(err.contains("already exists"), "error message should say 'already exists', got: {err}");

        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM products WHERE sku = 'DUP'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 1, "only the first create should have landed");
    }

    #[tokio::test]
    async fn update_never_changes_stock_qty() {
        let pool = setup_test_db().await;
        let created = do_create_product(
            &pool,
            "Original".to_string(),
            "SKU-U".to_string(),
            "cat-1".to_string(),
            "pcs".to_string(),
            100,
            200,
            150,
            5,
        )
        .await
        .unwrap();
        sqlx::query("UPDATE products SET stock_qty = 42 WHERE id = ?").bind(&created.id).execute(&pool).await.unwrap();

        let updated = do_update_product(
            &pool,
            created.id.clone(),
            "Renamed".to_string(),
            "SKU-U".to_string(),
            "cat-1".to_string(),
            "pcs".to_string(),
            100,
            200,
            150,
            5,
            true,
        )
        .await
        .unwrap();

        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.stock_qty, 42, "update_product's own UPDATE statement never touches stock_qty");
    }

    #[tokio::test]
    async fn deactivate_preserves_all_other_fields() {
        let pool = setup_test_db().await;
        let created = do_create_product(
            &pool,
            "Keep My Fields".to_string(),
            "SKU-D".to_string(),
            "cat-1".to_string(),
            "pcs".to_string(),
            100,
            200,
            150,
            5,
        )
        .await
        .unwrap();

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
            &pool,
            "Counted".to_string(),
            "SKU-C".to_string(),
            "cat-1".to_string(),
            "pcs".to_string(),
            100,
            200,
            150,
            5,
        )
        .await
        .unwrap();
        do_update_product(
            &pool,
            created.id.clone(),
            "Counted2".to_string(),
            "SKU-C".to_string(),
            "cat-1".to_string(),
            "pcs".to_string(),
            100,
            200,
            150,
            5,
            true,
        )
        .await
        .unwrap();
        do_deactivate_product(&pool, created.id).await.unwrap();

        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'products'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 3);
    }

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

    // Regression test for final-review CRITICAL FIX 2: ProductFilters lacked
    // #[serde(rename_all = "camelCase")], so a filters object built with the
    // real wire-format keys the TS side actually sends ("categoryId",
    // "maxStock") silently deserialized to `None`/`None` instead of erroring
    // -- both fields are `Option<T>`, so a missing field is not a
    // deserialization error, just silent data loss.
    #[test]
    fn product_filters_deserializes_camel_case_json_from_the_ts_wire_format() {
        let filters: ProductFilters = serde_json::from_value(serde_json::json!({
            "categoryId": "cat-a",
            "maxStock": 5
        }))
        .unwrap();
        assert_eq!(filters.category_id, Some("cat-a".to_string()));
        assert_eq!(filters.max_stock, Some(5));
    }

    #[tokio::test]
    async fn get_total_stock_value_sums_active_products_generated_column() {
        let pool = setup_test_db().await;
        let p1 = do_create_product(
            &pool, "A".to_string(), "SKU-A".to_string(), "cat-1".to_string(), "pcs".to_string(), 100, 200, 150, 1,
        )
        .await
        .unwrap();
        do_adjust_stock(&pool, p1.id, 5, "seed".to_string(), "user-1".to_string()).await.unwrap(); // stock_value_cents = 5 * 100 = 500

        let total = do_get_total_stock_value(&pool).await.unwrap();

        assert_eq!(total, 500);
    }
}
