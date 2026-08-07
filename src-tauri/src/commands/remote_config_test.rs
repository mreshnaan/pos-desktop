#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn do_save_remote_database_url_rejects_an_unreachable_url_and_changes_nothing() {
    let local = setup_test_db().await;

    let result = do_save_remote_database_url(
        &local,
        &crate::db::RemotePool(std::sync::Mutex::new(None)),
        Some("postgres://nobody:nothing@localhost:1/does-not-exist"),
    )
    .await;

    assert!(result.is_err());
    assert_eq!(crate::db::do_get_remote_database_url(&local).await.unwrap(), None);
}

#[tokio::test]
async fn do_save_remote_database_url_accepts_none_and_clears_the_live_pool() {
    let local = setup_test_db().await;
    let remote_state = crate::db::RemotePool(std::sync::Mutex::new(None));

    // Seed a persisted value first, so clearing it is a real assertion.
    crate::db::do_save_remote_database_url_raw(&local, Some("postgres://placeholder")).await.unwrap();

    do_save_remote_database_url(&local, &remote_state, None).await.unwrap();

    assert_eq!(crate::db::do_get_remote_database_url(&local).await.unwrap(), None);
    assert!(remote_state.0.lock().unwrap().is_none());
}

#[tokio::test]
async fn has_any_local_users_reflects_the_local_users_table() {
    let local = setup_test_db().await;

    assert!(!do_has_any_local_users(&local).await.unwrap());

    sqlx::query(
        "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u1', 'Alice', 'admin', 1, '2026-01-01T00:00:00Z')",
    )
    .execute(&local)
    .await
    .unwrap();

    assert!(do_has_any_local_users(&local).await.unwrap());
}
