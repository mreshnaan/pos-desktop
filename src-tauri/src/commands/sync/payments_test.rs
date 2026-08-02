#![cfg(test)]

use super::payments::*;
use super::test_support::*;
use super::{do_drain_and_push, enqueue_outbox_tx};

// Direct proof that balance_delta sync is safe under concurrency, mirroring
// two_devices_pushing_stock_deltas_for_the_same_product_both_land exactly --
// two independent local outboxes (simulating two devices), each pushing its
// own payment for the SAME remote customer, both land regardless of order.
#[tokio::test]
async fn two_devices_receiving_payments_for_the_same_customer_both_land() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_customers(&remote).await;

    let customer_id: (String,) = sqlx::query_as(
        "INSERT INTO customers (name, phone, type, balance_cents, active) VALUES ('Shared Customer', '0770000000', 'retail', 10000, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();
    let customer_id = customer_id.0;

    let user_id = insert_test_user(&remote, "customer-sync-test@example.com").await;

    let payment_a: (String,) = sqlx::query_as(
        "INSERT INTO payments (customer_id, amount_cents, method, date, received_by) VALUES ($1::uuid, 3000, 'cash', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&customer_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let payment_b: (String,) = sqlx::query_as(
        "INSERT INTO payments (customer_id, amount_cents, method, date, received_by) VALUES ($1::uuid, 5000, 'cash', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&customer_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let device_a = crate::db::test_helpers::setup_test_db().await;
    let mut tx_a = device_a.begin().await.unwrap();
    enqueue_outbox_tx(
        &mut tx_a, "customers", "balance_delta", &customer_id,
        &serde_json::json!({ "customerId": customer_id, "delta": -3000, "paymentId": payment_a.0 }),
    ).await.unwrap();
    tx_a.commit().await.unwrap();

    let device_b = crate::db::test_helpers::setup_test_db().await;
    let mut tx_b = device_b.begin().await.unwrap();
    enqueue_outbox_tx(
        &mut tx_b, "customers", "balance_delta", &customer_id,
        &serde_json::json!({ "customerId": customer_id, "delta": -5000, "paymentId": payment_b.0 }),
    ).await.unwrap();
    tx_b.commit().await.unwrap();

    // Push B first, then A -- order must not matter.
    do_drain_and_push(&device_b, &remote).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    // balance_cents is Postgres `integer` (int4), not bigint -- decoding
    // as i64 here mismatches sqlx's strict type check (INT8 vs INT4) and
    // errors at runtime, so this uses i32 rather than the brief's literal
    // i64 (see the task report's Deviations section).
    let (final_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
        .bind(&customer_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_balance, 2000, "10000 - 3000 - 5000 = 2000, regardless of which device's push landed first");

    cleanup_customers(&remote).await;
    sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
}

// Direct idempotency proof, shipped alongside the mechanism from day one
// (see the Phase 2b design spec §7) rather than added after a review finds
// the gap -- mirrors push_stock_delta_is_idempotent_under_outbox_redelivery.
#[tokio::test]
async fn push_balance_delta_is_idempotent_under_outbox_redelivery() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_customers(&remote).await;

    let customer_id: (String,) = sqlx::query_as(
        "INSERT INTO customers (name, phone, type, balance_cents, active) VALUES ('Idempotency Customer', '0770000000', 'retail', 10000, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();
    let customer_id = customer_id.0;

    let user_id = insert_test_user(&remote, "customer-idempotency-test@example.com").await;

    let payment_id: (String,) = sqlx::query_as(
        "INSERT INTO payments (customer_id, amount_cents, method, date, received_by) VALUES ($1::uuid, 2500, 'cash', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&customer_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let payload = serde_json::json!({ "customerId": customer_id, "delta": -2500, "paymentId": payment_id.0 });

    push_balance_delta(&remote, &payload).await.unwrap();
    push_balance_delta(&remote, &payload).await.unwrap();

    // Same i32-vs-i64 fix as the concurrent-payment test above --
    // balance_cents is Postgres `integer` (int4).
    let (final_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
        .bind(&customer_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_balance, 7500, "10000 - 2500 applied exactly ONCE despite the delta being pushed twice");

    cleanup_customers(&remote).await;
    sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
}

// Regression test for the Task 5 review's Important finding: push_balance_delta's
// own comment says a payload with both paymentId and saleId present "must
// fail loudly rather than guess", but the original if/else-if chain just
// silently preferred paymentId whenever both were present, never detecting
// that case. This proves a payload carrying BOTH markers is rejected --
// and, since the rejection happens before any query runs (both `.as_str()`
// reads happen before the match), no `test_remote_pool()` query setup is
// needed beyond obtaining the pool itself.
#[tokio::test]
async fn push_balance_delta_rejects_a_payload_with_both_payment_id_and_sale_id() {
    let remote = test_remote_pool().await;
    let payload = serde_json::json!({
        "customerId": uuid::Uuid::new_v4().to_string(),
        "delta": 100,
        "paymentId": uuid::Uuid::new_v4().to_string(),
        "saleId": uuid::Uuid::new_v4().to_string(),
    });

    let result = push_balance_delta(&remote, &payload).await;

    assert!(result.is_err(), "a payload carrying both markers must be rejected, not silently resolved to one");
}

// Genuine end-to-end regression test for the Task 5 Critical finding:
// every OTHER test in this module either hand-inserts a `payments` row
// directly into Postgres (two_devices_receiving_payments_for_the_same_customer_both_land,
// push_balance_delta_is_idempotent_under_outbox_redelivery above) or calls
// push_balance_delta directly -- both bypass do_receive_payment entirely,
// masking the exact gap this test catches. This drives the REAL
// production path (do_create_customer -> do_receive_payment ->
// do_drain_and_push, nothing hand-inserted into remote `payments`) and
// asserts the remote customer's balance_cents actually reflects the
// payment. Before the fix (do_receive_payment enqueuing a "payments"/
// "upsert" outbox entry, and do_drain_and_push dispatching it via
// push_payment_upsert), this reproduced the reviewer's exact failure:
// remote_balance stayed at 10000 (unchanged) and remote_payments was 0,
// because push_balance_delta's marking UPDATE on payments.applied_to_balance
// matched zero rows (no matching payments row ever reached Postgres) --
// indistinguishable from "already applied on a prior run" -- so the delta
// was silently skipped and the outbox entry deleted as if it had
// succeeded.
#[tokio::test]
async fn receive_payment_end_to_end_drain_actually_updates_the_remote_balance() {
    let _guard = categories_test_lock().lock().await;
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_customers(&remote).await;

    let user_id = insert_test_user(&remote, "receive-payment-e2e-test@example.com").await;

    let created = crate::commands::customers::do_create_customer(
        &local, "End To End Customer".to_string(), "0770000000".to_string(), None, None,
        "retail".to_string(), None,
    )
    .await
    .unwrap();

    // Push the customer's own "upsert" entry first so the row exists
    // remotely, then seed both the local and remote balance to 10000 --
    // push_customer_upsert deliberately never carries balance_cents (only
    // balance_delta may ever change it), so this mirrors a customer that
    // already has a running balance of 10000 from prior (already-synced)
    // activity.
    do_drain_and_push(&local, &remote).await.unwrap();
    sqlx::query("UPDATE customers SET balance_cents = 10000 WHERE id = ?").bind(&created.id).execute(&local).await.unwrap();
    sqlx::query("UPDATE customers SET balance_cents = 10000 WHERE id = $1::uuid").bind(&created.id).execute(&remote).await.unwrap();

    // The real production call -- NOT a hand-inserted remote `payments`
    // row -- exercising do_receive_payment's outbox-enqueue fix directly.
    crate::commands::customers::do_receive_payment(
        &local, created.id.clone(), 2500, "cash".to_string(), user_id.clone(),
    )
    .await
    .unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();
    assert_eq!(pushed, 3, "the payment's payments upsert, ledger upsert, and balance_delta entries must all drain");

    let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
        .bind(&created.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_balance, 7500, "10000 - 2500 must actually land in Postgres, not stay unapplied at 10000");

    let (remote_payments,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM payments WHERE customer_id = $1::uuid")
        .bind(&created.id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_payments, 1, "the payments row itself must reach Postgres, not just its downstream ledger/delta effects");

    cleanup_customers(&remote).await;
    sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
}
