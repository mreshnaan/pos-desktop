#![cfg(test)]

use super::test_helpers::setup_test_db;

#[tokio::test]
async fn migrations_create_the_expected_tables() {
    let pool = setup_test_db().await;
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx_%' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(
        names,
        vec![
            "business_settings", "categories", "customers", "devices", "invoicing_settings",
            "ledger", "outbox", "payments", "products", "purchase_lines", "purchases",
            "quotation_lines", "quotations", "sale_lines", "sales", "stock_movements", "summaries", "summary_by_cashier",
            "summary_by_product", "suppliers", "sync_state", "users",
        ]
    );
}

// idx_products_sku (migrations/sqlite/0004_products_sku_unique.sql) gets
// dropped and must be recreated every time a later migration rebuilds the
// products table (e.g. 0005_stock_qty_fractional.sql's drop/rename
// dance) -- assert it still exists after a full fresh migration run, so a
// future rebuild that forgets to recreate it fails a test instead of
// shipping silently.
#[tokio::test]
async fn migrations_leave_the_products_sku_index_in_place() {
    let pool = setup_test_db().await;
    let indexes: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'idx_products_sku'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(indexes.len(), 1, "idx_products_sku must survive every SQLite migration, including table rebuilds");
}

#[tokio::test]
async fn remote_pool_migrates_the_expected_tables() {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
    );
    let pool = super::init_remote_pool(&database_url).await.expect("connect to dev postgres");

    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename != '_sqlx_migrations' ORDER BY tablename",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(
        names,
        vec![
            "business_settings", "categories", "customers", "devices", "invoicing_settings",
            "ledger", "payments", "products", "purchase_lines", "purchases", "quotation_lines",
            "quotations", "sale_lines", "sales", "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
            "suppliers", "users",
        ]
    );
}

#[tokio::test]
async fn local_migrations_include_customers_payments_and_ledger() {
    let pool = setup_test_db().await;
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx_%' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(
        names,
        vec![
            "business_settings", "categories", "customers", "devices", "invoicing_settings",
            "ledger", "outbox", "payments", "products", "purchase_lines", "purchases",
            "quotation_lines", "quotations", "sale_lines", "sales", "stock_movements", "summaries", "summary_by_cashier",
            "summary_by_product", "suppliers", "sync_state", "users",
        ]
    );
}

#[tokio::test]
async fn remote_migrations_include_customers_payments_and_ledger() {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
    );
    let pool = super::init_remote_pool(&database_url).await.expect("connect to dev postgres");
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename != '_sqlx_migrations' ORDER BY tablename",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(
        names,
        vec![
            "business_settings", "categories", "customers", "devices", "invoicing_settings",
            "ledger", "payments", "products", "purchase_lines", "purchases", "quotation_lines",
            "quotations", "sale_lines", "sales", "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
            "suppliers", "users",
        ]
    );
}

#[tokio::test]
async fn remote_database_url_round_trips_through_local_sqlite() {
    let local = setup_test_db().await;

    assert_eq!(super::do_get_remote_database_url(&local).await.unwrap(), None);

    super::do_save_remote_database_url_raw(&local, Some("postgres://user:pass@host/db")).await.unwrap();
    assert_eq!(
        super::do_get_remote_database_url(&local).await.unwrap(),
        Some("postgres://user:pass@host/db".to_string())
    );

    // Clearing it (None) must read back as None, not Some("").
    super::do_save_remote_database_url_raw(&local, None).await.unwrap();
    assert_eq!(super::do_get_remote_database_url(&local).await.unwrap(), None);
}

#[test]
fn data_dir_resolves_next_to_the_running_executable() {
    let expected = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join(crate::branding::DATA_DIR_NAME);

    let actual = super::data_dir().unwrap();

    assert_eq!(actual, expected);
}
