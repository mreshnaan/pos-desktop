#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;
use sqlx::postgres::PgPoolOptions;

async fn test_remote_pool() -> PgPool {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
}

async fn cleanup_devices(pool: &PgPool) {
    sqlx::query("DELETE FROM devices").execute(pool).await.unwrap();
}

#[tokio::test]
async fn claims_the_first_available_letter() {
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_devices(&remote).await;

    let code = do_claim_device_code(&local, &remote).await.unwrap();

    assert_eq!(code, "A");
    cleanup_devices(&remote).await;
}

#[tokio::test]
async fn a_second_call_on_the_same_device_returns_the_cached_code_without_reclaiming() {
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_devices(&remote).await;

    let first = do_claim_device_code(&local, &remote).await.unwrap();
    let second = do_claim_device_code(&local, &remote).await.unwrap();

    assert_eq!(first, second);
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM devices").fetch_one(&remote).await.unwrap();
    assert_eq!(count, 1, "the second call must not claim a new remote row");
    cleanup_devices(&remote).await;
}

#[tokio::test]
async fn skips_letters_already_claimed_remotely_by_another_device() {
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_devices(&remote).await;
    sqlx::query("INSERT INTO devices (code) VALUES ('A')").execute(&remote).await.unwrap();

    let code = do_claim_device_code(&local, &remote).await.unwrap();

    assert_eq!(code, "B");
    cleanup_devices(&remote).await;
}
