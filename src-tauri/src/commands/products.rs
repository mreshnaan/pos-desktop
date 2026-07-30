use crate::models::Product;
use serde::Deserialize;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Deserialize)]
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
}
