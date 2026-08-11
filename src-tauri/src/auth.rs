use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, SqlitePool};
use std::sync::Mutex;
use tauri::State;

const REMEMBERED_USER_KEY: &str = "remembered_user_id";
const ARGON2_MEMORY_COST_KIB: u32 = 65536;
const ARGON2_TIME_COST: u32 = 3;
const ARGON2_PARALLELISM: u32 = 1;

// Matches the cost parameters chosen for the superseded Express-based
// design (server/src/constants.ts's ARGON2_*), not the argon2 crate's own
// (weaker) RFC 9106 low-memory defaults.
fn argon2_instance() -> Argon2<'static> {
    let params = Params::new(ARGON2_MEMORY_COST_KIB, ARGON2_TIME_COST, ARGON2_PARALLELISM, None)
        .expect("valid argon2 params");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CurrentUser {
    pub id: String,
    pub name: String,
    pub role: String,
    pub active: bool,
}

pub struct SessionState(pub Mutex<Option<CurrentUser>>);

pub(crate) fn require_admin(session: Option<&CurrentUser>) -> Result<(), String> {
    match session {
        Some(u) if u.role == "admin" => Ok(()),
        Some(_) => Err("admin access required".to_string()),
        None => Err("not authenticated".to_string()),
    }
}

pub(crate) fn scope_cashier_filter(
    session: Option<&CurrentUser>,
    requested: Option<&str>,
) -> Result<Option<String>, String> {
    match session {
        None => Err("not authenticated".to_string()),
        Some(u) if u.role == "admin" => Ok(requested.map(|s| s.to_string())),
        Some(u) => match requested {
            Some(r) if r == u.id => Ok(Some(u.id.clone())),
            _ => Err("cashier_id does not match the authenticated session".to_string()),
        },
    }
}

pub fn hash_pin(pin: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    argon2_instance()
        .hash_password(pin.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

fn verify_pin(pin: &str, hash: &str) -> Result<bool, String> {
    let parsed = PasswordHash::new(hash).map_err(|e| e.to_string())?;
    Ok(argon2_instance().verify_password(pin.as_bytes(), &parsed).is_ok())
}

pub(crate) async fn do_login(
    local: &SqlitePool,
    remote: Option<&PgPool>,
    username: &str,
    pin: &str,
) -> Result<CurrentUser, String> {
    let username = username.trim();

    let local_row: Option<(String, String, String, bool, Option<String>)> = sqlx::query_as(
        "SELECT id, name, role, active, pin_hash FROM users WHERE lower(username) = lower(?)",
    )
    .bind(username)
    .fetch_optional(local)
    .await
    .map_err(|e| e.to_string())?;

    if let Some((id, name, role, active, Some(pin_hash))) = local_row {
        if !active || !verify_pin(pin, &pin_hash)? {
            return Err("Invalid username or PIN".to_string());
        }
        return Ok(CurrentUser { id, name, role, active });
    }

    let Some(remote) = remote else {
        return Err("This device hasn't synced that user yet -- connect to the internet once to set it up.".to_string());
    };

    let row: Option<(String, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id::text, username, pin_hash, name, role, active FROM users WHERE lower(username) = lower($1)",
    )
    .bind(username)
    .fetch_optional(remote)
    .await
    .map_err(|e| e.to_string())?;

    let Some((id, canonical_username, pin_hash, name, role, active)) = row else {
        return Err("Invalid username or PIN".to_string());
    };
    if !active || !verify_pin(pin, &pin_hash)? {
        return Err("Invalid username or PIN".to_string());
    }

    sqlx::query(
        "INSERT INTO users (id, username, name, role, active, pin_hash, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET username = excluded.username, name = excluded.name,
           role = excluded.role, active = excluded.active, pin_hash = excluded.pin_hash, updated_at = excluded.updated_at",
    )
    .bind(&id).bind(&canonical_username).bind(&name).bind(&role).bind(active).bind(&pin_hash)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(local)
    .await
    .map_err(|e| e.to_string())?;

    Ok(CurrentUser { id, name, role, active })
}

#[tauri::command]
pub async fn login(
    local: State<'_, SqlitePool>,
    remote: State<'_, crate::db::RemotePool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
) -> Result<CurrentUser, String> {
    let remote_pool = remote.0.lock().unwrap().clone();
    let user = do_login(local.inner(), remote_pool.as_ref(), &username, &pin).await?;
    *session.0.lock().unwrap() = Some(user.clone());
    Ok(user)
}

// Stores only a locally-remembered user id for restart convenience -- there
// is no API token to protect, since login is a direct Postgres/argon2 check,
// not a network auth event. See the design spec's Auth section.
//
// Originally OS-keyring-backed (Windows Credential Manager via the `keyring`
// crate). Switched to local SQLite's `sync_state` key-value table -- the
// keyring crate's Windows backend hardcodes CRED_PERSIST_ENTERPRISE for
// every write (src/windows.rs, not configurable via its public API), which
// only reliably persists on a domain-joined machine with roaming profiles.
// On a standalone machine, CredWriteW reports success but the credential
// isn't durably committed, so an immediate CredReadW (even later in the same
// process) silently returns "not found" -- confirmed with a minimal
// set_password-then-get_password round-trip in isolation, no Tauri/WebView
// involved. `sync_state` is already the app's general local key-value store
// (used elsewhere for sync cursors); reusing it here removes an entire class
// of OS-credential-store platform quirks and makes this finally testable.
pub(crate) async fn do_remember_user(local: &SqlitePool, user_id: &str) -> Result<(), String> {
    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(REMEMBERED_USER_KEY)
        .bind(user_id)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) async fn do_get_remembered_user(local: &SqlitePool) -> Result<Option<String>, String> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(REMEMBERED_USER_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    Ok(row.map(|(value,)| value))
}

pub(crate) async fn do_forget_remembered_user(local: &SqlitePool) -> Result<(), String> {
    sqlx::query("DELETE FROM sync_state WHERE key = ?")
        .bind(REMEMBERED_USER_KEY)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn remember_user(local: State<'_, SqlitePool>, user_id: String) -> Result<(), String> {
    do_remember_user(local.inner(), &user_id).await
}

#[tauri::command]
pub async fn get_remembered_user(local: State<'_, SqlitePool>) -> Result<Option<String>, String> {
    do_get_remembered_user(local.inner()).await
}

// The session set by login() lives for the lifetime of this running process
// (SessionState), independent of `remembered_user_id` in SQLite -- a webview
// reload (F5, right-click Reload) restarts the frontend but not this Rust
// process, so the session is still valid and should be handed straight back
// rather than forcing a fresh login.
pub(crate) fn do_get_current_session(session: &SessionState) -> Option<CurrentUser> {
    session.0.lock().unwrap().clone()
}

#[tauri::command]
pub async fn get_current_session(session: State<'_, SessionState>) -> Result<Option<CurrentUser>, String> {
    Ok(do_get_current_session(&session))
}

#[tauri::command]
pub async fn forget_user(session: State<'_, SessionState>, local: State<'_, SqlitePool>) -> Result<(), String> {
    *session.0.lock().unwrap() = None;
    do_forget_remembered_user(local.inner()).await
}

#[cfg(test)]
#[path = "auth_test.rs"]
mod tests;
