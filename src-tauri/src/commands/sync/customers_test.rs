#![cfg(test)]

use super::customers::*;
use super::test_support::*;
use super::do_pull_and_apply;

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_customer_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_customers(&remote).await;

    sqlx::query(
        "INSERT INTO customers (name, phone, type, balance_cents, active) VALUES ('Remote Only Customer', '0770000000', 'retail', 0, true)",
    )
    .execute(&remote)
    .await
    .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM customers WHERE name = 'Remote Only Customer'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Remote Only Customer");

    cleanup_customers(&remote).await;
}
