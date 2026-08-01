use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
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

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    argon2_instance()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

fn verify_password(password: &str, hash: &str) -> Result<bool, String> {
    let parsed = PasswordHash::new(hash).map_err(|e| e.to_string())?;
    Ok(argon2_instance().verify_password(password.as_bytes(), &parsed).is_ok())
}

pub(crate) async fn do_login(pool: &PgPool, email: &str, password: &str) -> Result<CurrentUser, String> {
    let row: Option<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id::text, password_hash, name, role, active FROM users WHERE lower(email) = lower($1)",
    )
    .bind(email)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;

    let Some((id, password_hash, name, role, active)) = row else {
        return Err("Invalid email or password".to_string());
    };
    if !active {
        return Err("Invalid email or password".to_string());
    }
    if !verify_password(password, &password_hash)? {
        return Err("Invalid email or password".to_string());
    }

    Ok(CurrentUser { id, name, role, active })
}

#[tauri::command]
pub async fn login(pool: State<'_, PgPool>, email: String, password: String) -> Result<CurrentUser, String> {
    do_login(pool.inner(), &email, &password).await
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
pub fn forget_user() -> Result<(), String> {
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
    fn hash_password_produces_a_hash_that_verify_password_accepts() {
        let hash = hash_password("correct horse battery staple").unwrap();
        assert!(verify_password("correct horse battery staple", &hash).unwrap());
    }

    #[test]
    fn verify_password_rejects_the_wrong_password() {
        let hash = hash_password("the-real-password").unwrap();
        assert!(!verify_password("wrong-password", &hash).unwrap());
    }

    #[tokio::test]
    async fn do_login_succeeds_for_a_correct_active_user() {
        let pool = test_pool().await;
        cleanup_users(&pool).await;
        let hash = hash_password("s3cret-pass").unwrap();
        sqlx::query(
            "INSERT INTO users (email, password_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind("admin@example.com")
        .bind(&hash)
        .bind("Admin")
        .bind("admin")
        .bind(true)
        .execute(&pool)
        .await
        .unwrap();

        let user = do_login(&pool, "admin@example.com", "s3cret-pass").await.unwrap();

        assert_eq!(user.name, "Admin");
        assert_eq!(user.role, "admin");
        cleanup_users(&pool).await;
    }

    #[tokio::test]
    async fn do_login_rejects_a_deactivated_user_even_with_the_correct_password() {
        let pool = test_pool().await;
        cleanup_users(&pool).await;
        let hash = hash_password("correct-password").unwrap();
        sqlx::query(
            "INSERT INTO users (email, password_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind("inactive@example.com")
        .bind(&hash)
        .bind("Inactive")
        .bind("cashier")
        .bind(false)
        .execute(&pool)
        .await
        .unwrap();

        let result = do_login(&pool, "inactive@example.com", "correct-password").await;

        assert!(result.is_err());
        cleanup_users(&pool).await;
    }

    #[tokio::test]
    async fn do_login_rejects_an_unknown_email() {
        let pool = test_pool().await;
        cleanup_users(&pool).await;

        let result = do_login(&pool, "nobody@example.com", "anything").await;

        assert!(result.is_err());
    }
}
