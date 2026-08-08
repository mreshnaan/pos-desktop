#![cfg(test)]

use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply};
use crate::commands::categories::do_create_category;
use crate::db::test_helpers::setup_test_db;

// Task 5: mirrors push_sale_upsert_pushes_the_sale_and_all_its_lines_together
// exactly, for purchases instead of sales -- drives the real production
// path (do_record_purchase -> do_drain_and_push, nothing hand-inserted
// into remote) and asserts BOTH the purchase row AND all its
// purchase_lines rows land in Postgres.
#[tokio::test]
async fn push_purchase_upsert_pushes_the_purchase_and_all_its_lines_together() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    let user_id = insert_test_user(&remote, "purchase-line-integrity-test@example.com").await;

    let category = do_create_category(&local, "Purchase Line Integrity Category".to_string(), 1, None).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &local, "Purchase Line Integrity Product".to_string(), "SKU-PUR-LINE-INTEGRITY".to_string(), category.id.clone(),
        "pcs".to_string(), 300, 500, 400, 5.0, 0.0, user_id.clone(),
    )
    .await
    .unwrap();
    let supplier = crate::commands::suppliers::do_create_supplier(&local, "Line Integrity Supplier".to_string(), None, None)
        .await
        .unwrap();

    // Push the category/product/supplier to Postgres first so the
    // purchase's and purchase_lines' own foreign keys (supplier_id,
    // product_id) resolve when the purchase itself is pushed below.
    do_drain_and_push(&local, &remote).await.unwrap();

    let recorded = crate::commands::purchases::do_record_purchase(
        &local,
        crate::commands::purchases::RecordPurchaseInput {
            supplier_id: Some(supplier.id.clone()),
            supplier_name: Some(supplier.name.clone()),
            lines: vec![
                crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: product.name.clone(), qty: 2.0, unit_cost_cents: 300,
                },
                crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: product.name.clone(), qty: 1.0, unit_cost_cents: 300,
                },
            ],
            created_by: user_id.clone(),
        },
    )
    .await
    .unwrap();

    do_drain_and_push(&local, &remote).await.unwrap();

    let (remote_purchase_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM purchases WHERE id = $1::uuid")
        .bind(&recorded.purchase.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_purchase_count, 1, "the purchase row itself must reach Postgres");

    let (remote_line_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM purchase_lines WHERE purchase_id = $1::uuid")
        .bind(&recorded.purchase.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_line_count, 2, "both purchase_lines rows must reach Postgres alongside the purchase, not zero/partial");

    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Task 5: mirrors pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite
// exactly, for purchases instead of sales -- proves a second device's
// pull_and_apply actually brings a remote-only purchase (and its lines)
// down, not just that the pushing device's own drain succeeds.
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_purchase_and_its_lines_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let device_a = setup_test_db().await;
    let device_b = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    let user_id = insert_test_user(&remote, "pull-purchases@example.com").await;

    let category = do_create_category(&device_a, "Pull Purchase Category".to_string(), 1, None).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &device_a, "Pull Purchase Product".to_string(), "SKU-PULL-PUR".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 0.0, user_id.clone(),
    )
    .await
    .unwrap();
    let supplier = crate::commands::suppliers::do_create_supplier(&device_a, "Pull Purchase Supplier".to_string(), None, None)
        .await
        .unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    crate::commands::purchases::do_record_purchase(
        &device_a,
        crate::commands::purchases::RecordPurchaseInput {
            supplier_id: Some(supplier.id.clone()),
            supplier_name: Some(supplier.name.clone()),
            lines: vec![
                crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: "Pull Purchase Product".to_string(), qty: 1.0, unit_cost_cents: 200,
                },
                crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: "Pull Purchase Product".to_string(), qty: 2.0, unit_cost_cents: 200,
                },
            ],
            created_by: user_id.clone(),
        },
    )
    .await
    .unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    // device_b never recorded or pushed anything -- this is a pure pull.
    let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
    assert!(applied > 0, "pull_and_apply must report at least the pulled purchase as applied");

    let (local_purchase_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM purchases WHERE supplier_name = 'Pull Purchase Supplier'")
            .fetch_one(&device_b)
            .await
            .unwrap();
    assert_eq!(local_purchase_count, 1, "the remote-only purchase must land locally on device_b");

    let (local_line_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM purchase_lines WHERE purchase_id = (SELECT id FROM purchases WHERE supplier_name = 'Pull Purchase Supplier')",
    )
    .fetch_one(&device_b)
    .await
    .unwrap();
    assert_eq!(local_line_count, 2, "both of the purchase's lines must land locally too, not just the purchase row");

    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Task 6: purchases/suppliers have no balance/summary-style delta to test
// for idempotency (unlike sales) -- the risk here is purely the
// transactional multi-row push/pull correctness. Mirrors
// commit_sale_end_to_end_drain_actually_updates_the_remote_balance's
// structure exactly: records a purchase locally, drains it through the
// REAL do_record_purchase -> do_drain_and_push path (nothing hand-inserted
// into remote), then asserts remote products.stock_qty AND
// cost_price_cents both reflect it -- proving push_purchase_upsert's
// products/stock_delta and products/upsert outbox entries both actually
// land, not just one of the two.
#[tokio::test]
async fn commit_purchase_end_to_end_drain_actually_updates_remote_stock_and_cost() {
    // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
    // for why this needs a real remote category row and the shared lock.
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    let user_id = insert_test_user(&remote, "purchase-e2e@example.com").await;

    // Seed a category, product and supplier locally AND push them remotely
    // first, via the same drain path a real device would use --
    // do_record_purchase's own preflight checks require the product (and,
    // when set, the supplier) to already exist locally.
    let category = do_create_category(&local, "Purchase E2E Category".to_string(), 1, None).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &local, "Purchase E2E Product".to_string(), "SKU-PUR-E2E".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 20.0, user_id.clone(),
    ).await.unwrap();
    let supplier = crate::commands::suppliers::do_create_supplier(&local, "Purchase E2E Supplier".to_string(), None, None)
        .await
        .unwrap();
    do_drain_and_push(&local, &remote).await.unwrap();

    crate::commands::purchases::do_record_purchase(
        &local,
        crate::commands::purchases::RecordPurchaseInput {
            supplier_id: Some(supplier.id.clone()),
            supplier_name: Some(supplier.name.clone()),
            lines: vec![crate::commands::purchases::RecordPurchaseLine {
                product_id: product.id.clone(), name: "Purchase E2E Product".to_string(), qty: 10.0, unit_cost_cents: 200,
            }],
            created_by: user_id.clone(),
        },
    )
    .await
    .unwrap();

    do_drain_and_push(&local, &remote).await.unwrap();

    let (remote_stock, remote_cost): (f64, i32) =
        sqlx::query_as("SELECT stock_qty, cost_price_cents FROM products WHERE id = $1::uuid")
            .bind(&product.id)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(remote_stock, 30.0, "20 opening stock + 10 purchased = 30 remotely too");
    // (20 opening * 100 cost + 10 purchased * 200 cost) / 30 total = 133.33.. -> rounds to 133
    assert_eq!(remote_cost, 133, "remote cost_price_cents must reflect the same weighted average computed locally");

    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Two devices each record an independent purchase for the SAME product
// while offline, then both sync -- proves the products/stock_delta
// component is commutative (both devices' quantities land in the shared
// remote stock_qty regardless of push order, exactly like
// two_devices_pushing_stock_deltas_for_the_same_product_both_land), while
// the products/upsert component that carries cost_price_cents is a plain
// full-row overwrite -- NOT commutative, NOT averaged again on the server.
// The product starts at zero stock/cost so each device's own weighted-
// average computation collapses to "cost := this purchase's own cost"
// (do_record_purchase's old_qty <= 0 branch), independent of the other
// device's unseen purchase. Device A is drained fully, then device B, so
// the LAST push -- device B's full-row products/upsert -- is what remains
// in Postgres. This is the accepted client-computed-cost race (design
// spec §5, Task 4), not a bug: this test is a regression guard proving the
// CURRENT behavior, not a request to "fix" it.
#[tokio::test]
async fn two_devices_recording_purchases_for_the_same_product_both_land() {
    // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
    // for why this needs a real remote category row and the shared lock.
    let _guard = categories_test_lock().lock().await;
    let device_a = setup_test_db().await;
    let device_b = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    let user_id = insert_test_user(&remote, "two-device-purchase@example.com").await;

    let category = do_create_category(&device_a, "Two Device Purchase Category".to_string(), 1, None).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &device_a, "Two Device Purchase Product".to_string(), "SKU-2DEV-PUR".to_string(), category.id.clone(), "pcs".to_string(),
        0, 200, 150, 5.0, 0.0, user_id.clone(),
    ).await.unwrap();
    let supplier = crate::commands::suppliers::do_create_supplier(&device_a, "Two Device Purchase Supplier".to_string(), None, None)
        .await
        .unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();
    do_pull_and_apply(&device_b, &remote).await.unwrap();

    crate::commands::purchases::do_record_purchase(
        &device_a,
        crate::commands::purchases::RecordPurchaseInput {
            supplier_id: Some(supplier.id.clone()),
            supplier_name: Some(supplier.name.clone()),
            lines: vec![crate::commands::purchases::RecordPurchaseLine {
                product_id: product.id.clone(), name: "Two Device Purchase Product".to_string(), qty: 5.0, unit_cost_cents: 300,
            }],
            created_by: user_id.clone(),
        },
    )
    .await
    .unwrap();

    crate::commands::purchases::do_record_purchase(
        &device_b,
        crate::commands::purchases::RecordPurchaseInput {
            supplier_id: Some(supplier.id.clone()),
            supplier_name: Some(supplier.name.clone()),
            lines: vec![crate::commands::purchases::RecordPurchaseLine {
                product_id: product.id.clone(), name: "Two Device Purchase Product".to_string(), qty: 3.0, unit_cost_cents: 700,
            }],
            created_by: user_id.clone(),
        },
    )
    .await
    .unwrap();

    // Drain device A fully, then device B fully -- a specific, controlled
    // order so device B's products/upsert is deterministically the LAST
    // one to reach Postgres.
    do_drain_and_push(&device_a, &remote).await.unwrap();
    do_drain_and_push(&device_b, &remote).await.unwrap();

    let (remote_stock, remote_cost): (f64, i32) =
        sqlx::query_as("SELECT stock_qty, cost_price_cents FROM products WHERE id = $1::uuid")
            .bind(&product.id)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(remote_stock, 8.0, "5 (device A) + 3 (device B) = 8 -- the stock_delta component is commutative");
    assert_eq!(
        remote_cost, 700,
        "cost_price_cents is a plain full-row overwrite, not a commutative delta -- the LAST-pushed device \
         (B) wins outright, it is not silently averaged with device A's 300 again"
    );

    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// Mirrors pull_and_apply_brings_a_remote_only_purchase_and_its_lines_into_local_sqlite,
// but the supplier is deliberately pushed in the SAME drain as the
// purchase (rather than in an earlier drain, before the purchase even
// exists) so this test's real point is proving a purchase and its
// supplier can land TOGETHER in a single pull_and_apply call on a device
// that never pushed anything itself.
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_purchase_and_supplier_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let device_a = setup_test_db().await;
    let device_b = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    let user_id = insert_test_user(&remote, "pull-purchase-and-supplier@example.com").await;

    let category = do_create_category(&device_a, "Pull Purchase And Supplier Category".to_string(), 1, None).await.unwrap();
    let product = crate::commands::products::do_create_product(
        &device_a, "Pull Purchase And Supplier Product".to_string(), "SKU-PULL-PUR-SUP".to_string(), category.id.clone(), "pcs".to_string(),
        100, 200, 150, 5.0, 10.0, user_id.clone(),
    )
    .await
    .unwrap();
    // Push only the category/product first -- the supplier below is
    // created AFTER this drain, so it and the purchase that references it
    // both get pushed together in the SECOND drain.
    do_drain_and_push(&device_a, &remote).await.unwrap();

    let supplier = crate::commands::suppliers::do_create_supplier(&device_a, "Pull Purchase And Supplier Supplier".to_string(), None, None)
        .await
        .unwrap();
    crate::commands::purchases::do_record_purchase(
        &device_a,
        crate::commands::purchases::RecordPurchaseInput {
            supplier_id: Some(supplier.id.clone()),
            supplier_name: Some(supplier.name.clone()),
            lines: vec![crate::commands::purchases::RecordPurchaseLine {
                product_id: product.id.clone(), name: "Pull Purchase And Supplier Product".to_string(), qty: 4.0, unit_cost_cents: 200,
            }],
            created_by: user_id.clone(),
        },
    )
    .await
    .unwrap();
    // Supplier upsert and purchase upsert both sit in the outbox together
    // now -- this single drain pushes both to Postgres.
    do_drain_and_push(&device_a, &remote).await.unwrap();

    // device_b never records or pushes anything -- this is a pure pull,
    // and it must bring the purchase, its lines, AND the supplier down
    // together in one call.
    let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
    assert!(applied > 0, "pull_and_apply must report at least the pulled rows as applied");

    let (local_supplier_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM suppliers WHERE name = 'Pull Purchase And Supplier Supplier'")
            .fetch_one(&device_b)
            .await
            .unwrap();
    assert_eq!(local_supplier_count, 1, "the remote-only supplier must land locally on device_b");

    let (local_purchase_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM purchases WHERE supplier_name = 'Pull Purchase And Supplier Supplier'")
            .fetch_one(&device_b)
            .await
            .unwrap();
    assert_eq!(local_purchase_count, 1, "the remote-only purchase must land locally on device_b");

    let (local_line_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM purchase_lines WHERE purchase_id = (SELECT id FROM purchases WHERE supplier_name = 'Pull Purchase And Supplier Supplier')",
    )
    .fetch_one(&device_b)
    .await
    .unwrap();
    assert_eq!(local_line_count, 1, "the purchase's line must land locally too, not just the purchase row");

    cleanup_purchases(&remote).await;
    cleanup_products(&remote).await;
    cleanup_suppliers(&remote).await;
    cleanup_user(&remote, &user_id).await;
}
