use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{PgPool, SqlitePool};
use std::str::FromStr;
use tauri::{AppHandle, Manager};

pub const LOCAL_DB_FILENAME: &str = "novapos.sqlite";

pub async fn init_local_pool(app_handle: &AppHandle) -> Result<SqlitePool, sqlx::Error> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .expect("resolvable app data dir");
    std::fs::create_dir_all(&data_dir).expect("create app data dir");

    let db_path = data_dir.join(LOCAL_DB_FILENAME);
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
    use super::test_helpers;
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
        assert_eq!(names, vec!["categories", "outbox", "products", "stock_movements", "sync_state"]);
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
        assert_eq!(names, vec!["categories", "products", "stock_movements", "users"]);
    }

    #[tokio::test]
    async fn local_migrations_include_products_and_stock_movements() {
        let pool = test_helpers::setup_test_db().await;
        let tables: Vec<(String,)> = sqlx::query_as(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx_%' ORDER BY name",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
        assert_eq!(names, vec!["categories", "outbox", "products", "stock_movements", "sync_state"]);
    }

    #[tokio::test]
    async fn remote_migrations_include_products_and_stock_movements() {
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
        assert_eq!(names, vec!["categories", "products", "stock_movements", "users"]);
    }
}
