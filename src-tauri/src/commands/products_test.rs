#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;
use uuid::Uuid;

const DEFAULT_TEST_CATEGORY_ID: &str = "cat-1";
// No local FK enforces this (see the Fix 4 test below's comment on
// stock_movements.by's local schema), but do_adjust_stock's own tests
// already use a plain "user-1" placeholder for the same `by` column, so
// this matches existing convention rather than inventing a new one.
const TEST_CREATED_BY: &str = "user-1";

async fn insert_test_product(pool: &SqlitePool, name: &str, sku: &str, stock_qty: f64) -> String {
    insert_test_product_with_category(pool, name, sku, stock_qty, DEFAULT_TEST_CATEGORY_ID).await
}

async fn insert_test_product_with_category(
    pool: &SqlitePool,
    name: &str,
    sku: &str,
    stock_qty: f64,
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
    insert_test_product(&pool, "Grocery Item", "SKU-2", 10.0).await;
    insert_test_product(&pool, "Beverage Item", "SKU-1", 10.0).await;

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
    insert_test_product(&pool, "High Stock", "SKU-H", 50.0).await;
    insert_test_product(&pool, "Low Stock", "SKU-L", 2.0).await;

    let (page, _) = do_list_products(&pool, ProductFilters { category_id: None, max_stock: Some(10.0) }, None, 10)
        .await
        .unwrap();

    assert_eq!(page.len(), 1);
    assert_eq!(page[0].name, "Low Stock");
}

#[tokio::test]
async fn search_by_name_matches_a_case_insensitive_prefix() {
    let pool = setup_test_db().await;
    insert_test_product(&pool, "Blue Widget", "SKU-B", 1.0).await;
    insert_test_product(&pool, "Red Widget", "SKU-R", 1.0).await;

    let results = do_search_by_name(&pool, "blue".to_string(), 10).await.unwrap();

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].name, "Blue Widget");
}

#[tokio::test]
async fn get_by_sku_finds_the_matching_product() {
    let pool = setup_test_db().await;
    insert_test_product(&pool, "Findable", "SKU-FIND", 1.0).await;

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
    let id = insert_test_product(&pool, "Findable By Id", "SKU-ID", 1.0).await;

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
    insert_test_product_with_category(&pool, "Category A Item", "SKU-CA", 10.0, "cat-a").await;
    insert_test_product_with_category(&pool, "Category B Item", "SKU-CB", 10.0, "cat-b").await;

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
        5.0,
        0.0,
        TEST_CREATED_BY.to_string(),
    )
    .await
    .unwrap();

    assert_eq!(product.stock_qty, 0.0);
    assert_eq!(product.name, "New Product");

    let (total_outbox,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&pool).await.unwrap();
    assert_eq!(total_outbox, 1, "zero opening stock must not enqueue a stock_movements/stock_delta pair");
}

// Regression test for final-review IMPORTANT FIX 4: the "Opening stock"
// input on ProductFormDialog.tsx's create form used to be silently
// discarded -- do_create_product hardcoded stock_qty to 0 in its INSERT
// and productsRepo.save() never even sent it to create_product. This
// asserts a nonzero initial_stock_qty (a) lands directly in the returned
// Product's stock_qty, (b) is recorded as a real "Opening stock"
// stock_movements row attributed to created_by, and (c) enqueues all
// THREE outbox entries do_adjust_stock's own two-entry mechanism plus the
// product's own upsert would produce for an equivalent
// create-then-adjust_stock sequence -- not just the one entry a zero
// opening stock produces (see the test above).
//
// created_by is not FK-checked locally: unlike Postgres's real
// stock_movements.by REFERENCES users(id), the local SQLite schema
// (migrations/sqlite/0002_products.sql) declares `by text NOT NULL` with
// no REFERENCES clause at all -- there isn't even a local `users` table
// -- even though init_local_pool/setup_test_db both turn on
// `PRAGMA foreign_keys` (see db.rs), so any non-null string satisfies the
// local write. TEST_CREATED_BY is used anyway, matching do_adjust_stock's
// own tests, since it must still be a real Postgres user id in production
// for push_stock_movement_upsert not to fail remotely later.
#[tokio::test]
async fn create_with_opening_stock_writes_it_locally_and_enqueues_three_outbox_entries() {
    let pool = setup_test_db().await;

    let product = do_create_product(
        &pool,
        "Opening Stock Product".to_string(),
        "SKU-OPEN".to_string(),
        "cat-1".to_string(),
        "pcs".to_string(),
        100,
        200,
        150,
        5.0,
        20.0,
        TEST_CREATED_BY.to_string(),
    )
    .await
    .unwrap();

    assert_eq!(product.stock_qty, 20.0, "opening stock must land directly in the local INSERT");

    let (movement_kind, movement_delta, movement_note, movement_by): (String, f64, String, String) =
        sqlx::query_as("SELECT kind, qty_delta, note, by FROM stock_movements WHERE product_id = ?")
            .bind(&product.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(movement_kind, "adjustment");
    assert_eq!(movement_delta, 20.0);
    assert_eq!(movement_note, "Opening stock");
    assert_eq!(movement_by, TEST_CREATED_BY);

    let ops: Vec<(String, String)> = sqlx::query_as("SELECT table_name, op FROM outbox ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        ops,
        vec![
            ("products".to_string(), "upsert".to_string()),
            ("stock_movements".to_string(), "upsert".to_string()),
            ("products".to_string(), "stock_delta".to_string()),
        ],
        "create with nonzero opening stock must enqueue exactly these three entries, in this order"
    );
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
        100, 200, 150, 5.0, 0.0, TEST_CREATED_BY.to_string(),
    )
    .await
    .unwrap();

    let second = do_create_product(
        &pool, "Second".to_string(), "DUP".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5.0, 0.0, TEST_CREATED_BY.to_string(),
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
        5.0,
        0.0,
        TEST_CREATED_BY.to_string(),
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
        5.0,
        true,
    )
    .await
    .unwrap();

    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.stock_qty, 42.0, "update_product's own UPDATE statement never touches stock_qty");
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
        5.0,
        0.0,
        TEST_CREATED_BY.to_string(),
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
        5.0,
        0.0,
        TEST_CREATED_BY.to_string(),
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
        5.0,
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
        100, 200, 150, 5.0, 0.0, TEST_CREATED_BY.to_string(),
    ).await.unwrap();

    do_adjust_stock(&pool, created.id.clone(), -3.0, "Damaged".to_string(), "user-1".to_string()).await.unwrap();

    let after = do_get_product(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.stock_qty, -3.0);
}

#[tokio::test]
async fn adjust_stock_records_a_movement_and_enqueues_two_outbox_entries() {
    let pool = setup_test_db().await;
    let created = do_create_product(
        &pool, "Tracked".to_string(), "SKU-TRK".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5.0, 0.0, TEST_CREATED_BY.to_string(),
    ).await.unwrap();

    do_adjust_stock(&pool, created.id.clone(), 10.0, "Restock".to_string(), "user-1".to_string()).await.unwrap();

    let (movement_kind, movement_delta, movement_note): (String, f64, String) = sqlx::query_as(
        "SELECT kind, qty_delta, note FROM stock_movements WHERE product_id = ?",
    )
    .bind(&created.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(movement_kind, "adjustment");
    assert_eq!(movement_delta, 10.0);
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
    assert_eq!(filters.max_stock, Some(5.0));
}

#[tokio::test]
async fn get_total_stock_value_sums_active_products_generated_column() {
    let pool = setup_test_db().await;
    let p1 = do_create_product(
        &pool, "A".to_string(), "SKU-A".to_string(), "cat-1".to_string(), "pcs".to_string(), 100, 200, 150, 1.0,
        0.0, TEST_CREATED_BY.to_string(),
    )
    .await
    .unwrap();
    do_adjust_stock(&pool, p1.id, 5.0, "seed".to_string(), "user-1".to_string()).await.unwrap(); // stock_value_cents = 5 * 100 = 500

    let total = do_get_total_stock_value(&pool).await.unwrap();

    assert_eq!(total, 500);
}

// Proves fractional stock quantities round-trip exactly through the local
// SQLite layer end-to-end: create a product with a fractional opening
// stock (weight-based unit, e.g. "kg"), adjust it by a fractional delta,
// and assert the resulting Product.stock_qty reflects the exact fraction
// -- not truncated to a whole number the way the pre-migration i64 column
// would have silently done. f64 in Rust and SQLite's `real` column are
// both IEEE 754 double-precision, so simple decimal values like 2.5/1.25
// round-trip exactly (no representable-precision loss to worry about).
#[tokio::test]
async fn adjust_stock_round_trips_a_fractional_quantity_exactly() {
    let pool = setup_test_db().await;
    let created = do_create_product(
        &pool, "Rice (kg)".to_string(), "SKU-KG".to_string(), "cat-1".to_string(), "kg".to_string(),
        100, 200, 150, 1.5, 10.25, TEST_CREATED_BY.to_string(),
    )
    .await
    .unwrap();
    assert_eq!(created.stock_qty, 10.25, "fractional opening stock must land exactly, not truncated");

    do_adjust_stock(&pool, created.id.clone(), 2.5, "Fractional restock".to_string(), "user-1".to_string())
        .await
        .unwrap();

    let after = do_get_product(&pool, created.id.clone()).await.unwrap().unwrap();
    assert_eq!(after.stock_qty, 12.75, "10.25 + 2.5 = 12.75 exactly, not rounded/truncated to a whole number");

    let (movement_delta,): (f64,) =
        sqlx::query_as("SELECT qty_delta FROM stock_movements WHERE product_id = ? AND note = 'Fractional restock'")
            .bind(&created.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(movement_delta, 2.5, "the stock_movements audit row must also preserve the exact fraction");
}
