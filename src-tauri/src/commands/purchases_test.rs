#![cfg(test)]

use super::*;
use crate::commands::products::do_create_product;
use crate::commands::suppliers::do_create_supplier;
use crate::db::test_helpers::setup_test_db;

fn line(product_id: &str, qty: f64, unit_cost_cents: i64) -> RecordPurchaseLine {
    RecordPurchaseLine { product_id: product_id.to_string(), name: "Test Product".to_string(), qty, unit_cost_cents }
}

#[tokio::test]
async fn record_purchase_increments_stock_and_sets_cost_for_a_brand_new_product() {
    let pool = setup_test_db().await;
    let supplier = do_create_supplier(&pool, "Test Supplier".to_string(), None, None).await.unwrap();
    let product = do_create_product(
        &pool, "New Product".to_string(), "SKU-PUR-1".to_string(), "cat-1".to_string(), "pcs".to_string(),
        0, 200, 150, 5.0, 0.0, "user-1".to_string(),
    ).await.unwrap();

    do_record_purchase(&pool, RecordPurchaseInput {
        supplier_id: Some(supplier.id), supplier_name: Some("Test Supplier".to_string()),
        lines: vec![line(&product.id, 10.0, 300)], created_by: "user-1".to_string(),
    }).await.unwrap();

    let after = crate::commands::products::do_get_product(&pool, product.id).await.unwrap().unwrap();
    assert_eq!(after.stock_qty, 10.0);
    assert_eq!(after.cost_price_cents, 300, "brand-new stock: cost is just the purchase's own cost, no averaging");
}

#[tokio::test]
async fn record_purchase_computes_a_true_weighted_average_for_existing_stock() {
    let pool = setup_test_db().await;
    let product = do_create_product(
        &pool, "Existing Product".to_string(), "SKU-PUR-2".to_string(), "cat-1".to_string(), "pcs".to_string(),
        200, 400, 300, 5.0, 10.0, "user-1".to_string(),
    ).await.unwrap();

    do_record_purchase(&pool, RecordPurchaseInput {
        supplier_id: None, supplier_name: None,
        lines: vec![line(&product.id, 10.0, 400)], created_by: "user-1".to_string(),
    }).await.unwrap();

    // (10 opening * 200 cost + 10 new * 400 cost) / 20 total = 300
    let after = crate::commands::products::do_get_product(&pool, product.id).await.unwrap().unwrap();
    assert_eq!(after.stock_qty, 20.0);
    assert_eq!(after.cost_price_cents, 300);
}

#[tokio::test]
async fn record_purchase_rejects_an_unknown_product() {
    let pool = setup_test_db().await;
    let result = do_record_purchase(&pool, RecordPurchaseInput {
        supplier_id: None, supplier_name: None,
        lines: vec![line(&uuid::Uuid::new_v4().to_string(), 1.0, 100)], created_by: "user-1".to_string(),
    }).await;
    assert!(result.is_err());
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM purchases").fetch_one(&pool).await.unwrap();
    assert_eq!(count, 0, "rejected before writing");
}

#[tokio::test]
async fn record_purchase_rejects_a_non_positive_qty() {
    let pool = setup_test_db().await;
    let product = do_create_product(
        &pool, "Qty Guard Test".to_string(), "SKU-PUR-QTY".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5.0, 10.0, "user-1".to_string(),
    ).await.unwrap();

    let zero_qty_result = do_record_purchase(&pool, RecordPurchaseInput {
        supplier_id: None, supplier_name: None,
        lines: vec![line(&product.id, 0.0, 100)], created_by: "user-1".to_string(),
    }).await;
    assert!(zero_qty_result.is_err(), "a zero-qty purchase line must be rejected");

    let negative_qty_result = do_record_purchase(&pool, RecordPurchaseInput {
        supplier_id: None, supplier_name: None,
        lines: vec![line(&product.id, -5.0, 100)], created_by: "user-1".to_string(),
    }).await;
    assert!(negative_qty_result.is_err(), "a negative-qty purchase line must be rejected");

    // Confirm neither rejected call left any trace -- product state unchanged,
    // no purchase row written.
    let after = crate::commands::products::do_get_product(&pool, product.id).await.unwrap().unwrap();
    assert_eq!(after.stock_qty, 10.0, "rejected purchases must not mutate stock");
    assert_eq!(after.cost_price_cents, 100, "rejected purchases must not mutate cost");
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM purchases").fetch_one(&pool).await.unwrap();
    assert_eq!(count, 0, "rejected purchases must not be written at all");
}

#[tokio::test]
async fn record_purchase_enqueues_outbox_entries_in_dependency_order_for_one_line() {
    let pool = setup_test_db().await;
    let product = do_create_product(
        &pool, "Order Test".to_string(), "SKU-PUR-3".to_string(), "cat-1".to_string(), "pcs".to_string(),
        100, 200, 150, 5.0, 0.0, "user-1".to_string(),
    ).await.unwrap();

    do_record_purchase(&pool, RecordPurchaseInput {
        supplier_id: None, supplier_name: None,
        lines: vec![line(&product.id, 5.0, 120)], created_by: "user-1".to_string(),
    }).await.unwrap();

    // create_product's own upsert (1), then this purchase's 4:
    // purchases/upsert, stock_movements/upsert, products/stock_delta, products/upsert.
    let ops: Vec<(String, String)> = sqlx::query_as("SELECT table_name, op FROM outbox ORDER BY id").fetch_all(&pool).await.unwrap();
    assert_eq!(
        &ops[1..],
        &[
            ("purchases".to_string(), "upsert".to_string()),
            ("stock_movements".to_string(), "upsert".to_string()),
            ("products".to_string(), "stock_delta".to_string()),
            ("products".to_string(), "upsert".to_string()),
        ],
    );
}
