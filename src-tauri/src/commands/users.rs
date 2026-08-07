use crate::auth::{require_admin, SessionState};
use crate::commands::sync::enqueue_outbox_tx;
use crate::models::User;
use sqlx::SqlitePool;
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

pub(crate) async fn do_create_user(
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
    let existing: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
        .bind(&username)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    if existing.is_some() {
        return Err(format!("a user with username {username:?} already exists"));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let pin_hash = crate::auth::hash_pin(&pin)?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = local.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO users (id, username, name, role, active, pin_hash, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id).bind(&username).bind(&name).bind(&role).bind(active).bind(&pin_hash).bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = serde_json::json!({
        "username": username, "name": name, "role": role, "active": active,
        "pinHash": pin_hash, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "users", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    Ok(User { id, name, role, active })
}

pub(crate) async fn do_update_user(
    local: &SqlitePool,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    let existing: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE id = ?")
        .bind(&id)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    existing.ok_or_else(|| format!("unknown user {id}"))?;

    let updated_at = chrono::Utc::now().to_rfc3339();
    let mut tx = local.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE users SET name = ?, role = ?, active = ?, updated_at = ? WHERE id = ?")
        .bind(&name).bind(&role).bind(active).bind(&updated_at).bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    // No username/pinHash in this payload -- an update never changes either
    // (this app has no "rename user"/"reset PIN" UI yet), so push_users_upsert
    // (Task 4) must treat a payload missing these keys as "leave them
    // unchanged on the Postgres row," not as an error.
    let payload = serde_json::json!({ "name": name, "role": role, "active": active, "updatedAt": updated_at });
    enqueue_outbox_tx(&mut tx, "users", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    Ok(User { id, name, role, active })
}

#[tauri::command]
pub async fn create_user(
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    // First-run bootstrap (Task 7) calls this before any session exists,
    // when the local users table is genuinely empty. A logged-out session
    // (e.g. at the idle login screen) must still require admin -- otherwise
    // anyone at that screen could mint themselves an account.
    if session.0.lock().unwrap().is_some() {
        require_admin(session.0.lock().unwrap().as_ref())?;
    } else if crate::commands::remote_config::do_has_any_local_users(local.inner()).await? {
        return Err("not authenticated".to_string());
    }
    do_create_user(local.inner(), username, pin, name, role, active).await
}

#[tauri::command]
pub async fn update_user(
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_update_user(local.inner(), id, name, role, active).await
}

#[cfg(test)]
#[path = "users_test.rs"]
mod tests;
