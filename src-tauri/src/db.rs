use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{PgPool, SqlitePool};
use std::path::PathBuf;
use std::str::FromStr;
use tauri::AppHandle;

pub struct RemotePool(pub std::sync::Mutex<Option<sqlx::PgPool>>);

pub(crate) async fn do_get_remote_database_url(local: &SqlitePool) -> Result<Option<String>, String> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = 'remote_database_url'")
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    Ok(row.map(|(v,)| v).filter(|v| !v.is_empty()))
}

pub(crate) async fn do_save_remote_database_url_raw(local: &SqlitePool, url: Option<&str>) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO sync_state (key, value) VALUES ('remote_database_url', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(url.unwrap_or(""))
    .execute(local)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

// Resolves next to the running executable, not any hardcoded path -- this
// is what makes the install location the NSIS installer's directory-choice
// page (Task 4) picks actually authoritative: wherever the app ends up
// installed, its data lives right beside it, self-contained.
pub(crate) fn data_dir() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let exe_dir = exe.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "running executable has no parent directory")
    })?;
    Ok(exe_dir.join(crate::branding::DATA_DIR_NAME))
}

pub async fn init_local_pool(_app_handle: &AppHandle) -> Result<SqlitePool, sqlx::Error> {
    let data_dir = data_dir().expect("resolvable data dir");
    std::fs::create_dir_all(&data_dir).expect("create data dir");

    let db_path = data_dir.join(crate::branding::DB_FILENAME);
    // NOTE for anyone adding `.journal_mode(SqliteJournalMode::Wal)` here in
    // the future: commands/backup.rs's restore flow (do_restore_backup)
    // renames a backup file directly over this database's path, which is
    // only safe because SQLite's default rollback-journal mode leaves no
    // sidecar file after a clean close (pool.close() in do_restore_backup
    // guarantees a clean close first). WAL mode instead leaves a persistent
    // `-wal`/`-shm` sidecar that would NOT be replaced by the rename and
    // would be incorrectly replayed onto the restored database on next open,
    // corrupting it. If WAL mode is ever adopted, do_restore_backup must
    // also remove any `-wal`/`-shm` siblings of db_path as part of the swap.
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
        .create_if_missing(true)
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new().max_connections(5).connect_with(options).await?;

    sqlx::migrate!("./migrations/sqlite").run(&pool).await?;

    Ok(pool)
}

pub async fn init_remote_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect(database_url)
        .await?;

    sqlx::migrate!("./migrations/postgres").run(&pool).await?;

    Ok(pool)
}

#[cfg(test)]
pub mod test_helpers {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use sqlx::SqlitePool;
    use std::str::FromStr;

    // File-backed, not `sqlite::memory:` -- see this module's doc comment
    // in db.rs. The TempDir guard is leaked (`.keep()`) rather than dropped,
    // since dropping it can delete the file out from under a still-open pool.
    pub async fn setup_test_db() -> SqlitePool {
        let dir = tempfile::tempdir().expect("create temp dir for test db").keep();
        let db_path = dir.join("test.sqlite");
        let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))
            .expect("valid sqlite connect options")
            .create_if_missing(true)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("connect file-backed test sqlite db");
        sqlx::migrate!("./migrations/sqlite")
            .run(&pool)
            .await
            .expect("run migrations against test db");
        pool
    }
}

#[cfg(test)]
mod tests {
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
                "sale_lines", "sales", "stock_movements", "summaries", "summary_by_cashier",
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
                "ledger", "payments", "products", "purchase_lines", "purchases", "sale_lines",
                "sales", "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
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
                "sale_lines", "sales", "stock_movements", "summaries", "summary_by_cashier",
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
                "ledger", "payments", "products", "purchase_lines", "purchases", "sale_lines",
                "sales", "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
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
}
