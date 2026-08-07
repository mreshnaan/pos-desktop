#![cfg(test)]

use super::do_pull_and_apply;
use super::test_support::*;
use super::users::push_users_upsert;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_user_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    let user_id = insert_test_user(&remote, "pull-users-remote-only-test@example.com").await;

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name, role, active): (String, String, bool) =
        sqlx::query_as("SELECT name, role, active FROM users WHERE id = ?")
            .bind(&user_id)
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(name, "Test User");
    assert_eq!(role, "admin");
    assert!(active);

    cleanup_user(&remote, &user_id).await;
}

#[tokio::test]
async fn push_users_upsert_creates_the_remote_row_with_username_and_pin_hash() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    let id = uuid::Uuid::new_v4().to_string();
    cleanup_user(&remote, &id).await;

    let payload = serde_json::json!({
        "username": "push-test-user", "name": "Push Test", "role": "cashier",
        "active": true, "pinHash": "$argon2id$fake$hash", "updatedAt": "2026-01-01T00:00:00Z",
    });

    push_users_upsert(&remote, &id, &payload).await.unwrap();

    let (username, name, role, active, pin_hash): (String, String, String, bool, String) =
        sqlx::query_as("SELECT username, name, role, active, pin_hash FROM users WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(username, "push-test-user");
    assert_eq!(name, "Push Test");
    assert_eq!(role, "cashier");
    assert!(active);
    assert_eq!(pin_hash, "$argon2id$fake$hash");

    cleanup_user(&remote, &id).await;
}

#[tokio::test]
async fn push_users_upsert_on_an_existing_row_without_username_or_pin_hash_leaves_them_unchanged() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    let id = insert_test_user(&remote, "push-update-test").await;

    // An update payload (Task 3's do_update_user shape): no username/pinHash keys at all.
    let payload = serde_json::json!({ "name": "Renamed", "role": "admin", "active": false, "updatedAt": "2026-01-02T00:00:00Z" });

    push_users_upsert(&remote, &id, &payload).await.unwrap();

    let (username, name, role, active): (String, String, String, bool) =
        sqlx::query_as("SELECT username, name, role, active FROM users WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(username, "push-update-test", "username must be untouched by an update payload that omits it");
    assert_eq!(name, "Renamed");
    assert_eq!(role, "admin");
    assert!(!active);

    cleanup_user(&remote, &id).await;
}
