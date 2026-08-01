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
pub async fn list_users(pool: State<'_, SqlitePool>) -> Result<Vec<User>, String> {
    do_list_users(pool.inner()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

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
}
