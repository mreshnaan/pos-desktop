use crate::commands::sync::enqueue_outbox_tx;
use crate::models::Supplier;
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct PageCursor {
    sort_value: String,
    id: String,
}

fn encode_cursor(sort_value: impl ToString, id: &str) -> String {
    serde_json::to_string(&PageCursor { sort_value: sort_value.to_string(), id: id.to_string() })
        .expect("PageCursor always serializes")
}

fn decode_cursor(after: &str) -> Result<PageCursor, String> {
    serde_json::from_str(after).map_err(|e| format!("invalid pagination cursor: {e}"))
}

const SUPPLIER_COLUMNS: &str = "id, name, phone, address, active, updated_at";

pub(crate) async fn do_list_suppliers(
    pool: &SqlitePool,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Supplier>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let sql = format!(
        "SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE active = 1{cursor_clause} \
         ORDER BY name COLLATE NOCASE, id LIMIT ?",
        cursor_clause = if after.is_some() { " AND (name COLLATE NOCASE, id) > (? COLLATE NOCASE, ?)" } else { "" },
    );
    let mut query = sqlx::query_as::<_, Supplier>(&sql);
    if let Some(a) = &after {
        let cursor = decode_cursor(a)?;
        query = query.bind(cursor.sort_value).bind(cursor.id);
    }
    let mut rows = query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let has_more = (rows.len() as i64) > page_size;
    rows.truncate(page_size as usize);
    let next_cursor = if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.name, &last.id)) };

    Ok((rows, next_cursor))
}

pub(crate) async fn do_search_suppliers_by_name(pool: &SqlitePool, prefix: String, max: i64) -> Result<Vec<Supplier>, String> {
    let like_pattern = format!("{prefix}%");
    sqlx::query_as(&format!(
        "SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE active = 1 AND name LIKE ? COLLATE NOCASE ORDER BY name COLLATE NOCASE LIMIT ?"
    ))
    .bind(like_pattern)
    .bind(max)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_get_supplier(pool: &SqlitePool, id: String) -> Result<Option<Supplier>, String> {
    sqlx::query_as(&format!("SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_suppliers(pool: State<'_, SqlitePool>, after: Option<String>, page_size: i64) -> Result<(Vec<Supplier>, Option<String>), String> {
    do_list_suppliers(pool.inner(), after, page_size).await
}

#[tauri::command]
pub async fn search_suppliers_by_name(pool: State<'_, SqlitePool>, prefix: String, max: i64) -> Result<Vec<Supplier>, String> {
    do_search_suppliers_by_name(pool.inner(), prefix, max).await
}

#[tauri::command]
pub async fn get_supplier(pool: State<'_, SqlitePool>, id: String) -> Result<Option<Supplier>, String> {
    do_get_supplier(pool.inner(), id).await
}

pub(crate) async fn do_create_supplier(
    pool: &SqlitePool,
    name: String,
    phone: Option<String>,
    address: Option<String>,
) -> Result<Supplier, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO suppliers (id, name, phone, address, active, updated_at) VALUES (?, ?, ?, ?, 1, ?)")
        .bind(&id).bind(&name).bind(&phone).bind(&address).bind(&updated_at)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let payload = json!({ "id": id, "name": name, "phone": phone, "address": address, "active": true, "updatedAt": updated_at });
    enqueue_outbox_tx(&mut tx, "suppliers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_supplier(pool, id).await?.ok_or_else(|| "supplier vanished immediately after insert".to_string())
}

pub(crate) async fn do_update_supplier(
    pool: &SqlitePool,
    id: String,
    name: String,
    phone: Option<String>,
    address: Option<String>,
    active: bool,
) -> Result<Supplier, String> {
    do_get_supplier(pool, id.clone()).await?.ok_or_else(|| format!("unknown supplier {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE suppliers SET name = ?, phone = ?, address = ?, active = ?, updated_at = ? WHERE id = ?")
        .bind(&name).bind(&phone).bind(&address).bind(active).bind(&updated_at).bind(&id)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let payload = json!({ "id": id, "name": name, "phone": phone, "address": address, "active": active, "updatedAt": updated_at });
    enqueue_outbox_tx(&mut tx, "suppliers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_supplier(pool, id).await?.ok_or_else(|| "supplier vanished immediately after update".to_string())
}

pub(crate) async fn do_deactivate_supplier(pool: &SqlitePool, id: String) -> Result<(), String> {
    let existing = do_get_supplier(pool, id.clone()).await?.ok_or_else(|| format!("unknown supplier {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE suppliers SET active = 0, updated_at = ? WHERE id = ?")
        .bind(&updated_at).bind(&id)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": existing.name, "phone": existing.phone, "address": existing.address,
        "active": false, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "suppliers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn create_supplier(pool: State<'_, SqlitePool>, name: String, phone: Option<String>, address: Option<String>) -> Result<Supplier, String> {
    do_create_supplier(pool.inner(), name, phone, address).await
}

#[tauri::command]
pub async fn update_supplier(pool: State<'_, SqlitePool>, id: String, name: String, phone: Option<String>, address: Option<String>, active: bool) -> Result<Supplier, String> {
    do_update_supplier(pool.inner(), id, name, phone, address, active).await
}

#[tauri::command]
pub async fn deactivate_supplier(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_supplier(pool.inner(), id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    #[tokio::test]
    async fn creates_and_lists_a_supplier() {
        let pool = setup_test_db().await;
        let created = do_create_supplier(&pool, "Acme Traders".to_string(), Some("0771234567".to_string()), None).await.unwrap();
        assert_eq!(created.active, true);

        let (page, cursor) = do_list_suppliers(&pool, None, 10).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].name, "Acme Traders");
        assert!(cursor.is_none());
    }

    #[tokio::test]
    async fn search_by_name_matches_a_case_insensitive_prefix() {
        let pool = setup_test_db().await;
        do_create_supplier(&pool, "Blue Distributors".to_string(), None, None).await.unwrap();
        do_create_supplier(&pool, "Red Distributors".to_string(), None, None).await.unwrap();

        let results = do_search_suppliers_by_name(&pool, "blue".to_string(), 10).await.unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "Blue Distributors");
    }

    #[tokio::test]
    async fn update_never_loses_fields_and_deactivate_preserves_them() {
        let pool = setup_test_db().await;
        let created = do_create_supplier(&pool, "Original".to_string(), Some("111".to_string()), None).await.unwrap();

        let updated = do_update_supplier(&pool, created.id.clone(), "Renamed".to_string(), Some("222".to_string()), Some("New Address".to_string()), true).await.unwrap();
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.address, Some("New Address".to_string()));

        do_deactivate_supplier(&pool, created.id.clone()).await.unwrap();
        let after = do_get_supplier(&pool, created.id).await.unwrap().unwrap();
        assert_eq!(after.name, "Renamed", "deactivate must preserve all other fields");
        assert!(!after.active);
    }

    #[tokio::test]
    async fn update_rejects_an_unknown_id() {
        let pool = setup_test_db().await;
        let result = do_update_supplier(&pool, uuid::Uuid::new_v4().to_string(), "Ghost".to_string(), None, None, true).await;
        assert!(result.is_err());
    }
}
