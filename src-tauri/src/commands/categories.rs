use crate::commands::sync::enqueue_outbox_tx;
use crate::models::Category;
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;
use uuid::Uuid;

pub(crate) async fn do_list_categories(pool: &SqlitePool) -> Result<Vec<Category>, String> {
    sqlx::query_as::<_, Category>(
        "SELECT id, name, sort_order, active, updated_at FROM categories WHERE active = 1 ORDER BY sort_order",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_create_category(pool: &SqlitePool, name: String, sort_order: i64) -> Result<Category, String> {
    let category = Category {
        id: Uuid::new_v4().to_string(),
        name,
        sort_order,
        active: true,
        updated_at: chrono::Utc::now().to_rfc3339(),
    };

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES (?, ?, ?, ?, ?)")
        .bind(&category.id)
        .bind(&category.name)
        .bind(category.sort_order)
        .bind(category.active)
        .bind(&category.updated_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": category.id, "name": category.name, "sortOrder": category.sort_order,
        "active": category.active, "updatedAt": category.updated_at,
    });
    enqueue_outbox_tx(&mut tx, "categories", "upsert", &category.id, &payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(category)
}

pub(crate) async fn do_update_category(
    pool: &SqlitePool,
    id: String,
    name: String,
    sort_order: i64,
    active: bool,
) -> Result<Category, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();
    let category = Category { id: id.clone(), name, sort_order, active, updated_at: updated_at.clone() };

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE categories SET name = ?, sort_order = ?, active = ?, updated_at = ? WHERE id = ?")
        .bind(&category.name)
        .bind(category.sort_order)
        .bind(category.active)
        .bind(&updated_at)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": category.id, "name": category.name, "sortOrder": category.sort_order,
        "active": category.active, "updatedAt": category.updated_at,
    });
    enqueue_outbox_tx(&mut tx, "categories", "upsert", &id, &payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(category)
}

pub(crate) async fn do_deactivate_category(pool: &SqlitePool, id: String) -> Result<(), String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    // Read the current row's name/sort_order so the outbox payload we enqueue
    // is the FULL row, not a partial one -- do_drain_and_push treats every
    // categories payload as complete and upserts it as-is into the shared
    // Postgres row, so a partial payload here would silently wipe those
    // fields remotely (see final-review CRITICAL FIX 1).
    let (name, sort_order): (String, i64) = sqlx::query_as("SELECT name, sort_order FROM categories WHERE id = ?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    sqlx::query("UPDATE categories SET active = 0, updated_at = ? WHERE id = ?")
        .bind(&updated_at)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": name, "sortOrder": sort_order,
        "active": false, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "categories", "upsert", &id, &payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn list_categories(pool: State<'_, SqlitePool>) -> Result<Vec<Category>, String> {
    do_list_categories(pool.inner()).await
}

#[tauri::command]
pub async fn create_category(pool: State<'_, SqlitePool>, name: String, sort_order: i64) -> Result<Category, String> {
    do_create_category(pool.inner(), name, sort_order).await
}

#[tauri::command]
pub async fn update_category(
    pool: State<'_, SqlitePool>,
    id: String,
    name: String,
    sort_order: i64,
    active: bool,
) -> Result<Category, String> {
    do_update_category(pool.inner(), id, name, sort_order, active).await
}

#[tauri::command]
pub async fn deactivate_category(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_category(pool.inner(), id).await
}

#[cfg(test)]
#[path = "categories_test.rs"]
mod tests;
