#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;
use uuid::Uuid;

async fn insert_test_sale(pool: &SqlitePool, invoice_no: &str, status: &str, date: &str) -> String {
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO sales (id, invoice_no, type, subtotal_cents, line_discount_cents,
                             invoice_discount_cents, discount_total_cents, tax_cents, grand_total_cents,
                             paid_cents, balance_cents, payment_method, status, cashier_id, date)
         VALUES (?, ?, 'retail', 1000, 0, 0, 0, 0, 1000, 1000, 0, 'cash', ?, 'user-1', ?)",
    )
    .bind(&id)
    .bind(invoice_no)
    .bind(status)
    .bind(date)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn insert_test_line(pool: &SqlitePool, sale_id: &str, product_id: &str, qty: f64) {
    sqlx::query(
        "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents)
         VALUES (?, ?, ?, 'Test Line', ?, 500, 300)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(sale_id)
    .bind(product_id)
    .bind(qty)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn lists_sales_newest_first_with_pagination() {
    let pool = setup_test_db().await;
    insert_test_sale(&pool, "INV-1", "paid", "2026-01-01T00:00:00Z").await;
    insert_test_sale(&pool, "INV-2", "paid", "2026-02-01T00:00:00Z").await;

    let (page1, cursor) = do_list_sales(&pool, SaleFilters::default(), None, 1).await.unwrap();
    assert_eq!(page1.len(), 1);
    assert_eq!(page1[0].sale.invoice_no, "INV-2");
    assert!(cursor.is_some());

    let (page2, cursor2) = do_list_sales(&pool, SaleFilters::default(), cursor, 1).await.unwrap();
    assert_eq!(page2.len(), 1);
    assert_eq!(page2[0].sale.invoice_no, "INV-1");
    assert!(cursor2.is_none());
}

#[tokio::test]
async fn get_sale_assembles_its_lines() {
    let pool = setup_test_db().await;
    let sale_id = insert_test_sale(&pool, "INV-LINES", "paid", "2026-01-01T00:00:00Z").await;
    insert_test_line(&pool, &sale_id, "prod-1", 2.0).await;
    insert_test_line(&pool, &sale_id, "prod-2", 1.5).await;

    let found = do_get_sale(&pool, sale_id).await.unwrap().unwrap();

    assert_eq!(found.lines.len(), 2);
}

#[tokio::test]
async fn get_sale_returns_none_for_an_unknown_id() {
    let pool = setup_test_db().await;
    let found = do_get_sale(&pool, Uuid::new_v4().to_string()).await.unwrap();
    assert!(found.is_none());
}

#[tokio::test]
async fn search_by_invoice_no_matches_a_prefix() {
    let pool = setup_test_db().await;
    insert_test_sale(&pool, "INV-260101-A001", "paid", "2026-01-01T00:00:00Z").await;
    insert_test_sale(&pool, "INV-260102-A001", "paid", "2026-01-02T00:00:00Z").await;

    let results = do_search_sales_by_invoice_no(&pool, "INV-260101".to_string(), 10, None).await.unwrap();

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].sale.invoice_no, "INV-260101-A001");
}

#[tokio::test]
async fn filters_by_status() {
    let pool = setup_test_db().await;
    insert_test_sale(&pool, "INV-PAID", "paid", "2026-01-01T00:00:00Z").await;
    insert_test_sale(&pool, "INV-CREDIT", "credit", "2026-01-02T00:00:00Z").await;

    let filters = SaleFilters { status: Some("credit".to_string()), ..Default::default() };
    let (page, _) = do_list_sales(&pool, filters, None, 10).await.unwrap();

    assert_eq!(page.len(), 1);
    assert_eq!(page[0].sale.invoice_no, "INV-CREDIT");
}

use crate::commands::customers::do_create_customer;
use crate::commands::products::do_create_product;

async fn setup_customer_and_product(pool: &SqlitePool) -> (String, String) {
    let customer = do_create_customer(
        pool, "Test Customer".to_string(), "0771234567".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = do_create_product(
        pool, "Test Product".to_string(), "SKU-SALE".to_string(), "cat-1".to_string(), "pcs".to_string(),
        300, 500, 400, 5.0, 100.0, "user-1".to_string(),
    ).await.unwrap();
    (customer.id, product.id)
}

fn line(product_id: &str, qty: f64) -> CommitSaleLine {
    CommitSaleLine {
        product_id: product_id.to_string(), name: "Test Product".to_string(), qty,
        unit_price_cents: 500, unit_cost_cents: 300, discount_kind: None, discount_value: None,
    }
}

#[tokio::test]
async fn commit_sale_decrements_stock_for_every_line() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-1".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 3.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 1500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1500,
        paid_cents: 1500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let product = crate::commands::products::do_get_product(&pool, product_id).await.unwrap().unwrap();
    assert_eq!(product.stock_qty, 97.0, "100 opening stock - 3 sold = 97");
}

#[tokio::test]
async fn commit_sale_rejects_a_line_that_would_oversell() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    let result = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-OVERSELL".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 101.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 50500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 50500,
        paid_cents: 50500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await;

    let err = result.expect_err("a sale that would oversell (101 requested, 100 available) must be rejected");
    assert!(err.contains("insufficient stock"), "error should explain why: {err}");

    let product = crate::commands::products::do_get_product(&pool, product_id).await.unwrap().unwrap();
    assert_eq!(product.stock_qty, 100.0, "a rejected sale must not touch stock");

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sales WHERE invoice_no = ?")
        .bind("INV-OVERSELL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0, "a rejected sale must not leave a sales row behind");
}

#[tokio::test]
async fn commit_sale_allows_selling_exactly_all_remaining_stock() {
    // Boundary: qty == stock must succeed (guard is `>`, not `>=`).
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-EXACT".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 100.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 50000, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 50000,
        paid_cents: 50000, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let product = crate::commands::products::do_get_product(&pool, product_id).await.unwrap().unwrap();
    assert_eq!(product.stock_qty, 0.0, "selling exactly the last unit must succeed and zero out stock");
}

#[tokio::test]
async fn commit_sale_rejects_the_whole_transaction_if_any_line_oversells() {
    // One line oversells -- the whole sale must reject atomically, with no partial stock deduction.
    let pool = setup_test_db().await;
    let customer = do_create_customer(
        &pool, "Test Customer".to_string(), "0771234567".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let ok_product = do_create_product(
        &pool, "OK Product".to_string(), "SKU-OK".to_string(), "cat-1".to_string(), "pcs".to_string(),
        300, 500, 400, 5.0, 100.0, "user-1".to_string(),
    ).await.unwrap();
    let short_product = do_create_product(
        &pool, "Short Product".to_string(), "SKU-SHORT".to_string(), "cat-1".to_string(), "pcs".to_string(),
        300, 500, 400, 5.0, 2.0, "user-1".to_string(),
    ).await.unwrap();

    let result = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-MULTI".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id), customer_name: Some("Test Customer".to_string()),
        lines: vec![
            CommitSaleLine {
                product_id: ok_product.id.clone(), name: "OK Product".to_string(), qty: 3.0,
                unit_price_cents: 500, unit_cost_cents: 300, discount_kind: None, discount_value: None,
            },
            CommitSaleLine {
                product_id: short_product.id.clone(), name: "Short Product".to_string(), qty: 5.0,
                unit_price_cents: 500, unit_cost_cents: 300, discount_kind: None, discount_value: None,
            },
        ],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 4000, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 4000,
        paid_cents: 4000, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await;

    assert!(result.is_err(), "a sale with any oversold line must be rejected entirely");

    let ok_after = crate::commands::products::do_get_product(&pool, ok_product.id).await.unwrap().unwrap();
    assert_eq!(ok_after.stock_qty, 100.0, "the in-stock line must not be deducted when the sale as a whole fails");
    let short_after = crate::commands::products::do_get_product(&pool, short_product.id).await.unwrap().unwrap();
    assert_eq!(short_after.stock_qty, 2.0, "the oversold line's own stock must be untouched too");
}

#[tokio::test]
async fn commit_sale_rejects_a_fractional_oversell() {
    // stock_qty can be fractional (weighed goods) -- the guard must compare it correctly.
    let pool = setup_test_db().await;
    let customer = do_create_customer(
        &pool, "Test Customer".to_string(), "0771234567".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = do_create_product(
        &pool, "Fractional Product".to_string(), "SKU-FRAC".to_string(), "cat-1".to_string(), "kg".to_string(),
        300, 500, 400, 1.0, 2.5, "user-1".to_string(),
    ).await.unwrap();

    let result = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-FRAC".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product.id, 2.75)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 1375, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1375,
        paid_cents: 1375, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await;
    assert!(result.is_err(), "2.75 requested against 2.5 available must be rejected");

    // Selling exactly the fractional amount on hand must still succeed.
    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-FRAC-OK".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product.id, 2.5)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 1250, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1250,
        paid_cents: 1250, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let after = crate::commands::products::do_get_product(&pool, product.id).await.unwrap().unwrap();
    assert_eq!(after.stock_qty, 0.0, "2.5 opening stock - 2.5 sold = 0");
}

#[tokio::test]
async fn commit_sale_with_a_balance_increments_the_customer_and_writes_a_ledger_entry() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-2".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 1.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
        paid_cents: 200, balance_cents: 300, payment_method: "credit".to_string(), status: "partial".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let customer = crate::commands::customers::do_get_customer(&pool, customer_id.clone()).await.unwrap().unwrap();
    assert_eq!(customer.balance_cents, 300);

    let (kind, amount): (String, i64) =
        sqlx::query_as("SELECT kind, amount_cents FROM ledger WHERE customer_id = ?")
            .bind(&customer_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kind, "sale");
    // Ledger records the FULL invoice amount, not just the unpaid balance
    // -- matches the real Firestore commitSale exactly (src/data/repositories/sales.ts):
    // it writes `amountCents: sale.grandTotalCents`, not balanceCents.
    assert_eq!(amount, 500);
}

#[tokio::test]
async fn commit_sale_with_zero_balance_does_not_touch_the_customer_balance() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-3".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 1.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
        paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let customer = crate::commands::customers::do_get_customer(&pool, customer_id).await.unwrap().unwrap();
    assert_eq!(customer.balance_cents, 0, "a fully-paid sale must not enqueue/apply a balance_delta");
}

#[tokio::test]
async fn commit_sale_rejects_a_sale_with_no_customer() {
    let pool = setup_test_db().await;
    let (_, product_id) = setup_customer_and_product(&pool).await;

    let result = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-4".to_string(), sale_type: "retail".to_string(),
        customer_id: None, customer_name: None,
        lines: vec![line(&product_id, 1.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
        paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await;

    assert!(result.is_err(), "matches the real repo: 'A customer is required for every sale'");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sales").fetch_one(&pool).await.unwrap();
    assert_eq!(count, 0, "the missing-customer check must run before any write");
}

#[tokio::test]
async fn commit_sale_rejects_inconsistent_paid_and_balance_cents() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    let result = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-BAD".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 1.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
        paid_cents: 100, balance_cents: 100, // 100 + 100 = 200, not 500 -- inconsistent
        payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await;

    assert!(result.is_err(), "paid_cents + balance_cents must equal grand_total_cents");
}

#[tokio::test]
async fn commit_sale_decrements_stock_for_every_line_across_multiple_lines() {
    let pool = setup_test_db().await;
    let (customer_id, product_id_1) = setup_customer_and_product(&pool).await;
    let product_2 = do_create_product(
        &pool, "Second Product".to_string(), "SKU-SALE-2".to_string(), "cat-1".to_string(), "pcs".to_string(),
        300, 500, 400, 5.0, 50.0, "user-1".to_string(),
    ).await.unwrap();

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-MULTI".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id_1, 3.0), line(&product_2.id, 2.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 2500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 2500,
        paid_cents: 2500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let product_1 = crate::commands::products::do_get_product(&pool, product_id_1).await.unwrap().unwrap();
    assert_eq!(product_1.stock_qty, 97.0, "100 opening stock - 3 sold = 97");

    let product_2 = crate::commands::products::do_get_product(&pool, product_2.id).await.unwrap().unwrap();
    assert_eq!(product_2.stock_qty, 48.0, "50 opening stock - 2 sold = 48");
}

#[tokio::test]
async fn commit_sale_line_ids_match_between_local_rows_and_the_outbox_payload() {
    use std::collections::HashSet;

    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    let sale = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-LINEIDS".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 1.0), line(&product_id, 2.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 1500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1500,
        paid_cents: 1500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let local_ids: HashSet<String> =
        sqlx::query_scalar("SELECT id FROM sale_lines WHERE sale_id = ?")
            .bind(&sale.sale.id)
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .collect();
    assert_eq!(local_ids.len(), 2);

    let payload_json: String =
        sqlx::query_scalar("SELECT payload_json FROM outbox WHERE table_name = 'sales' AND op = 'upsert'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let payload: serde_json::Value = serde_json::from_str(&payload_json).unwrap();
    let outbox_ids: HashSet<String> = payload["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_str().unwrap().to_string())
        .collect();

    assert_eq!(
        local_ids, outbox_ids,
        "each sale_lines.id must be the exact same uuid as its 'id' in the outbox payload's nested lines array"
    );
}

#[tokio::test]
async fn commit_sale_rejects_an_empty_lines_list() {
    let pool = setup_test_db().await;
    let (customer_id, _product_id) = setup_customer_and_product(&pool).await;

    let result = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-NOLINES".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 0, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 0,
        paid_cents: 0, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await;

    assert!(result.is_err(), "a sale must have at least one line");
}

#[tokio::test]
async fn commit_sale_rejects_an_unknown_product() {
    let pool = setup_test_db().await;
    let (customer_id, _product_id) = setup_customer_and_product(&pool).await;

    let result = do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-BADPROD".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&Uuid::new_v4().to_string(), 1.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
        paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await;

    assert!(result.is_err(), "an unknown product id must be rejected before any write");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sales").fetch_one(&pool).await.unwrap();
    assert_eq!(count, 0, "the unknown-product check must run before any write");
}

#[tokio::test]
async fn commit_sale_enqueues_outbox_entries_in_dependency_order() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-5".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 1.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
        paid_cents: 200, balance_cents: 300, payment_method: "credit".to_string(), status: "partial".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    // setup_customer_and_product's own upserts (4): create_customer's
    // customers/upsert, plus create_product's products/upsert +
    // stock_movements/upsert + products/stock_delta (the product is
    // created with a nonzero 100.0 opening stock, which do_create_product
    // enqueues as its own movement+delta pair -- not just a single
    // upsert). Then this commit_sale's own 6: sales/upsert,
    // stock_movements/upsert, products/stock_delta, customers/balance_delta,
    // ledger/upsert, summaries/summary_delta (enqueued last -- see the
    // comment above the summary aggregate block in do_commit_sale).
    let ops: Vec<(String, String)> = sqlx::query_as("SELECT table_name, op FROM outbox ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    let sale_ops = &ops[4..];
    assert_eq!(
        sale_ops,
        &[
            ("sales".to_string(), "upsert".to_string()),
            ("stock_movements".to_string(), "upsert".to_string()),
            ("products".to_string(), "stock_delta".to_string()),
            ("customers".to_string(), "balance_delta".to_string()),
            ("ledger".to_string(), "upsert".to_string()),
            ("summaries".to_string(), "summary_delta".to_string()),
        ],
    );
}

#[tokio::test]
async fn commit_sale_increments_todays_summary() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-SUM-1".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 2.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 1000, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1000,
        paid_cents: 1000, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let today_key = crate::commands::sales::today_local_date_key();
    let (sales_count, revenue_cents, net_cents, cost_cents, profit_cents): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT sales_count, revenue_cents, net_cents, cost_cents, profit_cents FROM summaries WHERE date_key = ?",
        )
        .bind(&today_key)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(sales_count, 1);
    assert_eq!(revenue_cents, 1000);
    assert_eq!(net_cents, 1000, "no discounts/tax on this sale, so net == subtotal");
    assert_eq!(cost_cents, 600, "2 units * 300 unit_cost_cents (line() helper's default)");
    assert_eq!(profit_cents, 400, "1000 net - 600 cost");
}

#[tokio::test]
async fn commit_sale_two_sales_same_day_accumulate() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    for invoice_no in ["INV-SUM-A", "INV-SUM-B"] {
        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: invoice_no.to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: "user-1".to_string(),
        }).await.unwrap();
    }

    let today_key = crate::commands::sales::today_local_date_key();
    let (sales_count, revenue_cents): (i64, i64) =
        sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = ?")
            .bind(&today_key)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(sales_count, 2);
    assert_eq!(revenue_cents, 1000);
}

#[tokio::test]
async fn commit_sale_updates_per_cashier_and_per_product_summaries() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-SUM-C".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 3.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 1500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 1500,
        paid_cents: 1500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "cashier-xyz".to_string(),
    }).await.unwrap();

    let today_key = crate::commands::sales::today_local_date_key();
    let (cashier_count, cashier_revenue): (i64, i64) = sqlx::query_as(
        "SELECT count, revenue_cents FROM summary_by_cashier WHERE date_key = ? AND cashier_id = ?",
    )
    .bind(&today_key)
    .bind("cashier-xyz")
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cashier_count, 1);
    assert_eq!(cashier_revenue, 1500);

    let (product_qty, product_revenue): (f64, i64) = sqlx::query_as(
        "SELECT qty, revenue_cents FROM summary_by_product WHERE date_key = ? AND product_id = ?",
    )
    .bind(&today_key)
    .bind(&product_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(product_qty, 3.0);
    assert_eq!(product_revenue, 1500);
}

#[tokio::test]
async fn commit_sale_enqueues_a_summary_delta_outbox_entry() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;

    do_commit_sale(&pool, CommitSaleInput {
        invoice_no: "INV-SUM-D".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer_id), customer_name: Some("Test Customer".to_string()),
        lines: vec![line(&product_id, 1.0)],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
        paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: "user-1".to_string(),
    }).await.unwrap();

    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'summaries' AND op = 'summary_delta'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn get_my_sales_total_sums_only_the_given_cashiers_sales_in_range() {
    let pool = setup_test_db().await;
    let (customer_id, product_id) = setup_customer_and_product(&pool).await;
    for (invoice_no, cashier) in [("INV-MINE-1", "cashier-a"), ("INV-MINE-2", "cashier-b")] {
        do_commit_sale(&pool, CommitSaleInput {
            invoice_no: invoice_no.to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer_id.clone()), customer_name: Some("Test Customer".to_string()),
            lines: vec![line(&product_id, 1.0)],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 500, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 500,
            paid_cents: 500, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: cashier.to_string(),
        }).await.unwrap();
    }

    let (count, revenue) = do_get_my_sales_total(
        &pool, "cashier-a".to_string(), "2020-01-01T00:00:00Z".to_string(), "2099-01-01T00:00:00Z".to_string(),
    ).await.unwrap();

    assert_eq!(count, 1);
    assert_eq!(revenue, 500);
}
