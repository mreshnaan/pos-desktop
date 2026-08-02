#![cfg(test)]

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::sync::OnceLock;
use tokio::sync::Mutex as AsyncMutex;

// Both tests below read/write the WHOLE remote `categories` table (a
// full-table pull is the point of do_pull_and_apply), against the same
// shared dev Postgres database used by db.rs/auth.rs's Postgres tests.
// Cargo runs tests in parallel by default, so without this lock the two
// tests race: one test's row can appear in the other's full-table pull
// before its own cleanup runs. This mutex serializes just these two
// tests; it does not change do_pull_and_apply's real (correct) semantics.
pub(crate) fn categories_test_lock() -> &'static AsyncMutex<()> {
    static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| AsyncMutex::new(()))
}

pub(crate) async fn test_remote_pool() -> PgPool {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
    );
    PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
}

pub(crate) async fn cleanup_categories(pool: &PgPool) {
    sqlx::query("DELETE FROM categories").execute(pool).await.unwrap();
}

// summary_by_product REFERENCES products(id), summary_by_cashier REFERENCES
// users(id), and both REFERENCE summaries(date_key) -- Task 4's
// push_summary_delta/pull_summaries are the first code to actually write
// real rows into these three tables remotely, so any cleanup helper that
// deletes products or users must clear these children first (children
// deleted before summaries itself, to satisfy summaries' own FK).
pub(crate) async fn cleanup_summaries(pool: &PgPool) {
    sqlx::query("DELETE FROM summary_by_product").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM summary_by_cashier").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM summaries").execute(pool).await.unwrap();
}

pub(crate) async fn cleanup_products(pool: &PgPool) {
    cleanup_summaries(pool).await;
    sqlx::query("DELETE FROM stock_movements").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM products").execute(pool).await.unwrap();
}

pub(crate) async fn cleanup_customers(pool: &PgPool) {
    sqlx::query("DELETE FROM ledger").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM payments").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM customers").execute(pool).await.unwrap();
}

// sale_lines references sales (and both reference customers/products), so
// this must run BEFORE cleanup_customers/cleanup_products in any test that
// uses all three.
pub(crate) async fn cleanup_sales(pool: &PgPool) {
    sqlx::query("DELETE FROM sale_lines").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM sales").execute(pool).await.unwrap();
}

pub(crate) async fn cleanup_suppliers(pool: &PgPool) {
    sqlx::query("DELETE FROM suppliers").execute(pool).await.unwrap();
}

// purchase_lines references purchases (and both reference suppliers/
// products), so this must run BEFORE cleanup_suppliers/cleanup_products in
// any test that uses all three -- mirrors cleanup_sales's ordering note.
pub(crate) async fn cleanup_purchases(pool: &PgPool) {
    sqlx::query("DELETE FROM purchase_lines").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM purchases").execute(pool).await.unwrap();
}

// stock_movements.by REFERENCES users(id), so any test that inserts a
// real remote stock_movements row (needed now that push_stock_delta
// requires a matching movement row to mark as applied) needs a real user
// row to satisfy that FK.
pub(crate) async fn insert_test_user(pool: &PgPool, username: &str) -> String {
    // Self-cleaning: a prior test run that panicked before reaching its own
    // cleanup can leave a stale row behind. Delete any leftover row for this
    // username first so re-runs don't fail on a unique-constraint violation
    // that masks the real assertion failure. cleanup_summaries first: a
    // stale user can be referenced by a stale summary_by_cashier row (see
    // cleanup_summaries' comment above), which would otherwise block this
    // delete with the same kind of FK violation.
    cleanup_summaries(pool).await;
    sqlx::query("DELETE FROM users WHERE username = $1").bind(username).execute(pool).await.unwrap();
    let (id,): (String,) = sqlx::query_as(
        "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, 'x', 'Test User', 'admin', true)
         RETURNING id::text",
    )
    .bind(username)
    .fetch_one(pool)
    .await
    .unwrap();
    id
}

pub(crate) async fn cleanup_user(pool: &PgPool, id: &str) {
    cleanup_summaries(pool).await;
    sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(id).execute(pool).await.unwrap();
}

pub(crate) async fn cleanup_business_settings(pool: &PgPool) {
    sqlx::query("DELETE FROM business_settings").execute(pool).await.unwrap();
}

pub(crate) async fn cleanup_invoicing_settings(pool: &PgPool) {
    sqlx::query("DELETE FROM invoicing_settings").execute(pool).await.unwrap();
}
