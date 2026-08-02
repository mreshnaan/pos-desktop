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
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    async fn list_users_returns_all_rows_including_inactive_ones() {
        let pool = setup_test_db().await;
        sqlx::query(
            "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u1', 'Alice', 'admin', 1, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u2', 'Bob', 'cashier', 0, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let users = do_list_users(&pool).await.unwrap();

        assert_eq!(users.len(), 2);
        assert!(users.iter().any(|u| u.name == "Alice" && u.role == "admin" && u.active));
        assert!(users.iter().any(|u| u.name == "Bob" && u.role == "cashier" && !u.active));
    }

    #[tokio::test]
    async fn list_users_returns_an_empty_vec_for_an_empty_table() {
        let pool = setup_test_db().await;

        let users = do_list_users(&pool).await.unwrap();

        assert!(users.is_empty());
    }

    async fn test_remote_pool() -> PgPool {
        let _ = dotenvy::dotenv();
        let database_url = std::env::var("DATABASE_URL").expect(
            "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
        );
        PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
    }

    async fn cleanup_test_user(pool: &PgPool, username: &str) {
        sqlx::query("DELETE FROM users WHERE username = $1").bind(username).execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn create_user_is_retrievable_via_postgres_and_immediately_visible_via_local_list_users() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let username = "create-user-visibility-test";
        cleanup_test_user(&remote, username).await;

        let created = do_create_user(
            &remote,
            &local,
            username.to_string(),
            "4821".to_string(),
            "Test Admin".to_string(),
            "admin".to_string(),
            true,
        )
        .await
        .unwrap();

        assert_eq!(created.name, "Test Admin");
        assert_eq!(created.role, "admin");
        assert!(created.active);

        let (remote_name,): (String,) = sqlx::query_as("SELECT name FROM users WHERE username = $1")
            .bind(username)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_name, "Test Admin");

        let local_users = do_list_users(&local).await.unwrap();
        assert!(local_users.iter().any(|u| u.id == created.id && u.name == "Test Admin"));

        cleanup_test_user(&remote, username).await;
    }

    #[tokio::test]
    async fn create_user_rejects_a_duplicate_username_without_corrupting_either_store() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let username = "create-user-duplicate-test";
        cleanup_test_user(&remote, username).await;

        do_create_user(
            &remote,
            &local,
            username.to_string(),
            "1111".to_string(),
            "First".to_string(),
            "cashier".to_string(),
            true,
        )
        .await
        .unwrap();

        let result = do_create_user(
            &remote,
            &local,
            username.to_string(),
            "2222".to_string(),
            "Second".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;
        assert!(result.is_err());

        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username = $1")
            .bind(username)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1, "the duplicate attempt must not create a second Postgres row");

        let local_users = do_list_users(&local).await.unwrap();
        assert_eq!(
            local_users.iter().filter(|u| u.name == "First" || u.name == "Second").count(),
            1,
            "the duplicate attempt must not write a stray local mirror row"
        );

        cleanup_test_user(&remote, username).await;
    }

    #[tokio::test]
    async fn update_user_rejects_an_unknown_id() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;

        let result = do_update_user(
            &remote,
            &local,
            uuid::Uuid::new_v4().to_string(),
            "Ghost".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn update_user_changes_role_and_active_in_both_postgres_and_local_mirror() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let username = "update-user-test";
        cleanup_test_user(&remote, username).await;

        let created = do_create_user(
            &remote,
            &local,
            username.to_string(),
            "3333".to_string(),
            "Original Name".to_string(),
            "cashier".to_string(),
            true,
        )
        .await
        .unwrap();

        let updated = do_update_user(&remote, &local, created.id.clone(), "Renamed".to_string(), "admin".to_string(), false)
            .await
            .unwrap();

        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.role, "admin");
        assert!(!updated.active);

        let (remote_role, remote_active): (String, bool) =
            sqlx::query_as("SELECT role, active FROM users WHERE id = $1::uuid")
                .bind(&created.id)
                .fetch_one(&remote)
                .await
                .unwrap();
        assert_eq!(remote_role, "admin");
        assert!(!remote_active);

        let local_users = do_list_users(&local).await.unwrap();
        let local_row = local_users.iter().find(|u| u.id == created.id).unwrap();
        assert_eq!(local_row.role, "admin");
        assert!(!local_row.active);

        cleanup_test_user(&remote, username).await;
    }

    #[tokio::test]
    async fn create_user_rejects_a_pin_that_isnt_4_digits() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let username = "create-user-bad-pin-test";
        cleanup_test_user(&remote, username).await;

        let too_short = do_create_user(
            &remote,
            &local,
            username.to_string(),
            "12".to_string(),
            "Too Short".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;
        assert!(too_short.is_err());
        assert_eq!(too_short.unwrap_err(), "PIN must be 4 digits");

        let non_numeric = do_create_user(
            &remote,
            &local,
            username.to_string(),
            "12ab".to_string(),
            "Not Numeric".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;
        assert!(non_numeric.is_err());
        assert_eq!(non_numeric.unwrap_err(), "PIN must be 4 digits");

        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username = $1")
            .bind(username)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 0, "no Postgres row should be created for a rejected PIN");

        let local_users = do_list_users(&local).await.unwrap();
        assert!(
            local_users.iter().all(|u| u.name != "Too Short" && u.name != "Not Numeric"),
            "no local mirror row should be created for a rejected PIN"
        );

        cleanup_test_user(&remote, username).await;
    }

    #[tokio::test]
    async fn create_user_normalizes_username_to_lowercase_and_enforces_case_insensitive_uniqueness() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let mixed_case_username = "Case-Test";
        let lowercase_username = "case-test";
        cleanup_test_user(&remote, lowercase_username).await;

        let created = do_create_user(
            &remote,
            &local,
            mixed_case_username.to_string(),
            "4444".to_string(),
            "Case Test".to_string(),
            "cashier".to_string(),
            true,
        )
        .await
        .unwrap();

        let (remote_username,): (String,) = sqlx::query_as("SELECT username FROM users WHERE id = $1::uuid")
            .bind(&created.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_username, lowercase_username, "the stored username must be lowercased");

        let duplicate_result = do_create_user(
            &remote,
            &local,
            "CASE-TEST".to_string(),
            "5555".to_string(),
            "Case Test Duplicate".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;

        assert!(
            duplicate_result.is_err(),
            "a different-case version of an existing username must be rejected as a duplicate"
        );

        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE lower(username) = lower($1)")
            .bind(lowercase_username)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1, "only one row should exist across all case variants of the username");

        cleanup_test_user(&remote, lowercase_username).await;
    }

    #[tokio::test]
    async fn create_user_rejects_an_empty_or_whitespace_only_username() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;

        let empty_result = do_create_user(
            &remote,
            &local,
            "".to_string(),
            "1234".to_string(),
            "Empty".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;
        assert!(empty_result.is_err());
        assert_eq!(empty_result.unwrap_err(), "username must not be empty");

        let whitespace_result = do_create_user(
            &remote,
            &local,
            "   ".to_string(),
            "5678".to_string(),
            "Whitespace".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;
        assert!(whitespace_result.is_err());
        assert_eq!(whitespace_result.unwrap_err(), "username must not be empty");

        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username = ''")
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 0, "no Postgres row should be created for an empty username");

        let local_users = do_list_users(&local).await.unwrap();
        assert!(
            local_users.iter().all(|u| u.name != "Empty" && u.name != "Whitespace"),
            "no local mirror row should be created for an empty username"
        );
    }
}
