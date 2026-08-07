#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn list_users_returns_all_rows_including_inactive_ones() {
    let pool = setup_test_db().await;
    sqlx::query(
        "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u1', 'Alice', 'admin', 1, '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u2', 'Bob', 'cashier', 0, '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let users = do_list_users(&pool).await.unwrap();

    assert_eq!(users.len(), 2);
    assert!(users.iter().any(|u| u.name == "Alice" && u.role == "admin" && u.active));
    assert!(users.iter().any(|u| u.name == "Bob" && u.role == "cashier" && !u.active));
}

#[tokio::test]
async fn list_users_returns_an_empty_vec_for_an_empty_table() {
    let pool = setup_test_db().await;

    let users = do_list_users(&pool).await.unwrap();

    assert!(users.is_empty());
}

#[tokio::test]
async fn create_user_writes_locally_and_enqueues_an_outbox_entry_with_zero_postgres_involvement() {
    let local = setup_test_db().await;

    let created = do_create_user(
        &local,
        "offline-admin".to_string(),
        "4821".to_string(),
        "Offline Admin".to_string(),
        "admin".to_string(),
        true,
    )
    .await
    .unwrap();

    assert_eq!(created.name, "Offline Admin");
    assert_eq!(created.role, "admin");
    assert!(created.active);

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().any(|u| u.id == created.id && u.name == "Offline Admin"));

    let (table_name, op, entity_id, payload_json): (String, String, String, String) = sqlx::query_as(
        "SELECT table_name, op, entity_id, payload_json FROM outbox WHERE entity_id = ?",
    )
    .bind(&created.id)
    .fetch_one(&local)
    .await
    .unwrap();
    assert_eq!(table_name, "users");
    assert_eq!(op, "upsert");
    assert_eq!(entity_id, created.id);
    let payload: serde_json::Value = serde_json::from_str(&payload_json).unwrap();
    assert_eq!(payload["username"], "offline-admin");
    assert_eq!(payload["name"], "Offline Admin");
    assert_eq!(payload["role"], "admin");
    assert_eq!(payload["active"], true);
    assert!(payload["pinHash"].as_str().unwrap().starts_with("$argon2"));
}

#[tokio::test]
async fn create_user_rejects_a_duplicate_username_locally_without_touching_the_outbox() {
    let local = setup_test_db().await;

    do_create_user(&local, "dupe".to_string(), "1111".to_string(), "First".to_string(), "cashier".to_string(), true)
        .await
        .unwrap();

    let result = do_create_user(&local, "dupe".to_string(), "2222".to_string(), "Second".to_string(), "cashier".to_string(), true).await;
    assert!(result.is_err());

    let local_users = do_list_users(&local).await.unwrap();
    assert_eq!(local_users.iter().filter(|u| u.name == "First" || u.name == "Second").count(), 1);

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
    assert_eq!(count, 1, "the rejected duplicate must not enqueue a second outbox entry");
}

#[tokio::test]
async fn update_user_rejects_an_unknown_id() {
    let local = setup_test_db().await;

    let result = do_update_user(&local, uuid::Uuid::new_v4().to_string(), "Ghost".to_string(), "cashier".to_string(), true).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn update_user_changes_role_and_active_locally_and_enqueues_an_outbox_entry() {
    let local = setup_test_db().await;
    let created = do_create_user(&local, "update-target".to_string(), "3333".to_string(), "Original Name".to_string(), "cashier".to_string(), true)
        .await
        .unwrap();

    let updated = do_update_user(&local, created.id.clone(), "Renamed".to_string(), "admin".to_string(), false)
        .await
        .unwrap();

    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.role, "admin");
    assert!(!updated.active);

    let local_users = do_list_users(&local).await.unwrap();
    let local_row = local_users.iter().find(|u| u.id == created.id).unwrap();
    assert_eq!(local_row.role, "admin");
    assert!(!local_row.active);

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE entity_id = ?")
        .bind(&created.id)
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(count, 2, "one outbox entry from create, one from this update");
}

#[tokio::test]
async fn create_user_rejects_a_pin_that_isnt_4_digits() {
    let local = setup_test_db().await;

    let too_short = do_create_user(&local, "bad-pin".to_string(), "12".to_string(), "Too Short".to_string(), "cashier".to_string(), true).await;
    assert!(too_short.is_err());
    assert_eq!(too_short.unwrap_err(), "PIN must be 4 digits");

    let non_numeric = do_create_user(&local, "bad-pin".to_string(), "12ab".to_string(), "Not Numeric".to_string(), "cashier".to_string(), true).await;
    assert!(non_numeric.is_err());
    assert_eq!(non_numeric.unwrap_err(), "PIN must be 4 digits");

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().all(|u| u.name != "Too Short" && u.name != "Not Numeric"));

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
    assert_eq!(count, 0, "no outbox entry for a rejected PIN");
}

#[tokio::test]
async fn create_user_normalizes_username_to_lowercase_and_enforces_case_insensitive_uniqueness() {
    let local = setup_test_db().await;

    let created = do_create_user(&local, "Case-Test".to_string(), "4444".to_string(), "Case Test".to_string(), "cashier".to_string(), true)
        .await
        .unwrap();

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().any(|u| u.id == created.id));

    let duplicate_result = do_create_user(&local, "CASE-TEST".to_string(), "5555".to_string(), "Case Test Duplicate".to_string(), "cashier".to_string(), true).await;
    assert!(duplicate_result.is_err(), "a different-case version of an existing username must be rejected as a duplicate");
}

#[tokio::test]
async fn create_user_rejects_an_empty_or_whitespace_only_username() {
    let local = setup_test_db().await;

    let empty_result = do_create_user(&local, "".to_string(), "1234".to_string(), "Empty".to_string(), "cashier".to_string(), true).await;
    assert!(empty_result.is_err());
    assert_eq!(empty_result.unwrap_err(), "username must not be empty");

    let whitespace_result = do_create_user(&local, "   ".to_string(), "5678".to_string(), "Whitespace".to_string(), "cashier".to_string(), true).await;
    assert!(whitespace_result.is_err());
    assert_eq!(whitespace_result.unwrap_err(), "username must not be empty");

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().all(|u| u.name != "Empty" && u.name != "Whitespace"));
}
