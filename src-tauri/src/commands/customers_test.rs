#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;
use uuid::Uuid;

const DEFAULT_TYPE: &str = "retail";

async fn insert_test_customer(pool: &SqlitePool, name: &str, customer_type: &str, balance_cents: i64) -> String {
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO customers (id, name, phone, type, balance_cents, active, updated_at)
         VALUES (?, ?, '0770000000', ?, ?, 1, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(customer_type)
    .bind(balance_cents)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn lists_active_customers_ordered_by_name_with_pagination() {
    let pool = setup_test_db().await;
    insert_test_customer(&pool, "Zebra Traders", DEFAULT_TYPE, 0).await;
    insert_test_customer(&pool, "Apex Stores", DEFAULT_TYPE, 0).await;

    let filters = CustomerFilters { customer_type: None, dues_only: None };
    let (page1, cursor) = do_list_customers(&pool, filters, None, 1).await.unwrap();
    assert_eq!(page1.len(), 1);
    assert_eq!(page1[0].name, "Apex Stores");
    assert!(cursor.is_some());

    let filters2 = CustomerFilters { customer_type: None, dues_only: None };
    let (page2, cursor2) = do_list_customers(&pool, filters2, cursor, 1).await.unwrap();
    assert_eq!(page2.len(), 1);
    assert_eq!(page2[0].name, "Zebra Traders");
    assert!(cursor2.is_none());
}

#[tokio::test]
async fn dues_only_filter_orders_by_balance_descending() {
    let pool = setup_test_db().await;
    insert_test_customer(&pool, "Small Debt", DEFAULT_TYPE, 500).await;
    insert_test_customer(&pool, "Big Debt", DEFAULT_TYPE, 5000).await;
    insert_test_customer(&pool, "No Debt", DEFAULT_TYPE, 0).await;

    let filters = CustomerFilters { customer_type: None, dues_only: Some(true) };
    let (page, _) = do_list_customers(&pool, filters, None, 10).await.unwrap();

    assert_eq!(page.len(), 2);
    assert_eq!(page[0].name, "Big Debt");
    assert_eq!(page[1].name, "Small Debt");
}

#[tokio::test]
async fn search_by_name_matches_a_case_insensitive_prefix() {
    let pool = setup_test_db().await;
    insert_test_customer(&pool, "Blue Traders", DEFAULT_TYPE, 0).await;
    insert_test_customer(&pool, "Red Traders", DEFAULT_TYPE, 0).await;

    let results = do_search_customers_by_name(&pool, "blue".to_string(), 10).await.unwrap();

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].name, "Blue Traders");
}

#[tokio::test]
async fn get_total_dues_sums_only_customers_with_a_positive_balance() {
    let pool = setup_test_db().await;
    insert_test_customer(&pool, "Owes 500", DEFAULT_TYPE, 500).await;
    insert_test_customer(&pool, "Owes 700", DEFAULT_TYPE, 700).await;
    insert_test_customer(&pool, "Owes Nothing", DEFAULT_TYPE, 0).await;

    let total = do_get_total_dues(&pool).await.unwrap();

    assert_eq!(total, 1200);
}

#[tokio::test]
async fn list_ledger_for_customer_orders_newest_first_with_pagination() {
    let pool = setup_test_db().await;
    let customer_id = insert_test_customer(&pool, "Ledger Customer", DEFAULT_TYPE, 0).await;
    for (label, date) in [("Older", "2026-01-01T00:00:00Z"), ("Newer", "2026-02-01T00:00:00Z")] {
        sqlx::query(
            "INSERT INTO ledger (id, customer_id, kind, ref_id, label, amount_cents, date) VALUES (?, ?, 'payment', ?, ?, -100, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&customer_id)
        .bind(Uuid::new_v4().to_string())
        .bind(label)
        .bind(date)
        .execute(&pool)
        .await
        .unwrap();
    }

    let (page, cursor) = do_list_ledger_for_customer(&pool, customer_id.clone(), None, 1).await.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].label, "Newer");
    assert!(cursor.is_some());

    let (page2, cursor2) = do_list_ledger_for_customer(&pool, customer_id, cursor, 1).await.unwrap();
    assert_eq!(page2.len(), 1);
    assert_eq!(page2[0].label, "Older");
    assert!(cursor2.is_none());
}

#[tokio::test]
async fn get_customer_finds_the_matching_customer_by_id() {
    let pool = setup_test_db().await;
    let id = insert_test_customer(&pool, "Findable By Id", DEFAULT_TYPE, 0).await;

    let found = do_get_customer(&pool, id).await.unwrap();

    assert_eq!(found.unwrap().name, "Findable By Id");
}

#[tokio::test]
async fn get_customer_returns_none_for_an_unknown_id() {
    let pool = setup_test_db().await;
    let found = do_get_customer(&pool, Uuid::new_v4().to_string()).await.unwrap();
    assert!(found.is_none());
}

#[tokio::test]
async fn list_customers_with_dues_returns_only_customers_with_a_positive_balance_ordered_descending() {
    let pool = setup_test_db().await;
    insert_test_customer(&pool, "Small Debt", DEFAULT_TYPE, 500).await;
    insert_test_customer(&pool, "Big Debt", DEFAULT_TYPE, 5000).await;
    insert_test_customer(&pool, "No Debt", DEFAULT_TYPE, 0).await;

    let page = do_list_customers_with_dues(&pool, 10).await.unwrap();

    assert_eq!(page.len(), 2);
    assert_eq!(page[0].name, "Big Debt");
    assert_eq!(page[1].name, "Small Debt");
}

#[tokio::test]
async fn creates_a_customer_with_zero_starting_balance() {
    let pool = setup_test_db().await;
    let customer = do_create_customer(
        &pool, "New Customer".to_string(), "0771234567".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();

    assert_eq!(customer.balance_cents, 0);
    assert_eq!(customer.name, "New Customer");
}

#[tokio::test]
async fn update_never_changes_balance_cents() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Original".to_string(), "0771234567".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    sqlx::query("UPDATE customers SET balance_cents = 4200 WHERE id = ?").bind(&created.id).execute(&pool).await.unwrap();

    let updated = do_update_customer(
        &pool, created.id.clone(), "Renamed".to_string(), "0771234567".to_string(), None, None,
        "wholesale".to_string(), None, true,
    ).await.unwrap();

    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.balance_cents, 4200, "update_customer's own UPDATE statement never touches balance_cents");
}

#[tokio::test]
async fn deactivate_preserves_all_other_fields() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Keep My Fields".to_string(), "0771234567".to_string(),
        Some("keep@example.com".to_string()), None, "retail".to_string(), None,
    ).await.unwrap();

    do_deactivate_customer(&pool, created.id.clone()).await.unwrap();

    let after = do_get_customer(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.name, "Keep My Fields");
    assert_eq!(after.email, Some("keep@example.com".to_string()));
    assert!(!after.active);
}

#[tokio::test]
async fn update_rejects_an_unknown_id() {
    let pool = setup_test_db().await;
    let result = do_update_customer(
        &pool, uuid::Uuid::new_v4().to_string(), "Ghost".to_string(), "0770000000".to_string(),
        None, None, "retail".to_string(), None, true,
    ).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn receive_payment_decrements_the_local_balance() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Debtor".to_string(), "0771234567".to_string(), None, None, "retail".to_string(), None,
    ).await.unwrap();
    sqlx::query("UPDATE customers SET balance_cents = 5000 WHERE id = ?").bind(&created.id).execute(&pool).await.unwrap();

    do_receive_payment(&pool, created.id.clone(), 2000, "cash".to_string(), "user-1".to_string()).await.unwrap();

    let after = do_get_customer(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.balance_cents, 3000);
}

#[tokio::test]
async fn receive_payment_records_ledger_and_enqueues_three_outbox_entries() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Tracked".to_string(), "0771234567".to_string(), None, None, "retail".to_string(), None,
    ).await.unwrap();

    do_receive_payment(&pool, created.id.clone(), 1500, "card".to_string(), "user-1".to_string()).await.unwrap();

    let (kind, amount, label): (String, i64, String) =
        sqlx::query_as("SELECT kind, amount_cents, label FROM ledger WHERE customer_id = ?")
            .bind(&created.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kind, "payment");
    assert_eq!(amount, -1500);
    assert_eq!(label, "Payment (card)");

    // create_customer's own "upsert" entry, plus receive_payment's three
    // entries (payments upsert + ledger upsert + balance_delta). The
    // payments upsert is the Task 5 Critical-finding fix: without it, the
    // payments row never reached Postgres and push_balance_delta's
    // idempotency marker matched zero rows there.
    let (total_outbox,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&pool).await.unwrap();
    assert_eq!(total_outbox, 4);
    let (delta_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'customers' AND op = 'balance_delta'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(delta_count, 1);
    let (payment_upsert_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'payments' AND op = 'upsert'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(payment_upsert_count, 1);
}

#[tokio::test]
async fn receive_payment_rejects_an_unknown_customer() {
    let pool = setup_test_db().await;
    let result = do_receive_payment(
        &pool, uuid::Uuid::new_v4().to_string(), 1000, "cash".to_string(), "user-1".to_string(),
    ).await;
    assert!(result.is_err());
}
