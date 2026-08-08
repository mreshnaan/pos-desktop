use crate::commands::sync::enqueue_outbox_tx;
use crate::models::Category;
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;
use uuid::Uuid;

pub(crate) async fn do_list_categories(pool: &SqlitePool) -> Result<Vec<Category>, String> {
    sqlx::query_as::<_, Category>(
        "SELECT id, name, sort_order, active, updated_at, parent_id FROM categories WHERE active = 1 ORDER BY sort_order",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

// Caps nesting at one level: a parent must itself be top-level.
async fn validate_parent(pool: &SqlitePool, id: Option<&str>, parent_id: &str) -> Result<(), String> {
    if Some(parent_id) == id {
        return Err("A category cannot be its own parent".to_string());
    }
    let exists: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM categories WHERE id = ? AND active = 1 AND parent_id IS NULL")
            .bind(parent_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
    if exists.is_none() {
        return Err("Parent category not found or is not a top-level category".to_string());
    }
    Ok(())
}

// Matches the categories_name_unique_per_parent index exactly (COALESCE
// treats NULL parent_id as its own sibling group).
async fn validate_name_unique(pool: &SqlitePool, id: Option<&str>, name: &str, parent_id: Option<&str>) -> Result<(), String> {
    let clash: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM categories WHERE active = 1 AND LOWER(name) = LOWER(?) AND COALESCE(parent_id, '') = COALESCE(?, '') AND id != ?",
    )
    .bind(name)
    .bind(parent_id)
    .bind(id.unwrap_or(""))
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    if clash.is_some() {
        return Err(format!("A category named \"{name}\" already exists at this level"));
    }
    Ok(())
}

async fn validate_no_active_children(pool: &SqlitePool, id: &str) -> Result<(), String> {
    let children: Vec<(String,)> = sqlx::query_as("SELECT name FROM categories WHERE parent_id = ? AND active = 1")
        .bind(id)
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())?;
    if !children.is_empty() {
        let names = children.iter().map(|(n,)| n.as_str()).collect::<Vec<_>>().join(", ");
        return Err(format!("Remove or reassign its sub-categories first: {names}"));
    }
    Ok(())
}

pub(crate) async fn do_create_category(
    pool: &SqlitePool,
    name: String,
    sort_order: i64,
    parent_id: Option<String>,
) -> Result<Category, String> {
    if let Some(pid) = &parent_id {
        validate_parent(pool, None, pid).await?;
    }
    validate_name_unique(pool, None, &name, parent_id.as_deref()).await?;

    let category = Category {
        id: Uuid::new_v4().to_string(),
        name,
        sort_order,
        active: true,
        updated_at: chrono::Utc::now().to_rfc3339(),
        parent_id,
    };

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO categories (id, name, sort_order, active, updated_at, parent_id) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&category.id)
        .bind(&category.name)
        .bind(category.sort_order)
        .bind(category.active)
        .bind(&category.updated_at)
        .bind(&category.parent_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": category.id, "name": category.name, "sortOrder": category.sort_order,
        "active": category.active, "updatedAt": category.updated_at, "parentId": category.parent_id,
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
    parent_id: Option<String>,
) -> Result<Category, String> {
    if let Some(pid) = &parent_id {
        validate_parent(pool, Some(&id), pid).await?;
        validate_no_active_children(pool, &id).await?;
    }
    if !active {
        validate_no_active_children(pool, &id).await?;
    }
    validate_name_unique(pool, Some(&id), &name, parent_id.as_deref()).await?;

    let updated_at = chrono::Utc::now().to_rfc3339();
    let category = Category { id: id.clone(), name, sort_order, active, updated_at: updated_at.clone(), parent_id };

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE categories SET name = ?, sort_order = ?, active = ?, updated_at = ?, parent_id = ? WHERE id = ?")
        .bind(&category.name)
        .bind(category.sort_order)
        .bind(category.active)
        .bind(&updated_at)
        .bind(&category.parent_id)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": category.id, "name": category.name, "sortOrder": category.sort_order,
        "active": category.active, "updatedAt": category.updated_at, "parentId": category.parent_id,
    });
    enqueue_outbox_tx(&mut tx, "categories", "upsert", &id, &payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(category)
}

pub(crate) async fn do_deactivate_category(pool: &SqlitePool, id: String) -> Result<(), String> {
    validate_no_active_children(pool, &id).await?;

    let updated_at = chrono::Utc::now().to_rfc3339();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    let (name, sort_order, parent_id): (String, i64, Option<String>) =
        sqlx::query_as("SELECT name, sort_order, parent_id FROM categories WHERE id = ?")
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
        "active": false, "updatedAt": updated_at, "parentId": parent_id,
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
pub async fn create_category(
    pool: State<'_, SqlitePool>,
    name: String,
    sort_order: i64,
    parent_id: Option<String>,
) -> Result<Category, String> {
    do_create_category(pool.inner(), name, sort_order, parent_id).await
}

#[tauri::command]
pub async fn update_category(
    pool: State<'_, SqlitePool>,
    id: String,
    name: String,
    sort_order: i64,
    active: bool,
    parent_id: Option<String>,
) -> Result<Category, String> {
    do_update_category(pool.inner(), id, name, sort_order, active, parent_id).await
}

#[tauri::command]
pub async fn deactivate_category(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_category(pool.inner(), id).await
}

#[cfg(test)]
#[path = "categories_test.rs"]
mod tests;
