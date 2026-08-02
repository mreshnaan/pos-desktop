use crate::auth::{require_admin, SessionState};
use crate::models::User;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
use tauri::State;

pub(crate) async fn do_list_users(pool: &SqlitePool) -> Result<Vec<User>, String> {
    sqlx::query_as("SELECT id, name, role, active FROM users ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_users(pool: State<'_, SqlitePool>, session: State<'_, SessionState>) -> Result<Vec<User>, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_list_users(pool.inner()).await
}

#[derive(Debug, sqlx::FromRow)]
struct UserRow {
    id: String,
    name: String,
    role: String,
    active: bool,
    updated_at: DateTime<Utc>,
}

async fn do_get_user_from_remote(remote: &PgPool, id: &str) -> Result<Option<UserRow>, String> {
    sqlx::query_as("SELECT id::text, name, role, active, updated_at FROM users WHERE id = $1::uuid")
        .bind(id)
        .fetch_optional(remote)
        .await
        .map_err(|e| e.to_string())
}

// Writes only the non-sensitive fields into the local mirror -- pin_hash
// and username never leave Postgres (see this plan's Global Constraints and the
// design spec's core decision). No transaction, no outbox entry: this is the
// one write path in this codebase with neither, by design, since there is no
// outbox entry for user writes at all.
async fn upsert_local_user_mirror(local: &SqlitePool, row: &UserRow) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO users (id, name, role, active, updated_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, role = excluded.role,
           active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(&row.id)
    .bind(&row.name)
    .bind(&row.role)
    .bind(row.active)
    .bind(row.updated_at.to_rfc3339())
    .execute(local)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) async fn do_create_user(
    remote: &PgPool,
    local: &SqlitePool,
    username: String,
    pin: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    let username = username.trim().to_lowercase();
    if username.is_empty() {
        return Err("username must not be empty".to_string());
    }
    if pin.len() != 4 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err("PIN must be 4 digits".to_string());
    }

    let pin_hash = crate::auth::hash_pin(&pin)?;

    let (id,): (String,) = sqlx::query_as(
        "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5) RETURNING id::text",
    )
    .bind(&username)
    .bind(&pin_hash)
    .bind(&name)
    .bind(&role)
    .bind(active)
    .fetch_one(remote)
    .await
    .map_err(|e| e.to_string())?;

    let row = do_get_user_from_remote(remote, &id)
        .await?
        .ok_or_else(|| "user vanished immediately after create".to_string())?;

    if let Err(e) = upsert_local_user_mirror(local, &row).await {
        eprintln!("do_create_user: local mirror write failed ({e}); pull_users will reconcile it on the next sync tick");
    }

    Ok(User { id: row.id, name: row.name, role: row.role, active: row.active })
}

pub(crate) async fn do_update_user(
    remote: &PgPool,
    local: &SqlitePool,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    do_get_user_from_remote(remote, &id)
        .await?
        .ok_or_else(|| format!("unknown user {id}"))?;

    sqlx::query("UPDATE users SET name = $1, role = $2, active = $3, updated_at = now() WHERE id = $4::uuid")
        .bind(&name)
        .bind(&role)
        .bind(active)
        .bind(&id)
        .execute(remote)
        .await
        .map_err(|e| e.to_string())?;

    let row = do_get_user_from_remote(remote, &id)
        .await?
        .ok_or_else(|| "user vanished immediately after update".to_string())?;

    if let Err(e) = upsert_local_user_mirror(local, &row).await {
        eprintln!("do_update_user: local mirror write failed ({e}); pull_users will reconcile it on the next sync tick");
    }

    Ok(User { id: row.id, name: row.name, role: row.role, active: row.active })
}

#[tauri::command]
pub async fn create_user(
    remote: State<'_, PgPool>,
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_create_user(remote.inner(), local.inner(), username, pin, name, role, active).await
}

#[tauri::command]
pub async fn update_user(
    remote: State<'_, PgPool>,
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_update_user(remote.inner(), local.inner(), id, name, role, active).await
}

#[cfg(test)]
#[path = "users_test.rs"]
mod tests;
