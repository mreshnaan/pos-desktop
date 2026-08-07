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
pub async fn claim_device_code(local: State<'_, SqlitePool>, remote: State<'_, crate::db::RemotePool>) -> Result<String, String> {
    let pool = remote.0.lock().unwrap().clone();
    match pool {
        Some(pool) => do_claim_device_code(local.inner(), &pool).await,
        None => {
            let cached: Option<(String,)> = sqlx::query_as("SELECT code FROM devices LIMIT 1")
                .fetch_optional(local.inner())
                .await
                .map_err(|e| e.to_string())?;
            match cached {
                Some((code,)) => Ok(code),
                None => Err("no cloud connection configured -- device codes require a one-time internet connection".to_string()),
            }
        }
    }
}

#[cfg(test)]
#[path = "devices_test.rs"]
mod tests;
