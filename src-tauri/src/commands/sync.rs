use serde_json::Value;
use sqlx::{PgPool, Row, Sqlite, SqlitePool, Transaction};
use tauri::State;

const SYNC_CURSOR_KEY: &str = "categories_last_pulled_at";

// Inserts the outbox row in the SAME transaction as the caller's table
// write, so a crash rolls back both or neither -- the concrete correctness
// improvement over the superseded Dexie/IndexedDB design.
pub async fn enqueue_outbox_tx(
    tx: &mut Transaction<'_, Sqlite>,
    table: &str,
    op: &str,
    entity_id: &str,
    payload: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO outbox (table_name, op, entity_id, payload_json, client_updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(table)
    .bind(op)
    .bind(entity_id)
    .bind(payload.to_string())
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct OutboxEntryRow {
    id: i64,
    table_name: String,
    op: String,
    entity_id: String,
    payload_json: String,
}

// Pushes each pending outbox entry straight to Postgres (no HTTP -- there is
// no API server in this architecture). Stops at the first failure so
// ordering is never violated, matching the superseded design's SyncEngine.
pub(crate) async fn do_drain_and_push(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let entries: Vec<OutboxEntryRow> = sqlx::query_as(
        "SELECT id, table_name, op, entity_id, payload_json FROM outbox ORDER BY id",
    )
    .fetch_all(local)
    .await
    .map_err(|e| e.to_string())?;

    let mut pushed = 0usize;
    for entry in entries {
        if entry.table_name != "categories" {
            continue;
        }
        let payload: serde_json::Value = serde_json::from_str(&entry.payload_json).map_err(|e| e.to_string())?;

        let result = sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES ($1::uuid, $2, $3, $4, $5::timestamptz)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&entry.entity_id)
        .bind(payload["name"].as_str().unwrap_or_default())
        .bind(payload["sortOrder"].as_i64().unwrap_or(0) as i32)
        .bind(payload["active"].as_bool().unwrap_or(true))
        .bind(payload["updatedAt"].as_str().unwrap_or_default())
        .execute(remote)
        .await;

        match result {
            Ok(_) => {
                sqlx::query("DELETE FROM outbox WHERE id = ?")
                    .bind(entry.id)
                    .execute(local)
                    .await
                    .map_err(|e| e.to_string())?;
                pushed += 1;
            }
            Err(e) => return Err(e.to_string()),
        }
    }

    Ok(pushed)
}

// Pulls categories changed since the local cursor and upserts them locally
// (last-write-wins by updated_at), then advances the cursor.
pub(crate) async fn do_pull_and_apply(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SYNC_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since = cursor.map(|(v,)| v).unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string());

    let rows = sqlx::query(
        "SELECT id::text, name, sort_order, active, updated_at::text FROM categories WHERE updated_at > $1::timestamptz ORDER BY updated_at",
    )
    .bind(&since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since.clone();
    for row in &rows {
        let id: String = row.try_get("id").map_err(|e| e.to_string())?;
        let name: String = row.try_get("name").map_err(|e| e.to_string())?;
        let sort_order: i32 = row.try_get("sort_order").map_err(|e| e.to_string())?;
        let active: bool = row.try_get("active").map_err(|e| e.to_string())?;
        let updated_at: String = row.try_get("updated_at").map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at
             WHERE excluded.updated_at > categories.updated_at",
        )
        .bind(&id)
        .bind(&name)
        .bind(sort_order as i64)
        .bind(active)
        .bind(&updated_at)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
        latest = updated_at;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SYNC_CURSOR_KEY)
        .bind(&latest)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[tauri::command]
pub async fn drain_and_push(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<usize, String> {
    do_drain_and_push(local.inner(), remote.inner()).await
}

#[tauri::command]
pub async fn pull_and_apply(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<usize, String> {
    do_pull_and_apply(local.inner(), remote.inner()).await
}

#[cfg(test)]
mod sync_tests {
    use super::*;
    use crate::commands::categories::do_create_category;
    use crate::db::test_helpers::setup_test_db;
    use sqlx::postgres::PgPoolOptions;
    use std::sync::OnceLock;
    use tokio::sync::Mutex as AsyncMutex;

    // Both tests below read/write the WHOLE remote `categories` table (a
    // full-table pull is the point of do_pull_and_apply), against the same
    // shared dev Postgres database used by db.rs/auth.rs's Postgres tests.
    // Cargo runs tests in parallel by default, so without this lock the two
    // tests race: one test's row can appear in the other's full-table pull
    // before its own cleanup runs. This mutex serializes just these two
    // tests; it does not change do_pull_and_apply's real (correct) semantics.
    fn categories_test_lock() -> &'static AsyncMutex<()> {
        static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| AsyncMutex::new(()))
    }

    async fn test_remote_pool() -> PgPool {
        let _ = dotenvy::dotenv();
        let database_url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres:root@localhost:5432/novapos".to_string());
        PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
    }

    async fn cleanup_categories(pool: &PgPool) {
        sqlx::query("DELETE FROM categories").execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn drain_and_push_sends_a_pending_category_to_postgres_and_clears_the_outbox() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;
        do_create_category(&local, "Beverages".to_string(), 1).await.unwrap();

        let pushed = do_drain_and_push(&local, &remote).await.unwrap();

        assert_eq!(pushed, 1);
        let (remaining,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
        assert_eq!(remaining, 0);
        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM categories WHERE name = 'Beverages'")
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1);
        cleanup_categories(&remote).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_category_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;
        sqlx::query("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3)")
            .bind("Snacks")
            .bind(3)
            .bind(true)
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert_eq!(applied, 1);
        let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE name = 'Snacks'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(name, "Snacks");
        cleanup_categories(&remote).await;
    }
}
