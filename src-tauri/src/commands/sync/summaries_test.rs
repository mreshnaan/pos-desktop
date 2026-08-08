#![cfg(test)]

use super::summaries::push_summary_delta;
use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply, sales};
use crate::commands::categories::do_create_category;
use crate::db::test_helpers::setup_test_db;

// Task 5: dedicated end-to-end coverage for the summaries aggregate --
// proves do_commit_sale's summary_delta outbox entry actually survives a
// real drain-and-push round trip and lands in Postgres' summaries table,
// not just that the local transaction enqueues the right op name.
// Mirrors commit_sale_end_to_end_drain_actually_updates_the_remote_balance's
// structure for the balance_delta case.
#[tokio::test]
async fn commit_sale_end_to_end_drain_actually_updates_the_remote_summary() {
    // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
    // for why do_create_product's category_id needs a real remote category
    // row and the shared lock (the brief's literal "cat-1" placeholder
    // would fail Postgres' `invalid input syntax for type uuid` check).
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    let user_id = insert_test_user(&remote, "summary-e2e@example.com").await;

    let category = do_create_category(&local, "Summary E2E Category".to_string(), 1, None).await.unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &local, "Summary Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &local, "Summary Product".to_string(), "SKU-SUM-E2E".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 50.0, user_id.clone(),
    ).await.unwrap();
    do_drain_and_push(&local, &remote).await.unwrap();

    crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-SUM-E2E".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("Summary Customer".to_string()),
        lines: vec![crate::commands::sales::CommitSaleLine {
            product_id: product.id.clone(), name: "Summary Product".to_string(), qty: 2.0,
            unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
        }],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 400, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 400,
        paid_cents: 400, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: user_id.clone(),
    }).await.unwrap();

    do_drain_and_push(&local, &remote).await.unwrap();

    let today_key = crate::commands::sales::today_local_date_key();
    let (remote_sales_count, remote_revenue): (i32, i32) =
        sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = $1")
            .bind(&today_key)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(remote_sales_count, 1);
    assert_eq!(remote_revenue, 400);

    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Regression test for the final-review Important finding: push_summary_delta
// used to run its idempotency-marking UPDATE directly against `remote`
// (auto-committing immediately, BEFORE `remote.begin()` was even called
// for the three increments), so a failure in any of the three increments
// left `sales.applied_to_summary` durably `true` in Postgres with none of
// the increments actually applied -- and a retry would then see
// `marked_count == 0` and silently no-op forever, permanently losing that
// sale's contribution. This pushes a real sale row to Postgres (so the
// marker UPDATE has a matching row to mark), then calls push_summary_delta
// directly with a payload whose cashierId is a random uuid that was never
// inserted into `users` -- summary_by_cashier.cashier_id REFERENCES
// users(id) (migrations/postgres/0008_summaries.sql), so that INSERT fails
// on its FK constraint, aborting whatever transaction it runs in. Against
// the OLD code this test fails: the marker commits as its own standalone
// transaction regardless, so `applied_to_summary` ends up `true` even
// though the push overall returned Err. Against the FIXED code (marker
// check moved inside the SAME transaction as the three increments) this
// test passes: the whole transaction -- marker included -- rolls back
// together with the failed FK insert.
#[tokio::test]
async fn push_summary_delta_rolls_back_the_marker_when_an_increment_fails() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    let user_id = insert_test_user(&remote, "summary-atomicity@example.com").await;

    let category = do_create_category(&local, "Summary Atomicity Category".to_string(), 1, None).await.unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &local, "Summary Atomicity Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &local, "Summary Atomicity Product".to_string(), "SKU-SUM-ATOMIC".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 50.0, user_id.clone(),
    ).await.unwrap();
    do_drain_and_push(&local, &remote).await.unwrap();

    let sale = crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-SUM-ATOMIC".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("Summary Atomicity Customer".to_string()),
        lines: vec![crate::commands::sales::CommitSaleLine {
            product_id: product.id.clone(), name: "Summary Atomicity Product".to_string(), qty: 1.0,
            unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
        }],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
        paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: user_id.clone(),
    }).await.unwrap();

    // Push ONLY the sale itself to Postgres -- deliberately NOT via
    // do_drain_and_push, which would also push the (correctly-populated)
    // real summary_delta entry do_commit_sale enqueued and mark
    // applied_to_summary = true via the legitimate path, leaving nothing
    // for this test to exercise.
    let (sale_entity_id, sale_payload_json): (String, String) = sqlx::query_as(
        "SELECT entity_id, payload_json FROM outbox WHERE table_name = 'sales' AND op = 'upsert'",
    )
    .fetch_one(&local)
    .await
    .unwrap();
    let sale_payload: serde_json::Value = serde_json::from_str(&sale_payload_json).unwrap();
    sales::push_sale_upsert(&remote, &sale_entity_id, &sale_payload).await.unwrap();

    let (applied_before,): (bool,) = sqlx::query_as("SELECT applied_to_summary FROM sales WHERE id = $1::uuid")
        .bind(&sale.sale.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert!(!applied_before, "sanity check: the marker must start false before push_summary_delta ever runs");

    let bogus_cashier_id = uuid::Uuid::new_v4().to_string();
    let bogus_payload = serde_json::json!({
        "dateKey": crate::commands::sales::today_local_date_key(), "saleId": sale.sale.id,
        "salesCountDelta": 1, "revenueCentsDelta": 200, "netCentsDelta": 200,
        "costCentsDelta": 100, "profitCentsDelta": 100, "discountCentsDelta": 0, "taxCentsDelta": 0,
        "cashierId": bogus_cashier_id, "cashierCountDelta": 1, "cashierRevenueCentsDelta": 200,
        "products": [],
    });

    let result = push_summary_delta(&remote, &bogus_payload).await;
    assert!(
        result.is_err(),
        "push_summary_delta must fail loudly when summary_by_cashier's FK on a non-existent cashierId is violated"
    );

    let (applied_after,): (bool,) = sqlx::query_as("SELECT applied_to_summary FROM sales WHERE id = $1::uuid")
        .bind(&sale.sale.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert!(
        !applied_after,
        "the marker must roll back together with the failed FK insert, not get stuck true while the \
         increments never actually applied -- this is the exact bug the atomicity fix closes"
    );

    let (summary_row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM summaries WHERE date_key = $1")
        .bind(crate::commands::sales::today_local_date_key())
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(
        summary_row_count, 0,
        "the summaries row insert (which succeeds before the summary_by_cashier FK failure) must also roll back"
    );

    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Two devices each commit an independent sale on the SAME calendar day
// while offline, then both sync -- proves the summary_delta's commutative
// `+= delta` design means both devices' contributions land in the shared
// remote summaries row regardless of push order, mirroring
// two_devices_committing_sales_for_the_same_customer_both_land's structure
// for the balance_delta case.
#[tokio::test]
async fn two_devices_committing_sales_the_same_day_both_land_in_the_shared_summary() {
    // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
    // for why this needs a real remote category row and the shared lock.
    let _guard = categories_test_lock().lock().await;
    let device_a = setup_test_db().await;
    let device_b = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    let user_id = insert_test_user(&remote, "two-device-summary@example.com").await;

    let category = do_create_category(&device_a, "Shared Summary Category".to_string(), 1, None).await.unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &device_a, "Shared Summary Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &device_a, "Shared Summary Product".to_string(), "SKU-SUM-SHARED".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 100.0, user_id.clone(),
    ).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();
    do_pull_and_apply(&device_b, &remote).await.unwrap();

    for (device, invoice_no) in [(&device_a, "INV-SUM-A"), (&device_b, "INV-SUM-B")] {
        crate::commands::sales::do_commit_sale(device, crate::commands::sales::CommitSaleInput {
            invoice_no: invoice_no.to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Shared Summary Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Shared Summary Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();
    }

    // Push B first, then A -- order must not matter for a commutative delta.
    do_drain_and_push(&device_b, &remote).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    let today_key = crate::commands::sales::today_local_date_key();
    let (remote_sales_count, remote_revenue): (i32, i32) =
        sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = $1")
            .bind(&today_key)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(remote_sales_count, 2, "both devices' sales must be counted, regardless of push order");
    assert_eq!(remote_revenue, 400);

    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Nothing else in this plan exercises pull_summaries -- every push-side
// test above proves the LOCAL outbox drains correctly, but none proves a
// SECOND device's pull_and_apply actually brings a remote-only summary
// (and its cashier/product breakdowns) down. Mirrors
// pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite's
// structure, extended to assert both breakdown tables round-trip too, not
// just the top-level summaries row.
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_summary_and_its_breakdowns_into_local_sqlite() {
    // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
    // for why this needs a real remote category row and the shared lock.
    let _guard = categories_test_lock().lock().await;
    let device_a = setup_test_db().await;
    let device_b = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    let user_id = insert_test_user(&remote, "pull-summary@example.com").await;

    let category = do_create_category(&device_a, "Pull Summary Category".to_string(), 1, None).await.unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &device_a, "Pull Summary Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &device_a, "Pull Summary Product".to_string(), "SKU-SUM-PULL".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 50.0, user_id.clone(),
    ).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-SUM-PULL".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("Pull Summary Customer".to_string()),
        lines: vec![crate::commands::sales::CommitSaleLine {
            product_id: product.id.clone(), name: "Pull Summary Product".to_string(), qty: 1.0,
            unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
        }],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
        paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: user_id.clone(),
    }).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    // device_b never commits or pushes anything -- pure pull.
    let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
    assert!(applied > 0);

    let today_key = crate::commands::sales::today_local_date_key();
    let (local_sales_count,): (i64,) =
        sqlx::query_as("SELECT sales_count FROM summaries WHERE date_key = ?")
            .bind(&today_key)
            .fetch_one(&device_b)
            .await
            .unwrap();
    assert_eq!(local_sales_count, 1);

    let (local_cashier_count,): (i64,) = sqlx::query_as(
        "SELECT count FROM summary_by_cashier WHERE date_key = ? AND cashier_id = ?",
    )
    .bind(&today_key)
    .bind(&user_id)
    .fetch_one(&device_b)
    .await
    .unwrap();
    assert_eq!(local_cashier_count, 1);

    let (local_product_qty,): (f64,) = sqlx::query_as(
        "SELECT qty FROM summary_by_product WHERE date_key = ? AND product_id = ?",
    )
    .bind(&today_key)
    .bind(&product.id)
    .fetch_one(&device_b)
    .await
    .unwrap();
    assert_eq!(local_product_qty, 1.0);

    cleanup_summaries(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    cleanup_user(&remote, &user_id).await;
}
