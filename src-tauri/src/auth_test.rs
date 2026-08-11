#![cfg(test)]

use super::*;
use sqlx::postgres::PgPoolOptions;

async fn test_pool() -> PgPool {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
    );
    PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
}

// stock_movements.by, payments.received_by, sales.cashier_id,
// summary_by_cashier.cashier_id, and purchases.created_by all REFERENCE
// users(id) with no cascade -- the e2e suite shares this same Postgres
// and creates real rows in all of these tied to the seeded admin user,
// so a plain DELETE FROM users hits a live FK violation once e2e data
// exists. Clear the full chain first (mirrors commands/sync/
// test_support.rs's cleanup_products/cleanup_customers).
async fn cleanup_users(pool: &PgPool) {
    sqlx::query("DELETE FROM summary_by_product").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM summary_by_cashier").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM summaries").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM sale_lines").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM sales").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM purchase_lines").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM purchases").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM ledger").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM payments").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM stock_movements").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM users").execute(pool).await.unwrap();
}

#[test]
fn hash_pin_produces_a_hash_that_verify_pin_accepts() {
    let hash = hash_pin("4821").unwrap();
    assert!(verify_pin("4821", &hash).unwrap());
}

#[test]
fn verify_pin_rejects_the_wrong_pin() {
    let hash = hash_pin("4821").unwrap();
    assert!(!verify_pin("9999", &hash).unwrap());
}

#[tokio::test]
async fn do_login_succeeds_for_a_correct_active_user() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let pool = test_pool().await;
    cleanup_users(&pool).await;
    let hash = hash_pin("4821").unwrap();
    sqlx::query(
        "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind("admin")
    .bind(&hash)
    .bind("Admin")
    .bind("admin")
    .bind(true)
    .execute(&pool)
    .await
    .unwrap();

    let user = do_login(&local, Some(&pool), "admin", "4821").await.unwrap();

    assert_eq!(user.name, "Admin");
    assert_eq!(user.role, "admin");
    cleanup_users(&pool).await;
}

#[tokio::test]
async fn do_login_rejects_a_deactivated_user_even_with_the_correct_pin() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let pool = test_pool().await;
    cleanup_users(&pool).await;
    let hash = hash_pin("7734").unwrap();
    sqlx::query(
        "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind("inactive")
    .bind(&hash)
    .bind("Inactive")
    .bind("cashier")
    .bind(false)
    .execute(&pool)
    .await
    .unwrap();

    let result = do_login(&local, Some(&pool), "inactive", "7734").await;

    assert!(result.is_err());
    cleanup_users(&pool).await;
}

#[tokio::test]
async fn do_login_rejects_an_unknown_username() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let pool = test_pool().await;
    cleanup_users(&pool).await;

    let result = do_login(&local, Some(&pool), "nobody", "0000").await;

    assert!(result.is_err());
}

#[tokio::test]
async fn do_login_succeeds_when_username_has_leading_or_trailing_whitespace() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let pool = test_pool().await;
    cleanup_users(&pool).await;
    let hash = hash_pin("1234").unwrap();
    sqlx::query(
        "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind("admin")
    .bind(&hash)
    .bind("Admin")
    .bind("admin")
    .bind(true)
    .execute(&pool)
    .await
    .unwrap();

    let user = do_login(&local, Some(&pool), "  admin  ", "1234").await.unwrap();

    assert_eq!(user.name, "Admin");
    assert_eq!(user.role, "admin");
    cleanup_users(&pool).await;
}

#[tokio::test]
async fn do_login_succeeds_fully_offline_when_the_user_is_cached_locally() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let hash = hash_pin("4821").unwrap();
    sqlx::query(
        "INSERT INTO users (id, username, name, role, active, pin_hash, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind("local-user-1").bind("localadmin").bind("Local Admin").bind("admin").bind(true).bind(&hash)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&local)
    .await
    .unwrap();

    // remote: None -- this must succeed with zero network activity.
    let user = do_login(&local, None, "localadmin", "4821").await.unwrap();

    assert_eq!(user.name, "Local Admin");
    assert_eq!(user.role, "admin");
}

#[tokio::test]
async fn do_login_falls_back_to_remote_when_not_cached_locally_and_caches_the_result() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_pool().await;
    cleanup_users(&remote).await;
    let hash = hash_pin("9012").unwrap();
    sqlx::query("INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)")
        .bind("remoteonly").bind(&hash).bind("Remote Only").bind("cashier").bind(true)
        .execute(&remote)
        .await
        .unwrap();

    // Not in local SQLite at all yet.
    let user = do_login(&local, Some(&remote), "remoteonly", "9012").await.unwrap();
    assert_eq!(user.name, "Remote Only");

    // Now cached locally -- a second login with remote: None must also succeed.
    let cached = do_login(&local, None, "remoteonly", "9012").await.unwrap();
    assert_eq!(cached.name, "Remote Only");

    cleanup_users(&remote).await;
}

#[tokio::test]
async fn do_login_gives_a_clear_error_when_unknown_locally_and_no_remote_configured() {
    let local = crate::db::test_helpers::setup_test_db().await;

    let result = do_login(&local, None, "nobody", "0000").await;

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("hasn't synced"));
}

fn admin() -> CurrentUser {
    CurrentUser { id: "admin-1".to_string(), name: "Admin".to_string(), role: "admin".to_string(), active: true }
}

fn cashier() -> CurrentUser {
    CurrentUser { id: "cashier-1".to_string(), name: "Cashier".to_string(), role: "cashier".to_string(), active: true }
}

#[test]
fn require_admin_rejects_no_session() {
    assert!(require_admin(None).is_err());
}

#[test]
fn require_admin_rejects_a_cashier_session() {
    let u = cashier();
    assert!(require_admin(Some(&u)).is_err());
}

#[test]
fn require_admin_accepts_an_admin_session() {
    let u = admin();
    assert!(require_admin(Some(&u)).is_ok());
}

#[test]
fn scope_cashier_filter_rejects_no_session() {
    assert!(scope_cashier_filter(None, Some("cashier-1")).is_err());
}

#[test]
fn scope_cashier_filter_lets_an_admin_session_pass_any_requested_value_through() {
    let u = admin();
    assert_eq!(scope_cashier_filter(Some(&u), Some("someone-else")).unwrap(), Some("someone-else".to_string()));
    assert_eq!(scope_cashier_filter(Some(&u), None).unwrap(), None);
}

#[test]
fn scope_cashier_filter_accepts_a_cashier_session_requesting_its_own_id() {
    let u = cashier();
    assert_eq!(scope_cashier_filter(Some(&u), Some("cashier-1")).unwrap(), Some("cashier-1".to_string()));
}

#[test]
fn scope_cashier_filter_rejects_a_cashier_session_requesting_a_different_id() {
    let u = cashier();
    assert!(scope_cashier_filter(Some(&u), Some("someone-else")).is_err());
}

#[test]
fn scope_cashier_filter_rejects_a_cashier_session_requesting_no_id() {
    let u = cashier();
    assert!(scope_cashier_filter(Some(&u), None).is_err());
}

#[tokio::test]
async fn remembered_user_round_trips_through_local_sqlite() {
    let local = crate::db::test_helpers::setup_test_db().await;

    assert_eq!(do_get_remembered_user(&local).await.unwrap(), None);

    do_remember_user(&local, "user-42").await.unwrap();
    assert_eq!(do_get_remembered_user(&local).await.unwrap(), Some("user-42".to_string()));

    // A later login on the same device overwrites the previous id rather
    // than erroring or appending a second row.
    do_remember_user(&local, "user-99").await.unwrap();
    assert_eq!(do_get_remembered_user(&local).await.unwrap(), Some("user-99".to_string()));

    do_forget_remembered_user(&local).await.unwrap();
    assert_eq!(do_get_remembered_user(&local).await.unwrap(), None);
}

#[tokio::test]
async fn forgetting_a_user_that_was_never_remembered_does_not_error() {
    let local = crate::db::test_helpers::setup_test_db().await;

    do_forget_remembered_user(&local).await.unwrap();
    assert_eq!(do_get_remembered_user(&local).await.unwrap(), None);
}

#[test]
fn get_current_session_returns_none_before_any_login() {
    let session = SessionState(std::sync::Mutex::new(None));
    assert!(do_get_current_session(&session).is_none());
}

#[test]
fn get_current_session_returns_the_logged_in_user_after_login() {
    let session = SessionState(std::sync::Mutex::new(Some(admin())));
    assert_eq!(do_get_current_session(&session).unwrap().name, "Admin");
}
