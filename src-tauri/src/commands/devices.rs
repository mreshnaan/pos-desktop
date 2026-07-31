use sqlx::{PgPool, SqlitePool};
use tauri::State;

const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

// Claims the first unclaimed single-letter code in Postgres (the shared,
// authoritative source of truth -- two devices racing this at the same
// instant must never claim the same letter), then caches it in the LOCAL
// devices table too, purely so a later run of this same function on an
// already-claimed device is a cheap local read instead of a network round
// trip. Mirrors the real (Firestore-backed) devicesRepo.getDeviceCode()'s
// intent exactly (claim once, cache after) -- see src/data/repositories/devices.ts.
pub(crate) async fn do_claim_device_code(local: &SqlitePool, remote: &PgPool) -> Result<String, String> {
    if let Some((code,)) = sqlx::query_as::<_, (String,)>("SELECT code FROM devices LIMIT 1")
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?
    {
        return Ok(code);
    }

    for letter in LETTERS.chars() {
        let code = letter.to_string();
        let result = sqlx::query("INSERT INTO devices (code) VALUES ($1) ON CONFLICT (code) DO NOTHING")
            .bind(&code)
            .execute(remote)
            .await
            .map_err(|e| e.to_string())?;
        if result.rows_affected() == 1 {
            sqlx::query("INSERT INTO devices (code, claimed_at) VALUES (?, ?)")
                .bind(&code)
                .bind(chrono::Utc::now().to_rfc3339())
                .execute(local)
                .await
                .map_err(|e| e.to_string())?;
            return Ok(code);
        }
    }
    Err("no unclaimed device codes remain (A-Z exhausted)".to_string())
}

#[tauri::command]
pub async fn claim_device_code(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<String, String> {
    do_claim_device_code(local.inner(), remote.inner()).await
}

#[cfg(test)]
mod tests {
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
}
