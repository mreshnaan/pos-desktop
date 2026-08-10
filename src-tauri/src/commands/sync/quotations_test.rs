#![cfg(test)]

use super::quotations::*;
use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply};
use crate::db::test_helpers::setup_test_db;

// entity ids and created_by must be valid uuid strings: quotations.id and
// quotations.created_by are both `uuid` columns on the remote side (created_by
// is also a real FK to users(id)), same constraint sales_test/purchases_test
// satisfy via insert_test_user + a real Uuid rather than a short literal.
fn payload(id: &str, quote_no: &str, status: &str, created_by: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "quoteNo": quote_no, "customerId": null, "customerName": "Walk-in",
        "type": "retail", "subtotalCents": 400, "lineDiscountCents": 0, "invoiceDiscountCents": 0,
        "discountTotalCents": 0, "taxRatePct": null, "taxCents": 0, "grandTotalCents": 400,
        "status": status, "expiresAt": "2026-08-23T00:00:00.000Z", "createdBy": created_by,
        "date": "2026-08-09T10:00:00.000Z", "updatedAt": "2026-08-09T10:00:00.000Z",
        "lines": [],
    })
}

const Q1: &str = "00000000-0000-0000-0000-000000000001";
const Q2: &str = "00000000-0000-0000-0000-000000000002";
const Q3: &str = "00000000-0000-0000-0000-000000000003";

#[tokio::test]
async fn drain_and_push_sends_a_pending_quotation_to_postgres_and_clears_the_outbox() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_quotations(&remote).await;
    let user_id = insert_test_user(&remote, "quotation-push-test@example.com").await;

    let mut tx = local.begin().await.unwrap();
    crate::commands::sync::enqueue_outbox_tx(&mut tx, "quotations", "upsert", Q1, &payload(Q1, "QUO-1", "open", &user_id))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 1);
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM quotations WHERE quote_no = 'QUO-1'")
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(count, 1);

    cleanup_quotations(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_quotation_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_quotations(&remote).await;
    let user_id = insert_test_user(&remote, "quotation-pull-test@example.com").await;
    push_quotation_upsert(&remote, Q2, &payload(Q2, "QUO-2", "open", &user_id)).await.unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (status,): (String,) = sqlx::query_as("SELECT status FROM quotations WHERE id = ?")
        .bind(Q2)
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(status, "open");

    cleanup_quotations(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

// converted_sale_id is a real FK (REFERENCES sales(id), DEFERRABLE INITIALLY
// DEFERRED -- but push_quotation_convert's UPDATE runs as its own implicit
// one-statement transaction, so the deferred check still fires at the end of
// that statement), so this needs an actual sales row to point at, not just a
// well-formed uuid.
const SALE_ID: &str = "44444444-4444-4444-4444-444444444444";

#[tokio::test]
async fn push_quotation_convert_updates_status_and_converted_sale_id() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_quotations(&remote).await;
    cleanup_sales(&remote).await;
    let user_id = insert_test_user(&remote, "quotation-convert-test@example.com").await;
    push_quotation_upsert(&remote, Q3, &payload(Q3, "QUO-3", "open", &user_id)).await.unwrap();

    sqlx::query(
        "INSERT INTO sales (id, invoice_no, type, subtotal_cents, line_discount_cents, invoice_discount_cents,
            discount_total_cents, tax_cents, grand_total_cents, paid_cents, balance_cents, payment_method,
            status, cashier_id, date)
         VALUES ($1::uuid, 'INV-QUOTATION-CONVERT-TEST', 'retail', 400, 0, 0, 0, 0, 400, 400, 0, 'cash',
            'paid', $2::uuid, now())",
    )
    .bind(SALE_ID)
    .bind(&user_id)
    .execute(&remote)
    .await
    .unwrap();

    push_quotation_convert(
        &remote,
        &serde_json::json!({ "id": Q3, "convertedSaleId": SALE_ID }),
    )
    .await
    .unwrap();

    let (status, converted): (String, Option<String>) =
        sqlx::query_as("SELECT status, converted_sale_id::text FROM quotations WHERE id = $1::uuid")
            .bind(Q3)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(status, "converted");
    assert_eq!(converted.as_deref(), Some(SALE_ID));

    cleanup_quotations(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_user(&remote, &user_id).await;
}

const Q4: &str = "00000000-0000-0000-0000-000000000004";
const SALE_ID_2: &str = "55555555-5555-5555-5555-555555555555";

// Regression for a real bug caught in review: push_quotation_convert used to
// leave updated_at untouched, so a peer that already pulled the pre-convert
// row (advancing its cursor past the original updated_at) would never
// re-select it -- pull_quotations' cursor is `WHERE updated_at > $cursor`,
// and nothing else in Postgres bumps that column. This proves a device that
// already has the quotation open still sees it flip to converted on a later
// pull, not just a device pulling it for the first time.
#[tokio::test]
async fn a_device_that_already_pulled_a_quotation_sees_it_converted_on_a_later_pull() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_quotations(&remote).await;
    cleanup_sales(&remote).await;
    let user_id = insert_test_user(&remote, "quotation-propagation-test@example.com").await;

    push_quotation_upsert(&remote, Q4, &payload(Q4, "QUO-4", "open", &user_id)).await.unwrap();
    do_pull_and_apply(&local, &remote).await.unwrap();
    let (status_before,): (String,) = sqlx::query_as("SELECT status FROM quotations WHERE id = ?")
        .bind(Q4)
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(status_before, "open");

    sqlx::query(
        "INSERT INTO sales (id, invoice_no, type, subtotal_cents, line_discount_cents, invoice_discount_cents,
            discount_total_cents, tax_cents, grand_total_cents, paid_cents, balance_cents, payment_method,
            status, cashier_id, date)
         VALUES ($1::uuid, 'INV-PROPAGATION-TEST', 'retail', 400, 0, 0, 0, 0, 400, 400, 0, 'cash',
            'paid', $2::uuid, now())",
    )
    .bind(SALE_ID_2)
    .bind(&user_id)
    .execute(&remote)
    .await
    .unwrap();
    push_quotation_convert(
        &remote,
        &serde_json::json!({ "id": Q4, "convertedSaleId": SALE_ID_2 }),
    )
    .await
    .unwrap();

    do_pull_and_apply(&local, &remote).await.unwrap();
    let (status_after, converted): (String, Option<String>) =
        sqlx::query_as("SELECT status, converted_sale_id FROM quotations WHERE id = ?")
            .bind(Q4)
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(status_after, "converted");
    assert_eq!(converted.as_deref(), Some(SALE_ID_2));

    cleanup_quotations(&remote).await;
    cleanup_sales(&remote).await;
    cleanup_user(&remote, &user_id).await;
}
