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
pub async fn list_users(pool: State<'_, SqlitePool>) -> Result<Vec<User>, String> {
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

// Writes only the non-sensitive fields into the local mirror -- password_hash
// and email never leave Postgres (see this plan's Global Constraints and the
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
    email: String,
    password: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    let email = email.trim().to_lowercase();
    if password.len() < 6 {
        return Err("password must be at least 6 characters".to_string());
    }

    let password_hash = crate::auth::hash_password(&password)?;

    let (id,): (String,) = sqlx::query_as(
        "INSERT INTO users (email, password_hash, name, role, active) VALUES ($1, $2, $3, $4, $5) RETURNING id::text",
    )
    .bind(&email)
    .bind(&password_hash)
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
    email: String,
    password: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    do_create_user(remote.inner(), local.inner(), email, password, name, role, active).await
}

#[tauri::command]
pub async fn update_user(
    remote: State<'_, PgPool>,
    local: State<'_, SqlitePool>,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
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

    async fn cleanup_test_user(pool: &PgPool, email: &str) {
        sqlx::query("DELETE FROM users WHERE email = $1").bind(email).execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn create_user_is_retrievable_via_postgres_and_immediately_visible_via_local_list_users() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let email = "create-user-visibility-test@example.com";
        cleanup_test_user(&remote, email).await;

        let created = do_create_user(
            &remote,
            &local,
            email.to_string(),
            "correct-horse-battery".to_string(),
            "Test Admin".to_string(),
            "admin".to_string(),
            true,
        )
        .await
        .unwrap();

        assert_eq!(created.name, "Test Admin");
        assert_eq!(created.role, "admin");
        assert!(created.active);

        let (remote_name,): (String,) = sqlx::query_as("SELECT name FROM users WHERE email = $1")
            .bind(email)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_name, "Test Admin");

        let local_users = do_list_users(&local).await.unwrap();
        assert!(local_users.iter().any(|u| u.id == created.id && u.name == "Test Admin"));

        cleanup_test_user(&remote, email).await;
    }

    #[tokio::test]
    async fn create_user_rejects_a_duplicate_email_without_corrupting_either_store() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let email = "create-user-duplicate-test@example.com";
        cleanup_test_user(&remote, email).await;

        do_create_user(
            &remote,
            &local,
            email.to_string(),
            "first-password".to_string(),
            "First".to_string(),
            "cashier".to_string(),
            true,
        )
        .await
        .unwrap();

        let result = do_create_user(
            &remote,
            &local,
            email.to_string(),
            "second-password".to_string(),
            "Second".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;
        assert!(result.is_err());

        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE email = $1")
            .bind(email)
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

        cleanup_test_user(&remote, email).await;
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
        let email = "update-user-test@example.com";
        cleanup_test_user(&remote, email).await;

        let created = do_create_user(
            &remote,
            &local,
            email.to_string(),
            "a-password".to_string(),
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

        cleanup_test_user(&remote, email).await;
    }

    #[tokio::test]
    async fn create_user_rejects_a_password_shorter_than_six_characters() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let email = "create-user-short-password-test@example.com";
        cleanup_test_user(&remote, email).await;

        let result = do_create_user(
            &remote,
            &local,
            email.to_string(),
            "abc12".to_string(),
            "Too Short".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;

        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "password must be at least 6 characters");

        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE email = $1")
            .bind(email)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 0, "no Postgres row should be created for a rejected password");

        let local_users = do_list_users(&local).await.unwrap();
        assert!(
            local_users.iter().all(|u| u.name != "Too Short"),
            "no local mirror row should be created for a rejected password"
        );

        cleanup_test_user(&remote, email).await;
    }

    #[tokio::test]
    async fn create_user_normalizes_email_to_lowercase_and_enforces_case_insensitive_uniqueness() {
        let remote = test_remote_pool().await;
        let local = setup_test_db().await;
        let mixed_case_email = "Case-Test@Example.com";
        let lowercase_email = "case-test@example.com";
        cleanup_test_user(&remote, lowercase_email).await;

        let created = do_create_user(
            &remote,
            &local,
            mixed_case_email.to_string(),
            "a-password".to_string(),
            "Case Test".to_string(),
            "cashier".to_string(),
            true,
        )
        .await
        .unwrap();

        let (remote_email,): (String,) = sqlx::query_as("SELECT email FROM users WHERE id = $1::uuid")
            .bind(&created.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_email, lowercase_email, "the stored email must be lowercased");

        let duplicate_result = do_create_user(
            &remote,
            &local,
            "case-test@EXAMPLE.com".to_string(),
            "another-password".to_string(),
            "Case Test Duplicate".to_string(),
            "cashier".to_string(),
            true,
        )
        .await;

        assert!(
            duplicate_result.is_err(),
            "a different-case version of an existing email must be rejected as a duplicate"
        );

        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE lower(email) = lower($1)")
            .bind(lowercase_email)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1, "only one row should exist across all case variants of the email");

        cleanup_test_user(&remote, lowercase_email).await;
    }
}
