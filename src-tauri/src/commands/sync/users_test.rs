#![cfg(test)]

use super::do_pull_and_apply;
use super::test_support::*;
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
