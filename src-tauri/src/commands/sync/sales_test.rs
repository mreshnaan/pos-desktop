#![cfg(test)]

use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply};
use crate::commands::categories::do_create_category;
use crate::db::test_helpers::setup_test_db;

// Regression test for the Task 5 review's other Important finding:
// push_sale_upsert used to issue the `sales` INSERT and each `sale_lines`
// INSERT as separate, un-transacted statements against `remote`. This
// drives the real production path (do_commit_sale -> do_drain_and_push,
// nothing hand-inserted into remote) with a 2-line sale and asserts BOTH
// the sale row AND all its sale_lines rows land in Postgres. This does not
// prove atomicity under a genuine race (not practical in a unit test), but
// it is a real regression test that the now-multi-statement write still
// produces a complete result end to end.
#[tokio::test]
async fn push_sale_upsert_pushes_the_sale_and_all_its_lines_together() {
    let _guard = categories_test_lock().lock().await;
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_sales(&remote).await;
    cleanup_products(&remote).await;
    cleanup_customers(&remote).await;

    let user_id = insert_test_user(&remote, "sale-line-integrity-test@example.com").await;

    let category = do_create_category(&local, "Line Integrity Category".to_string(), 1, None).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &local, "Line Integrity Product".to_string(), "SKU-LINE-INTEGRITY".to_string(), category.id.clone(),
        "pcs".to_string(), 300, 500, 400, 5.0, 10.0, user_id.clone(),
    )
    .await
    .unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &local, "Line Integrity Customer".to_string(), "0771111111".to_string(), None, None,
        "retail".to_string(), None,
    )
    .await
    .unwrap();

    // Push the category/product/customer to Postgres first so the sale's
    // and sale_lines' own foreign keys (customer_id, product_id) resolve
    // when the sale itself is pushed below.
    do_drain_and_push(&local, &remote).await.unwrap();

    let input = crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-LINE-INTEGRITY-1".to_string(),
        sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()),
        customer_name: Some(customer.name.clone()),
        lines: vec![
            crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(),
                name: product.name.clone(),
                qty: 2.0,
                unit_price_cents: 1000,
                unit_cost_cents: 600,
                discount_kind: None,
                discount_value: None,
            },
            crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(),
                name: product.name.clone(),
                qty: 1.0,
                unit_price_cents: 500,
                unit_cost_cents: 300,
                discount_kind: None,
                discount_value: None,
            },
        ],
        invoice_discount_kind: None,
        invoice_discount_value: None,
        subtotal_cents: 2500,
        line_discount_cents: 0,
        invoice_discount_cents: 0,
        discount_total_cents: 0,
        tax_rate_pct: None,
        tax_cents: 0,
        grand_total_cents: 2500,
        paid_cents: 2500,
        balance_cents: 0,
        payment_method: "cash".to_string(),
        status: "paid".to_string(),
        cashier_id: user_id.clone(),
    };

    let committed = crate::commands::sales::do_commit_sale(&local, input).await.unwrap();
    assert_eq!(committed.lines.len(), 2);

    do_drain_and_push(&local, &remote).await.unwrap();

    let (remote_sale_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sales WHERE id = $1::uuid")
        .bind(&committed.sale.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_sale_count, 1, "the sale row itself must reach Postgres");

    let (remote_line_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sale_lines WHERE sale_id = $1::uuid")
        .bind(&committed.sale.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_line_count, 2, "both sale_lines rows must reach Postgres alongside the sale, not zero/partial");

    cleanup_sales(&remote).await;
    cleanup_products(&remote).await;
    cleanup_customers(&remote).await;
    sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
}

// Regression test for the exact bug class Phase 2b found (Task 5's
// Critical finding): if do_commit_sale ever stopped enqueueing the
// "sales"/"upsert" entry BEFORE the "customers"/"balance_delta" entry,
// push_balance_delta's marking UPDATE against sales.applied_to_balance
// would match zero rows (indistinguishable from "already applied"), and
// the customer's remote balance would silently never update. This proves
// the full drain-and-push path actually updates the remote balance, not
// just that the local transaction enqueues the right op names (Task 3's
// unit test already covers that; this proves the PUSH side too).
#[tokio::test]
async fn commit_sale_end_to_end_drain_actually_updates_the_remote_balance() {
    // do_create_product's category_id must resolve to a real remote
    // category row (Postgres products.category_id is uuid, FK'd to
    // categories) -- guard against the dedicated category pull-count
    // tests below racing on the shared categories table, matching
    // push_sale_upsert_pushes_the_sale_and_all_its_lines_together's
    // existing precedent for tests that create a category inline.
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    let user_id = insert_test_user(&remote, "sale-e2e@example.com").await;

    // Seed a category, customer and product locally AND push them
    // remotely first, via the same drain path a real device would use --
    // do_commit_sale's own preflight checks require the customer and
    // product to already exist locally.
    let category = do_create_category(&local, "E2E Category".to_string(), 1, None).await.unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &local, "E2E Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &local, "E2E Product".to_string(), "SKU-E2E".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 50.0, user_id.clone(),
    ).await.unwrap();
    do_drain_and_push(&local, &remote).await.unwrap();

    crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-E2E-1".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("E2E Customer".to_string()),
        lines: vec![crate::commands::sales::CommitSaleLine {
            product_id: product.id.clone(), name: "E2E Product".to_string(), qty: 2.0,
            unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
        }],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 400, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 400,
        paid_cents: 100, balance_cents: 300, payment_method: "credit".to_string(), status: "partial".to_string(),
        cashier_id: user_id.clone(),
    }).await.unwrap();

    do_drain_and_push(&local, &remote).await.unwrap();

    let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
        .bind(&customer.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_balance, 300, "remote customer balance must reflect the sale's unpaid portion");

    let (remote_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
        .bind(&product.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_stock, 48.0, "50 opening stock - 2 sold = 48 remotely too");

    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Two devices each commit an independent sale for the SAME customer
// (credit balance) while offline, then both sync -- proves the
// balance_delta's commutative `+= delta` design (not a full-row upsert)
// means the two devices' deltas land correctly regardless of push order,
// exactly mirroring the existing
// two_devices_receiving_payments_for_the_same_customer_both_land test's
// structure for payments.
#[tokio::test]
async fn two_devices_committing_sales_for_the_same_customer_both_land() {
    // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
    // for why this needs a real remote category row and the shared lock.
    let _guard = categories_test_lock().lock().await;
    let device_a = setup_test_db().await;
    let device_b = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    let user_id = insert_test_user(&remote, "two-device-sale@example.com").await;

    let category = do_create_category(&device_a, "Shared Category".to_string(), 1, None).await.unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &device_a, "Shared Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &device_a, "Shared Product".to_string(), "SKU-SHARED".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 100.0, user_id.clone(),
    ).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();
    do_pull_and_apply(&device_b, &remote).await.unwrap();

    crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-A".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("Shared Customer".to_string()),
        lines: vec![crate::commands::sales::CommitSaleLine {
            product_id: product.id.clone(), name: "Shared Product".to_string(), qty: 1.0,
            unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
        }],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
        paid_cents: 0, balance_cents: 200, payment_method: "credit".to_string(), status: "credit".to_string(),
        cashier_id: user_id.clone(),
    }).await.unwrap();

    crate::commands::sales::do_commit_sale(&device_b, crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-B".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("Shared Customer".to_string()),
        lines: vec![crate::commands::sales::CommitSaleLine {
            product_id: product.id.clone(), name: "Shared Product".to_string(), qty: 1.0,
            unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
        }],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
        paid_cents: 0, balance_cents: 200, payment_method: "credit".to_string(), status: "credit".to_string(),
        cashier_id: user_id.clone(),
    }).await.unwrap();

    // Push B first, then A -- order must not matter for a commutative delta.
    do_drain_and_push(&device_b, &remote).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
        .bind(&customer.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_balance, 400, "both devices' +200 deltas must land, regardless of push order");

    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Task 5's own review found that nothing anywhere in this plan actually
// exercises pull_sales -- every push-side test above proves the LOCAL
// outbox drains correctly, but none proves a SECOND device's
// pull_and_apply actually brings a remote-only sale (and its lines) down.
// Mirrors the existing pull_and_apply_brings_a_remote_only_category_into_local_sqlite
// precedent, extended to also assert the pulled sale's lines round-trip,
// not just the sale row itself.
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite() {
    // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
    // for why this needs a real remote category row and the shared lock.
    let _guard = categories_test_lock().lock().await;
    let device_a = setup_test_db().await;
    let device_b = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    let user_id = insert_test_user(&remote, "pull-sales@example.com").await;

    let category = do_create_category(&device_a, "Pull Category".to_string(), 1, None).await.unwrap();
    let customer = crate::commands::customers::do_create_customer(
        &device_a, "Pull Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &device_a, "Pull Product".to_string(), "SKU-PULL".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 50.0, user_id.clone(),
    ).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
        invoice_no: "INV-PULL-1".to_string(), sale_type: "retail".to_string(),
        customer_id: Some(customer.id.clone()), customer_name: Some("Pull Customer".to_string()),
        lines: vec![
            crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Pull Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            },
            crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Pull Product".to_string(), qty: 2.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            },
        ],
        invoice_discount_kind: None, invoice_discount_value: None,
        subtotal_cents: 600, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
        tax_rate_pct: None, tax_cents: 0, grand_total_cents: 600,
        paid_cents: 600, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
        cashier_id: user_id.clone(),
    }).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    // device_b never committed or pushed anything -- this is a pure pull.
    let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
    assert!(applied > 0, "pull_and_apply must report at least the pulled sale as applied");

    let (local_sale_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sales WHERE invoice_no = 'INV-PULL-1'")
        .fetch_one(&device_b)
        .await
        .unwrap();
    assert_eq!(local_sale_count, 1, "the remote-only sale must land locally on device_b");

    let (local_line_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM sale_lines WHERE sale_id = (SELECT id FROM sales WHERE invoice_no = 'INV-PULL-1')",
    )
    .fetch_one(&device_b)
    .await
    .unwrap();
    assert_eq!(local_line_count, 2, "both of the sale's lines must land locally too, not just the sale row");

    cleanup_sales(&remote).await;
    cleanup_customers(&remote).await;
    cleanup_products(&remote).await;
    cleanup_user(&remote, &user_id).await;
}
