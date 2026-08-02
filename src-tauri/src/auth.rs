use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Mutex;
use tauri::State;

const KEYRING_SERVICE: &str = "novapos-desktop";
const KEYRING_REMEMBERED_USER_KEY: &str = "remembered_user_id";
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

pub(crate) async fn do_login(pool: &PgPool, username: &str, pin: &str) -> Result<CurrentUser, String> {
    let username = username.trim();
    let row: Option<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id::text, pin_hash, name, role, active FROM users WHERE lower(username) = lower($1)",
    )
    .bind(username)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;

    let Some((id, pin_hash, name, role, active)) = row else {
        return Err("Invalid username or PIN".to_string());
    };
    if !active {
        return Err("Invalid username or PIN".to_string());
    }
    if !verify_pin(pin, &pin_hash)? {
        return Err("Invalid username or PIN".to_string());
    }

    Ok(CurrentUser { id, name, role, active })
}

#[tauri::command]
pub async fn login(
    pool: State<'_, PgPool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
) -> Result<CurrentUser, String> {
    let user = do_login(pool.inner(), &username, &pin).await?;
    *session.0.lock().unwrap() = Some(user.clone());
    Ok(user)
}

fn keyring_entry() -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, KEYRING_REMEMBERED_USER_KEY).map_err(|e| e.to_string())
}

// Stores only a locally-remembered user id for restart convenience -- there
// is no API token to protect, since login is a direct Postgres/argon2 check,
// not a network auth event. See the design spec's Auth section.
#[tauri::command]
pub fn remember_user(user_id: String) -> Result<(), String> {
    keyring_entry()?.set_password(&user_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_remembered_user() -> Result<Option<String>, String> {
    match keyring_entry()?.get_password() {
        Ok(id) => Ok(Some(id)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub fn forget_user(session: State<'_, SessionState>) -> Result<(), String> {
    *session.0.lock().unwrap() = None;
    match keyring_entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    async fn test_pool() -> PgPool {
        let _ = dotenvy::dotenv();
        let database_url = std::env::var("DATABASE_URL").expect(
            "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
        );
        PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
    }

    async fn cleanup_users(pool: &PgPool) {
        sqlx::query("DELETE FROM users").execute(pool).await.unwrap();
    }

    #[test]
    fn hash_pin_produces_a_hash_that_verify_pin_accepts() {
        let hash = hash_pin("4821").unwrap();
        assert!(verify_pin("4821", &hash).unwrap());
    }

    #[test]
    fn verify_pin_rejects_the_wrong_pin() {
        let hash = hash_pin("4821").unwrap();
        assert!(!verify_pin("9999", &hash).unwrap());
    }

    #[tokio::test]
    async fn do_login_succeeds_for_a_correct_active_user() {
        let pool = test_pool().await;
        cleanup_users(&pool).await;
        let hash = hash_pin("4821").unwrap();
        sqlx::query(
            "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind("admin")
        .bind(&hash)
        .bind("Admin")
        .bind("admin")
        .bind(true)
        .execute(&pool)
        .await
        .unwrap();

        let user = do_login(&pool, "admin", "4821").await.unwrap();

        assert_eq!(user.name, "Admin");
        assert_eq!(user.role, "admin");
        cleanup_users(&pool).await;
    }

    #[tokio::test]
    async fn do_login_rejects_a_deactivated_user_even_with_the_correct_pin() {
        let pool = test_pool().await;
        cleanup_users(&pool).await;
        let hash = hash_pin("7734").unwrap();
        sqlx::query(
            "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind("inactive")
        .bind(&hash)
        .bind("Inactive")
        .bind("cashier")
        .bind(false)
        .execute(&pool)
        .await
        .unwrap();

        let result = do_login(&pool, "inactive", "7734").await;

        assert!(result.is_err());
        cleanup_users(&pool).await;
    }

    #[tokio::test]
    async fn do_login_rejects_an_unknown_username() {
        let pool = test_pool().await;
        cleanup_users(&pool).await;

        let result = do_login(&pool, "nobody", "0000").await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn do_login_succeeds_when_username_has_leading_or_trailing_whitespace() {
        let pool = test_pool().await;
        cleanup_users(&pool).await;
        let hash = hash_pin("1234").unwrap();
        sqlx::query(
            "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind("admin")
        .bind(&hash)
        .bind("Admin")
        .bind("admin")
        .bind(true)
        .execute(&pool)
        .await
        .unwrap();

        let user = do_login(&pool, "  admin  ", "1234").await.unwrap();

        assert_eq!(user.name, "Admin");
        assert_eq!(user.role, "admin");
        cleanup_users(&pool).await;
    }

    fn admin() -> CurrentUser {
        CurrentUser { id: "admin-1".to_string(), name: "Admin".to_string(), role: "admin".to_string(), active: true }
    }

    fn cashier() -> CurrentUser {
        CurrentUser { id: "cashier-1".to_string(), name: "Cashier".to_string(), role: "cashier".to_string(), active: true }
    }

    #[test]
    fn require_admin_rejects_no_session() {
        assert!(require_admin(None).is_err());
    }

    #[test]
    fn require_admin_rejects_a_cashier_session() {
        let u = cashier();
        assert!(require_admin(Some(&u)).is_err());
    }

    #[test]
    fn require_admin_accepts_an_admin_session() {
        let u = admin();
        assert!(require_admin(Some(&u)).is_ok());
    }

    #[test]
    fn scope_cashier_filter_rejects_no_session() {
        assert!(scope_cashier_filter(None, Some("cashier-1")).is_err());
    }

    #[test]
    fn scope_cashier_filter_lets_an_admin_session_pass_any_requested_value_through() {
        let u = admin();
        assert_eq!(scope_cashier_filter(Some(&u), Some("someone-else")).unwrap(), Some("someone-else".to_string()));
        assert_eq!(scope_cashier_filter(Some(&u), None).unwrap(), None);
    }

    #[test]
    fn scope_cashier_filter_accepts_a_cashier_session_requesting_its_own_id() {
        let u = cashier();
        assert_eq!(scope_cashier_filter(Some(&u), Some("cashier-1")).unwrap(), Some("cashier-1".to_string()));
    }

    #[test]
    fn scope_cashier_filter_rejects_a_cashier_session_requesting_a_different_id() {
        let u = cashier();
        assert!(scope_cashier_filter(Some(&u), Some("someone-else")).is_err());
    }

    #[test]
    fn scope_cashier_filter_rejects_a_cashier_session_requesting_no_id() {
        let u = cashier();
        assert!(scope_cashier_filter(Some(&u), None).is_err());
    }
}
