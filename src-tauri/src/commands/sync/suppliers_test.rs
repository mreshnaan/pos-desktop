#![cfg(test)]

use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply};
use crate::db::test_helpers::setup_test_db;

// Task 5: proves push_supplier_upsert's plain full-row upsert actually
// reaches Postgres via the real outbox drain path, mirroring
// drain_and_push_sends_a_pending_category_to_postgres_and_clears_the_outbox's
// structure exactly. No categories_test_lock needed -- this test never
// touches the categories table.
#[tokio::test]
async fn drain_and_push_sends_a_pending_supplier_to_postgres_and_clears_the_outbox() {
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_suppliers(&remote).await;
    crate::commands::suppliers::do_create_supplier(&local, "Acme Supplies".to_string(), Some("0771234567".to_string()), None)
        .await
        .unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 1);
    let (remaining,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
    assert_eq!(remaining, 0);
    let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM suppliers WHERE name = 'Acme Supplies'")
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_count, 1);

    cleanup_suppliers(&remote).await;
}

// Task 5: mirrors pull_and_apply_brings_a_remote_only_customer_into_local_sqlite
// exactly, for suppliers instead of customers. Holds categories_test_lock
// because do_pull_and_apply always pulls the whole categories table too,
// same reasoning as the customer/sale pull tests below.
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_supplier_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_suppliers(&remote).await;

    sqlx::query("INSERT INTO suppliers (name, phone, address, active) VALUES ('Remote Only Supplier', '0770000000', NULL, true)")
        .execute(&remote)
        .await
        .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM suppliers WHERE name = 'Remote Only Supplier'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Remote Only Supplier");

    cleanup_suppliers(&remote).await;
}
