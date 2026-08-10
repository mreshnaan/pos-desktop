#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

// products.category_id and products.updated_at are both NOT NULL in the
// local SQLite schema (no FK is enforced locally on category_id -- see
// products_test.rs's insert_test_product_with_category comment), so seeding
// must supply a placeholder category id and a timestamp rather than NULL.
async fn seed_product(pool: &sqlx::SqlitePool) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
            wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at)
         VALUES (?, 'Widget', ?, 'cat-1', 'pcs', 100, 200, 150, 10, 2, 1, ?)",
    )
    .bind(&id)
    .bind(format!("SKU-{id}"))
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await
    .unwrap();
    id
}

fn sample_input(product_id: &str) -> CreateQuotationInput {
    CreateQuotationInput {
        quote_no: "QUO-260809-A001".to_string(),
        customer_id: None,
        customer_name: Some("Walk-in".to_string()),
        quotation_type: "retail".to_string(),
        lines: vec![CreateQuotationLine {
            product_id: product_id.to_string(),
            name: "Widget".to_string(),
            qty: 2.0,
            unit_price_cents: 200,
            discount_kind: None,
            discount_value: None,
        }],
        subtotal_cents: 400,
        line_discount_cents: 0,
        invoice_discount_cents: 0,
        discount_total_cents: 0,
        tax_rate_pct: None,
        tax_cents: 0,
        grand_total_cents: 400,
        expires_at: "2026-08-23T00:00:00.000Z".to_string(),
        created_by: "u1".to_string(),
    }
}

#[tokio::test]
async fn create_quotation_writes_locally_and_enqueues_an_outbox_entry() {
    let pool = setup_test_db().await;
    let product_id = seed_product(&pool).await;

    let result = do_create_quotation(&pool, sample_input(&product_id)).await.unwrap();

    assert_eq!(result.quotation.status, "open");
    assert_eq!(result.lines.len(), 1);
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'quotations'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn create_quotation_rejects_an_unknown_product() {
    let pool = setup_test_db().await;
    let mut input = sample_input("nonexistent-product");
    input.lines[0].product_id = "nonexistent-product".to_string();

    let result = do_create_quotation(&pool, input).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_quotation_allows_a_line_qty_beyond_current_stock() {
    // Unlike do_commit_sale, a quotation never validates against stock.
    let pool = setup_test_db().await;
    let product_id = seed_product(&pool).await;
    let mut input = sample_input(&product_id);
    input.lines[0].qty = 999.0;

    let result = do_create_quotation(&pool, input).await.unwrap();

    assert_eq!(result.quotation.status, "open");
    assert_eq!(result.lines[0].qty, 999.0);
    let product = crate::commands::products::do_get_product(&pool, product_id).await.unwrap().unwrap();
    assert_eq!(product.stock_qty, 10.0, "a quotation must never touch stock, regardless of qty quoted");
}

#[tokio::test]
async fn create_quotation_rejects_an_empty_line_list() {
    let pool = setup_test_db().await;
    let mut input = sample_input("unused");
    input.lines = vec![];

    let result = do_create_quotation(&pool, input).await;

    assert_eq!(result.unwrap_err(), "a quotation must have at least one line");
}

#[tokio::test]
async fn convert_quotation_to_sale_sets_status_and_converted_sale_id() {
    let pool = setup_test_db().await;
    let product_id = seed_product(&pool).await;
    let created = do_create_quotation(&pool, sample_input(&product_id)).await.unwrap();

    do_convert_quotation_to_sale(&pool, created.quotation.id.clone(), "sale-1".to_string()).await.unwrap();

    let fetched = do_get_quotation(&pool, created.quotation.id).await.unwrap().unwrap();
    assert_eq!(fetched.quotation.status, "converted");
    assert_eq!(fetched.quotation.converted_sale_id, Some("sale-1".to_string()));
}

#[tokio::test]
async fn convert_quotation_to_sale_rejects_converting_twice() {
    let pool = setup_test_db().await;
    let product_id = seed_product(&pool).await;
    let created = do_create_quotation(&pool, sample_input(&product_id)).await.unwrap();
    do_convert_quotation_to_sale(&pool, created.quotation.id.clone(), "sale-1".to_string()).await.unwrap();

    let result = do_convert_quotation_to_sale(&pool, created.quotation.id, "sale-2".to_string()).await;

    assert!(result.is_err());
}
