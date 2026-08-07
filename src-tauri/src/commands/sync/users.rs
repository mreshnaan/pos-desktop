use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const USERS_CURSOR_KEY: &str = "users_last_pulled_at";

#[derive(Debug, sqlx::FromRow)]
struct UserPullRow {
    id: String,
    username: Option<String>,
    pin_hash: Option<String>,
    name: String,
    role: String,
    active: bool,
    updated_at: DateTime<Utc>,
}

// Unlike every other push_*_upsert in this codebase, username/pinHash are
// OPTIONAL in the payload: do_create_user's outbox entry includes both, but
// do_update_user's never does (this app has no rename-user/reset-PIN flow
// yet, so an update never touches either) -- COALESCE keeps the existing
// Postgres value when the key is absent, rather than requiring every
// updater to always know and resend both.
pub(super) async fn push_users_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let role = payload["role"].as_str().ok_or_else(|| "outbox payload missing role".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;
    let username = payload["username"].as_str();
    let pin_hash = payload["pinHash"].as_str();

    // Postgres validates NOT NULL on the row an INSERT would construct
    // BEFORE it ever checks for a conflict -- passing a bare NULL for
    // username/pin_hash in VALUES() fails that check even though the
    // ON CONFLICT branch below would have COALESCE'd it away. The
    // subqueries below fall back to the existing row's value up front so
    // the candidate row is never actually NULL for an update, while a
    // genuinely new row (no existing row to match) still surfaces the
    // real NOT NULL violation as before.
    sqlx::query(
        "INSERT INTO users (id, username, pin_hash, name, role, active, updated_at)
         VALUES (
           $1::uuid,
           COALESCE($2, (SELECT username FROM users WHERE id = $1::uuid)),
           COALESCE($3, (SELECT pin_hash FROM users WHERE id = $1::uuid)),
           $4, $5, $6, $7::timestamptz
         )
         ON CONFLICT (id) DO UPDATE SET
           username = COALESCE($2, users.username), pin_hash = COALESCE($3, users.pin_hash),
           name = excluded.name, role = excluded.role, active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id).bind(username).bind(pin_hash).bind(name).bind(role).bind(active).bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) async fn pull_users(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(USERS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_users: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<UserPullRow> = sqlx::query_as(
        "SELECT id::text, username, pin_hash, name, role, active, updated_at
         FROM users WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.updated_at > latest {
            latest = row.updated_at;
        }

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM users WHERE id = ?")
            .bind(&row.id)
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_users: local row {} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal",
                        row.id
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO users (id, username, pin_hash, name, role, active, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET username = excluded.username, pin_hash = excluded.pin_hash,
               name = excluded.name, role = excluded.role, active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.username)
        .bind(&row.pin_hash)
        .bind(&row.name)
        .bind(&row.role)
        .bind(row.active)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(USERS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
