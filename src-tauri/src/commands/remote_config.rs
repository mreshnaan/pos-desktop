use crate::auth::{require_admin, SessionState};
use crate::db::RemotePool;
use serde::Serialize;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConnectionStatus {
    pub configured: bool,
    pub connected: bool,
}

pub(crate) async fn do_save_remote_database_url(
    local: &SqlitePool,
    remote: &RemotePool,
    url: Option<&str>,
) -> Result<(), String> {
    let new_pool = match url {
        Some(u) => Some(
            crate::db::init_remote_pool(u)
                .await
                .map_err(|e| format!("could not connect: {e}"))?,
        ),
        None => None,
    };

    crate::db::do_save_remote_database_url_raw(local, url).await?;
    *remote.0.lock().unwrap() = new_pool;
    Ok(())
}

#[tauri::command]
pub async fn save_remote_database_url(
    local: State<'_, SqlitePool>,
    remote: State<'_, RemotePool>,
    session: State<'_, SessionState>,
    url: Option<String>,
) -> Result<(), String> {
    // First-run (Task 7) calls this before any session exists, when the
    // local users table is genuinely empty. A logged-out session (e.g. at
    // the idle login screen) must still require admin -- otherwise anyone
    // at that screen could repoint sync at a database of their choosing.
    if session.0.lock().unwrap().is_some() {
        require_admin(session.0.lock().unwrap().as_ref())?;
    } else if do_has_any_local_users(local.inner()).await? {
        return Err("not authenticated".to_string());
    }
    do_save_remote_database_url(local.inner(), remote.inner(), url.as_deref()).await
}

#[tauri::command]
pub async fn get_remote_connection_status(remote: State<'_, RemotePool>) -> Result<RemoteConnectionStatus, String> {
    let guard = remote.0.lock().unwrap();
    Ok(RemoteConnectionStatus { configured: guard.is_some(), connected: guard.is_some() })
}

// Deliberately NOT require_admin-gated -- Task 7's first-run screen calls
// this before any session/login exists at all, to decide whether to show
// the setup screen. It can only ever answer "is the local users table
// empty," never anything sensitive, so this is safe to leave open.
pub(crate) async fn do_has_any_local_users(local: &SqlitePool) -> Result<bool, String> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(local)
        .await
        .map_err(|e| e.to_string())?;
    Ok(count > 0)
}

#[tauri::command]
pub async fn has_any_local_users(local: State<'_, SqlitePool>) -> Result<bool, String> {
    do_has_any_local_users(local.inner()).await
}

#[cfg(test)]
#[path = "remote_config_test.rs"]
mod tests;
