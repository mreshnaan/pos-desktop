# Category Hierarchy (Sub-Categories) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a category have one level of sub-categories (e.g. "Laptop" with children "Lenovo", "HP"), with products taggable at either level, matching standard POS conventions (Square, Shopify POS, Lightspeed).

**Architecture:** A single nullable `parent_id` column, self-referencing `categories`, added to both the SQLite and Postgres schemas. Application code (not the schema) enforces exactly one level of nesting: a category may only be set as someone's parent if it is itself top-level. Sync carries `parent_id` through the existing per-row, outbox-based push/pull pipeline unchanged.

**Tech Stack:** Rust (Tauri v2, sqlx, SQLite + Postgres), TypeScript/React, Zod, react-hook-form.

## Global Constraints

- Exactly one level of nesting: a sub-category cannot itself have sub-categories (enforced in Rust validation, not the schema — spec Scope).
- A product still holds exactly one `categoryId`, pointing at either a top-level or a sub-category row — no change to `products` (spec Scope).
- Category names must be unique, case-insensitively, among siblings (same `parent_id`) — not globally (spec Data Model).
- Deactivating a category is blocked while it has active children; the admin must remove/reassign them first (spec Backend Validation).
- No deeper nesting, no multi-category products, no category-based report grouping — explicitly out of scope (spec Non-Goals).

---

### Task 1: Database migrations and backend category commands

**Files:**
- Create: `src-tauri/migrations/sqlite/0017_categories_hierarchy.sql`
- Create: `src-tauri/migrations/postgres/0014_categories_hierarchy.sql`
- Modify: `src-tauri/src/models.rs` (`Category` struct)
- Modify: `src-tauri/src/commands/categories.rs`
- Modify: `src-tauri/src/commands/categories_test.rs`

**Interfaces:**
- Produces: `Category.parent_id: Option<String>`. `do_create_category(pool, name: String, sort_order: i64, parent_id: Option<String>) -> Result<Category, String>`, `do_update_category(pool, id: String, name: String, sort_order: i64, active: bool, parent_id: Option<String>) -> Result<Category, String>`, `do_deactivate_category(pool, id: String) -> Result<(), String>` (now returns `Err` when the category has active children). `#[tauri::command]` wrappers `create_category`/`update_category` gain a `parent_id: Option<String>` parameter with the same name; `deactivate_category`'s signature is unchanged. Task 2 (sync) reads/writes `parent_id` on the same `categories` table. Task 3 (frontend) calls `create_category`/`update_category` passing `parentId` (Tauri's arg-name mapping turns this into `parent_id` on the Rust side automatically).

- [ ] **Step 1: Write the failing migration + model test**

Create `src-tauri/migrations/sqlite/0017_categories_hierarchy.sql`:
```sql
ALTER TABLE categories ADD COLUMN parent_id text REFERENCES categories(id);

CREATE UNIQUE INDEX categories_name_unique_per_parent
  ON categories (COALESCE(parent_id, ''), LOWER(name))
  WHERE active = 1;
```

Create `src-tauri/migrations/postgres/0014_categories_hierarchy.sql`:
```sql
ALTER TABLE categories
  ADD COLUMN parent_id uuid REFERENCES categories(id) DEFERRABLE INITIALLY DEFERRED;

CREATE UNIQUE INDEX categories_name_unique_per_parent
  ON categories (COALESCE(parent_id::text, ''), LOWER(name))
  WHERE active = true;
```

In `src-tauri/src/models.rs`, change the `Category` struct (around line 6) to:
```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
    pub active: bool,
    pub updated_at: String,
    pub parent_id: Option<String>,
}
```

Replace `src-tauri/src/commands/categories_test.rs` in full — this updates every existing call site for the new `parent_id` parameter and adds the new hierarchy tests:
```rust
#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn creates_and_lists_active_categories_ordered_by_sort_order() {
    let pool = setup_test_db().await;
    do_create_category(&pool, "Drinks".to_string(), 2, None).await.unwrap();
    do_create_category(&pool, "Grocery".to_string(), 1, None).await.unwrap();

    let rows = do_list_categories(&pool).await.unwrap();

    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["Grocery", "Drinks"]);
}

#[tokio::test]
async fn deactivate_excludes_a_category_from_list() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "Temp".to_string(), 1, None).await.unwrap();

    do_deactivate_category(&pool, created.id).await.unwrap();

    assert_eq!(do_list_categories(&pool).await.unwrap().len(), 0);
}

#[tokio::test]
async fn update_changes_fields_and_bumps_updated_at() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "Old Name".to_string(), 1, None).await.unwrap();

    let updated = do_update_category(&pool, created.id.clone(), "New Name".to_string(), 5, true, None).await.unwrap();

    assert_eq!(updated.name, "New Name");
    assert_eq!(updated.sort_order, 5);
    assert_ne!(updated.updated_at, created.updated_at);
}

#[tokio::test]
async fn create_update_and_deactivate_each_enqueue_exactly_one_outbox_entry() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "A".to_string(), 1, None).await.unwrap();
    do_update_category(&pool, created.id.clone(), "B".to_string(), 1, true, None).await.unwrap();
    do_deactivate_category(&pool, created.id).await.unwrap();

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'categories'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
}

#[tokio::test]
async fn create_accepts_a_top_level_category_as_the_parent() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();

    let lenovo = do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    assert_eq!(lenovo.parent_id, Some(laptop.id));
}

#[tokio::test]
async fn create_rejects_a_sub_category_as_a_parent() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    let lenovo = do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let result = do_create_category(&pool, "ThinkPad".to_string(), 1, Some(lenovo.id)).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_rejects_an_unknown_parent_id() {
    let pool = setup_test_db().await;

    let result = do_create_category(&pool, "Lenovo".to_string(), 1, Some("does-not-exist".to_string())).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_rejects_a_duplicate_name_among_siblings() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let result = do_create_category(&pool, "Lenovo".to_string(), 2, Some(laptop.id)).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_allows_the_same_name_under_different_parents() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    let desktop = do_create_category(&pool, "Desktop".to_string(), 2, None).await.unwrap();
    do_create_category(&pool, "Standard".to_string(), 1, Some(laptop.id)).await.unwrap();

    let result = do_create_category(&pool, "Standard".to_string(), 1, Some(desktop.id)).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn create_rejects_a_duplicate_top_level_name() {
    let pool = setup_test_db().await;
    do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();

    let result = do_create_category(&pool, "laptop".to_string(), 2, None).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn deactivate_is_blocked_while_active_children_exist() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let result = do_deactivate_category(&pool, laptop.id).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn deactivate_succeeds_once_children_are_removed() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    let lenovo = do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();
    do_deactivate_category(&pool, lenovo.id).await.unwrap();

    let result = do_deactivate_category(&pool, laptop.id).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn update_rejects_a_category_becoming_its_own_parent() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();

    let result = do_update_category(&pool, laptop.id.clone(), "Laptop".to_string(), 1, true, Some(laptop.id)).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn update_rejects_assigning_a_parent_to_a_category_that_has_active_children() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();
    let desktop = do_create_category(&pool, "Desktop".to_string(), 2, None).await.unwrap();

    let result = do_update_category(&pool, laptop.id, "Laptop".to_string(), 1, true, Some(desktop.id)).await;

    assert!(result.is_err());
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd src-tauri && cargo test --lib commands::categories`
Expected: FAIL to compile — `do_create_category`/`do_update_category` are called with 4/6 args but only take 3/5, and `Category` has no `parent_id` field yet.

- [ ] **Step 3: Implement the migrations and command logic**

Replace `src-tauri/src/commands/categories.rs` in full:
```rust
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
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd src-tauri && cargo test --lib commands::categories`
Expected: PASS — 15 tests (4 existing, updated for the new parameter, plus 11 new hierarchy tests).

- [ ] **Step 5: Run the full backend suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass. If unrelated `commands::sync::categories_test::*` tests fail with a Postgres-state mismatch, that is a known pre-existing shared-dev-database flake — rerun once; it self-heals. `cargo build --lib` is clean with 0 warnings.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/migrations/sqlite/0017_categories_hierarchy.sql src-tauri/migrations/postgres/0014_categories_hierarchy.sql src-tauri/src/models.rs src-tauri/src/commands/categories.rs src-tauri/src/commands/categories_test.rs
git commit -m "feat(desktop): add one-level category hierarchy (parent_id, validation)"
```

---

### Task 2: Sync push/pull for parent_id

**Files:**
- Modify: `src-tauri/src/commands/sync/categories.rs`
- Modify: `src-tauri/src/commands/sync/categories_test.rs`

**Interfaces:**
- Consumes: Task 1's `Category.parent_id: Option<String>` and the `"parentId"` key already present in every categories outbox payload.
- Produces: no new public functions — `push_category_upsert` and `pull_categories` keep their existing signatures, now also carrying `parent_id`.

- [ ] **Step 1: Write the failing tests**

Add these two tests to the end of `src-tauri/src/commands/sync/categories_test.rs` (keep the existing tests in that file as-is):
```rust
#[tokio::test]
async fn drain_and_push_preserves_the_parent_child_relationship() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;
    let laptop = do_create_category(&local, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&local, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 2);
    let (remote_parent_id,): (Option<String>,) =
        sqlx::query_as("SELECT parent_id::text FROM categories WHERE name = 'Lenovo'")
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(remote_parent_id, Some(laptop.id));
    cleanup_categories(&remote).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_parent_child_pair_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;
    let (parent_id,): (uuid::Uuid,) =
        sqlx::query_as("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3) RETURNING id")
            .bind("Laptop")
            .bind(1)
            .bind(true)
            .fetch_one(&remote)
            .await
            .unwrap();
    sqlx::query("INSERT INTO categories (name, sort_order, active, parent_id) VALUES ($1, $2, $3, $4)")
        .bind("Lenovo")
        .bind(1)
        .bind(true)
        .bind(parent_id)
        .execute(&remote)
        .await
        .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert_eq!(applied, 2);
    let (local_parent_id,): (Option<String>,) =
        sqlx::query_as("SELECT parent_id FROM categories WHERE name = 'Lenovo'")
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(local_parent_id, Some(parent_id.to_string()));
    cleanup_categories(&remote).await;
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd src-tauri && cargo test --lib commands::sync::categories_test -- --test-threads=1`
Expected: FAIL — `remote_parent_id`/`local_parent_id` come back `None` (the `parent_id` column exists from Task 1's migration, but `push_category_upsert`/`pull_categories` don't read or write it yet).

- [ ] **Step 3: Implement the sync changes**

In `src-tauri/src/commands/sync/categories.rs`, replace `push_category_upsert` (the whole function) with:
```rust
pub(super) async fn push_category_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let sort_order = payload["sortOrder"].as_i64().ok_or_else(|| "outbox payload missing sortOrder".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;
    let parent_id = payload.get("parentId").and_then(|v| v.as_str());

    sqlx::query(
        "INSERT INTO categories (id, name, sort_order, active, updated_at, parent_id) VALUES ($1::uuid, $2, $3, $4, $5::timestamptz, $6::uuid)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
           active = excluded.active, updated_at = excluded.updated_at, parent_id = excluded.parent_id",
    )
    .bind(entity_id)
    .bind(name)
    .bind(sort_order as i32)
    .bind(active)
    .bind(updated_at)
    .bind(parent_id)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

In the same file, inside `pull_categories`, replace the row-fetch query and the loop's INSERT so both carry `parent_id`. Change:
```rust
    let rows: Vec<(String, String, i32, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id::text, name, sort_order, active, updated_at FROM categories WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for (id, name, sort_order, active, updated_at) in &rows {
```
to:
```rust
    let rows: Vec<(String, String, i32, bool, DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "SELECT id::text, name, sort_order, active, updated_at, parent_id::text FROM categories WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for (id, name, sort_order, active, updated_at, parent_id) in &rows {
```
and change the loop's INSERT from:
```rust
        sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(id)
        .bind(name)
        .bind(*sort_order as i64)
        .bind(*active)
        .bind(updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;
```
to:
```rust
        sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at, parent_id) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at, parent_id = excluded.parent_id",
        )
        .bind(id)
        .bind(name)
        .bind(*sort_order as i64)
        .bind(*active)
        .bind(updated_at.to_rfc3339())
        .bind(parent_id)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;
```

Add these imports to the top of `src-tauri/src/commands/sync/categories_test.rs` (it already imports `super::*`, `super::categories::*`, `super::test_support::*`, `do_create_category`, and `setup_test_db` — add `uuid::Uuid` for the new pull test):
```rust
use uuid::Uuid;
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd src-tauri && cargo test --lib commands::sync::categories_test -- --test-threads=1`
Expected: PASS — 6 tests (4 existing, 2 new).

- [ ] **Step 5: Run the full backend suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all pass (rerun once if the known `categories_test` shared-Postgres flake appears).

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sync/categories.rs src-tauri/src/commands/sync/categories_test.rs
git commit -m "feat(desktop): sync parent_id through the categories push/pull pipeline"
```

---

### Task 3: Frontend schema, repository, and category management UI

**Files:**
- Modify: `src/data/schemas.ts`
- Modify: `src/data/repositories/categories.ts`
- Modify: `src/data/repositories/categories.test.ts`
- Modify: `src/features/categories/CategoryFormDialog.tsx`
- Modify: `src/features/categories/CategoryFormDialog.test.tsx`
- Modify: `src/features/categories/CategoriesPage.tsx`
- Modify: `e2e/specs/02-categories.spec.ts`

**Interfaces:**
- Consumes: Task 1's `create_category`/`update_category` commands (now accepting `parentId`).
- Produces: `CategoryDoc.parentId: string | null`. `orderCategoriesForDisplay(categories: WithId<CategoryDoc>[]): WithId<CategoryDoc>[]` exported from `src/data/repositories/categories.ts` — lists each top-level category immediately followed by its own children, each group sorted by `sortOrder`. Task 4 imports this same function for the product-facing pickers.

- [ ] **Step 1: Write the failing tests**

In `src/data/schemas.ts`, change `categorySchema` (around line 18) to:
```ts
export const categorySchema = z.object({
  name: z.string().min(1),
  sortOrder: z.number().int().min(0),
  active: z.boolean(),
  parentId: z.string().nullable(),
});
```

Replace `src/data/repositories/categories.test.ts` in full:
```ts
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { categoriesRepo, orderCategoriesForDisplay } from "./categories";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "./helpers";

describe("categoriesRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchAll calls list_categories and invokes the callback with the mapped rows", async () => {
    invokeMock.mockResolvedValue([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true, updatedAt: "2026-01-01T00:00:00Z", parentId: null },
    ]);
    const cb = vi.fn();

    categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("list_categories");
    expect(cb).toHaveBeenCalledWith([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true, parentId: null },
    ]);
  });

  it("save() with id=null calls create_category and returns the new id", async () => {
    invokeMock.mockResolvedValue({ id: "new-id", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x", parentId: null });

    const id = await categoriesRepo.save(null, { name: "Grocery", sortOrder: 2, active: true, parentId: null });

    expect(invokeMock).toHaveBeenCalledWith("create_category", { name: "Grocery", sortOrder: 2, parentId: null });
    expect(id).toBe("new-id");
  });

  it("save() with an id calls update_category", async () => {
    invokeMock.mockResolvedValue({ id: "c1", name: "Renamed", sortOrder: 1, active: true, updatedAt: "x", parentId: null });

    await categoriesRepo.save("c1", { name: "Renamed", sortOrder: 1, active: true, parentId: null });

    expect(invokeMock).toHaveBeenCalledWith("update_category", {
      id: "c1",
      name: "Renamed",
      sortOrder: 1,
      active: true,
      parentId: null,
    });
  });

  it("save() passes a non-null parentId through to create_category", async () => {
    invokeMock.mockResolvedValue({ id: "c2", name: "Lenovo", sortOrder: 1, active: true, updatedAt: "x", parentId: "p1" });

    await categoriesRepo.save(null, { name: "Lenovo", sortOrder: 1, active: true, parentId: "p1" });

    expect(invokeMock).toHaveBeenCalledWith("create_category", { name: "Lenovo", sortOrder: 1, parentId: "p1" });
  });

  it("save() rejects invalid data before calling invoke", async () => {
    await expect(
      categoriesRepo.save(null, { name: "", sortOrder: 1, active: true, parentId: null }),
    ).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("deactivate() calls deactivate_category", async () => {
    invokeMock.mockResolvedValue(undefined);

    await categoriesRepo.deactivate("c1");

    expect(invokeMock).toHaveBeenCalledWith("deactivate_category", { id: "c1" });
  });

  it("save() re-broadcasts fresh rows to a registered watchAll callback (list is not a one-shot fetch)", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_categories") {
        return Promise.resolve([
          { id: "c1", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x", parentId: null },
        ]);
      }
      if (cmd === "create_category") {
        return Promise.resolve({ id: "c1", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x", parentId: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await categoriesRepo.save(null, { name: "Grocery", sortOrder: 2, active: true, parentId: null });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith([{ id: "c1", name: "Grocery", sortOrder: 2, active: true, parentId: null }]);
    unsubscribe();
  });

  it("deactivate() re-broadcasts fresh rows to a registered watchAll callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "deactivate_category") return Promise.resolve(undefined);
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await categoriesRepo.deactivate("c1");
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    unsubscribe();
  });

  it("unsubscribe stops a callback from receiving further broadcasts", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "create_category") {
        return Promise.resolve({ id: "c2", name: "New", sortOrder: 1, active: true, updatedAt: "x", parentId: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    unsubscribe();
    await categoriesRepo.save(null, { name: "New", sortOrder: 1, active: true, parentId: null });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(1);
  });

  it("watchAll does not throw an unhandled rejection when list_categories fails", async () => {
    const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    invokeMock.mockRejectedValue(new Error("db unreachable"));
    const cb = vi.fn();

    categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).not.toHaveBeenCalled();
    expect(consoleErrorSpy).toHaveBeenCalled();
    consoleErrorSpy.mockRestore();
  });
});

describe("orderCategoriesForDisplay", () => {
  it("lists each parent immediately followed by its own children, sorted by sortOrder", () => {
    const laptop: WithId<CategoryDoc> = { id: "p1", name: "Laptop", sortOrder: 2, active: true, parentId: null };
    const desktop: WithId<CategoryDoc> = { id: "p2", name: "Desktop", sortOrder: 1, active: true, parentId: null };
    const lenovo: WithId<CategoryDoc> = { id: "c1", name: "Lenovo", sortOrder: 1, active: true, parentId: "p1" };
    const hp: WithId<CategoryDoc> = { id: "c2", name: "HP", sortOrder: 0, active: true, parentId: "p1" };

    const ordered = orderCategoriesForDisplay([laptop, lenovo, desktop, hp]);

    expect(ordered.map((c) => c.id)).toEqual(["p2", "p1", "c2", "c1"]);
  });
});
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `npx vitest run src/data/repositories/categories.test.ts`
Expected: FAIL — `orderCategoriesForDisplay` doesn't exist yet, and existing `save()` assertions don't include `parentId` in the actual `invoke` calls.

- [ ] **Step 3: Implement the schema, repository, and form changes**

Replace `src/data/repositories/categories.ts` in full:
```ts
import { invoke } from "@tauri-apps/api/core";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import type { WithId } from "./helpers";

export type Unsubscribe = () => void;

interface CategoryRustRow {
  id: string;
  name: string;
  sortOrder: number;
  active: boolean;
  updatedAt: string;
  parentId: string | null;
}

function toDoc(row: CategoryRustRow): WithId<CategoryDoc> {
  return { id: row.id, name: row.name, sortOrder: row.sortOrder, active: row.active, parentId: row.parentId };
}

// Sub-categories listed directly under their parent, not interleaved by
// sortOrder across the whole flat list.
export function orderCategoriesForDisplay(categories: WithId<CategoryDoc>[]): WithId<CategoryDoc>[] {
  const topLevel = categories.filter((c) => c.parentId === null).sort((a, b) => a.sortOrder - b.sortOrder);
  const result: WithId<CategoryDoc>[] = [];
  for (const parent of topLevel) {
    result.push(parent);
    const children = categories.filter((c) => c.parentId === parent.id).sort((a, b) => a.sortOrder - b.sortOrder);
    result.push(...children);
  }
  return result;
}

const listeners = new Set<(rows: WithId<CategoryDoc>[]) => void>();

function refreshListeners(): void {
  invoke<CategoryRustRow[]>("list_categories")
    .then((rows) => {
      const mapped = rows.map(toDoc);
      listeners.forEach((cb) => cb(mapped));
    })
    .catch((error: unknown) => {
      console.error("categoriesRepo: refresh after mutation failed", error);
    });
}

export const categoriesRepo = {
  watchAll(cb: (rows: WithId<CategoryDoc>[]) => void): Unsubscribe {
    listeners.add(cb);
    invoke<CategoryRustRow[]>("list_categories")
      .then((rows) => cb(rows.map(toDoc)))
      .catch((error: unknown) => {
        console.error("categoriesRepo.watchAll: list_categories failed", error);
      });
    return () => {
      listeners.delete(cb);
    };
  },

  async save(id: string | null, data: CategoryDoc): Promise<string> {
    const clean = categorySchema.parse(data);
    if (id) {
      const row = await invoke<CategoryRustRow>("update_category", {
        id,
        name: clean.name,
        sortOrder: clean.sortOrder,
        active: clean.active,
        parentId: clean.parentId,
      });
      refreshListeners();
      return row.id;
    }
    const row = await invoke<CategoryRustRow>("create_category", {
      name: clean.name,
      sortOrder: clean.sortOrder,
      parentId: clean.parentId,
    });
    refreshListeners();
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_category", { id });
    refreshListeners();
  },
};
```

Replace `src/features/categories/CategoryFormDialog.tsx` in full:
```tsx
import { useEffect } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import { categoriesRepo } from "@/data/repositories/categories";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SearchCombobox } from "@/ui/SearchCombobox";

const EMPTY: CategoryDoc = { name: "", sortOrder: 0, active: true, parentId: null };

export function CategoryFormDialog({
  open,
  onClose,
  editing,
  categories,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<CategoryDoc> | null;
  categories: WithId<CategoryDoc>[];
}) {
  const form = useForm<CategoryDoc>({
    resolver: zodResolver(categorySchema),
    defaultValues: EMPTY,
  });

  useEffect(() => {
    if (open) {
      form.reset(editing ?? EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, editing?.id]);

  const topLevelCategories = categories.filter((c) => c.parentId === null && c.id !== editing?.id);
  // A category with its own active children can't become someone else's
  // sub-category -- that would create a second level of nesting.
  const hasActiveChildren = editing ? categories.some((c) => c.parentId === editing.id) : false;

  async function onSubmit(data: CategoryDoc) {
    await categoriesRepo.save(editing?.id ?? null, data);
    toast.success(editing ? "Category updated" : "Category created");
    onClose();
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{editing ? "Edit category" : "New category"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="name">Name</Label>
            <Input id="name" {...form.register("name")} />
            {form.formState.errors.name && (
              <p className="text-sm text-red-600">{form.formState.errors.name.message}</p>
            )}
          </div>
          <div>
            <Label htmlFor="sortOrder">Sort order</Label>
            <Input
              id="sortOrder"
              type="number"
              {...form.register("sortOrder", { valueAsNumber: true })}
            />
          </div>
          <div>
            <Label>Parent category</Label>
            {hasActiveChildren ? (
              <p className="text-sm text-muted-foreground border rounded-md px-3 py-2">
                Not available — this category has sub-categories.
              </p>
            ) : (
              <Controller
                name="parentId"
                control={form.control}
                render={({ field }) => (
                  <SearchCombobox<WithId<CategoryDoc>>
                    value={topLevelCategories.find((c) => c.id === field.value) ?? null}
                    onSelect={(c) => field.onChange(c?.id ?? null)}
                    search={(prefix) =>
                      Promise.resolve(
                        topLevelCategories.filter((c) => c.name.toLowerCase().includes(prefix.toLowerCase())),
                      )
                    }
                    getLabel={(c) => c.name}
                    placeholder="None (top-level)"
                    allowClear
                  />
                )}
              />
            )}
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Save
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

Replace `src/features/categories/CategoriesPage.tsx` in full:
```tsx
import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import type { ColumnDef } from "@tanstack/react-table";
import { categoriesRepo, orderCategoriesForDisplay } from "@/data/repositories/categories";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { CategoryFormDialog } from "./CategoryFormDialog";

export default function CategoriesPage() {
  const [rows, setRows] = useState<WithId<CategoryDoc>[]>([]);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<WithId<CategoryDoc> | null>(null);

  useEffect(() => categoriesRepo.watchAll(setRows), []);

  const orderedRows = useMemo(() => orderCategoriesForDisplay(rows), [rows]);

  const columns = useMemo<ColumnDef<WithId<CategoryDoc>, any>[]>(
    () => [
      {
        accessorKey: "name",
        header: "Name",
        cell: ({ row }) => (
          <span className={row.original.parentId ? "pl-6 text-muted-foreground" : "font-medium"}>
            {row.original.name}
          </span>
        ),
      },
      { accessorKey: "sortOrder", header: "Order" },
      {
        id: "actions",
        header: "",
        cell: ({ row }) => (
          <div className="space-x-2 text-right">
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                setEditing(row.original);
                setDialogOpen(true);
              }}
            >
              Edit
            </Button>
            <Button
              size="sm"
              variant="destructive"
              onClick={() =>
                void categoriesRepo
                  .deactivate(row.original.id)
                  .then(
                    () => toast.success("Removed"),
                    (e: unknown) => toast.error(e instanceof Error ? e.message : String(e)),
                  )
              }
            >
              Remove
            </Button>
          </div>
        ),
      },
    ],
    [],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <h1 className="text-xl font-bold">Categories</h1>
        <Button
          onClick={() => {
            setEditing(null);
            setDialogOpen(true);
          }}
        >
          New category
        </Button>
      </div>
      <DataTable columns={columns} data={orderedRows} />
      <CategoryFormDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        editing={editing}
        categories={rows}
      />
    </div>
  );
}
```

In `src/features/categories/CategoryFormDialog.test.tsx`, the `Harness` component (around line 28) renders `<CategoryFormDialog open={open} onClose={() => setOpen(false)} editing={editing} />` — add the new required prop: `categories={[]}`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `npx vitest run src/data/repositories/categories.test.ts src/features/categories/CategoryFormDialog.test.tsx`
Expected: PASS — 11 tests in categories.test.ts, 1 in CategoryFormDialog.test.tsx.

- [ ] **Step 5: Run the full frontend suite and type-check**

Run: `npx vitest run`
Expected: all pass. Some tests outside this task's files may now fail to compile if they construct `CategoryDoc`/`WithId<CategoryDoc>` object literals missing the new `parentId` field — Task 4 fixes the one known case (`ProductFormDialog.test.tsx`). If `npx vitest run` reports any other file failing for the same "missing parentId" reason, note it in this task's completion report; don't fix files outside this task's list.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: errors only in files Task 4 will fix (`src/features/products/ProductFormDialog.test.tsx`); no errors elsewhere.

- [ ] **Step 6: Extend the e2e coverage**

In `e2e/specs/02-categories.spec.ts`, change the top import line from:
```ts
import { connectToApp, login, navigateTo } from "../helpers";
```
to:
```ts
import { connectToApp, login, navigateTo, createCategory, pickFromCombobox, removeCategory } from "../helpers";
```
(`createCategory`, `pickFromCombobox`, and `removeCategory` are all defined in `e2e/helpers.ts` already — this file just wasn't importing them yet, since its original single test built its category inline instead of using the shared helper.)

Add this test at the end of the file:
```ts
test("an admin can create a sub-category under a parent category", async () => {
  const page = await connectToApp();
  await login(page);

  const parentName = `E2E Parent ${Date.now()}`;
  await createCategory(page, parentName);

  const childName = `E2E Child ${Date.now()}`;
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(childName);
  await pickFromCombobox(page, page.getByRole("combobox"), parentName, "None (top-level)", parentName);
  await page.getByRole("button", { name: "Save" }).click();

  const childRow = page.getByRole("row", { name: new RegExp(childName) });
  await expect(childRow).toBeVisible({ timeout: 10_000 });

  // Round-trip: editing the sub-category still shows its parent selected.
  await childRow.getByRole("button", { name: "Edit" }).click();
  await expect(page.getByRole("combobox")).toHaveText(parentName);
  await page.keyboard.press("Escape");

  await removeCategory(page, childName);
  await removeCategory(page, parentName);
});
```

Run: `npm run test:e2e -- --reporter=list --grep "02-categories"`
Expected: both tests in this spec pass (this launches the real Tauri app via Playwright/CDP and can take a minute or two).

- [ ] **Step 7: Commit**

```bash
git add src/data/schemas.ts src/data/repositories/categories.ts src/data/repositories/categories.test.ts src/features/categories/CategoryFormDialog.tsx src/features/categories/CategoryFormDialog.test.tsx src/features/categories/CategoriesPage.tsx e2e/specs/02-categories.spec.ts
git commit -m "feat(desktop): category management UI supports one level of sub-categories"
```

---

### Task 4: Product-facing category pickers show the hierarchy

**Files:**
- Modify: `src/features/products/ProductFormDialog.tsx`
- Modify: `src/features/products/ProductFormDialog.test.tsx`
- Modify: `src/features/products/ProductFiltersBar.tsx`
- Modify: `e2e/specs/02-categories.spec.ts`

**Interfaces:**
- Consumes: Task 3's `orderCategoriesForDisplay` from `src/data/repositories/categories.ts`.

- [ ] **Step 1: Write the failing test**

In `src/features/products/ProductFormDialog.test.tsx`, the `categoryA`/`categoryB` fixtures (around lines 14-26) are missing the new required field. Update them:
```ts
const categoryA: WithId<CategoryDoc> = {
  id: "cccccccc-0000-0000-0000-000000000001",
  name: "Grocery",
  sortOrder: 0,
  active: true,
  parentId: null,
};

const categoryB: WithId<CategoryDoc> = {
  id: "cccccccc-0000-0000-0000-000000000002",
  name: "Hardware",
  sortOrder: 1,
  active: true,
  parentId: null,
};
```

This file's `Harness`/`renderHarness` helpers (around lines 48-89) currently hardcode `categories={[categoryA, categoryB]}` — change `Harness` to accept an optional override, and `renderHarness` to forward it:
```tsx
function Harness({ categories = [categoryA, categoryB] }: { categories?: WithId<CategoryDoc>[] }) {
  const [editing, setEditing] = useState<WithId<ProductDoc> | null>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        onClick={() => {
          setEditing(null);
          setOpen(true);
        }}
      >
        new-product
      </button>
      <button
        onClick={() => {
          // A fresh object with the SAME values every time -- simulates a
          // refetch handing back a new-but-deep-equal object for the same
          // record, not the exact same reference.
          setEditing({ ...productA });
          setOpen(true);
        }}
      >
        edit-A
      </button>
      <ProductFormDialog open={open} onClose={() => setOpen(false)} editing={editing} categories={categories} />
    </>
  );
}

function renderHarness(categories?: WithId<CategoryDoc>[]) {
  const qc = new QueryClient();
  render(
    <QueryClientProvider client={qc}>
      <Harness categories={categories} />
    </QueryClientProvider>,
  );
}
```

Add this test to the same file's `describe` block, following the same combobox-interaction pattern as the existing `"filters the category list by typing"` test in this file (`screen.getAllByRole("combobox")`, then `within(listbox)`):
```tsx
it('labels a sub-category as "Parent / Child" in the category picker', async () => {
  const user = userEvent.setup();
  const subCategory: WithId<CategoryDoc> = {
    id: "cccccccc-0000-0000-0000-000000000003",
    name: "Screws",
    sortOrder: 0,
    active: true,
    parentId: categoryB.id,
  };
  renderHarness([categoryA, categoryB, subCategory]);

  fireEvent.click(screen.getByText("new-product"));
  await screen.findByLabelText("Name");

  const [categoryCombobox] = screen.getAllByRole("combobox");
  await user.click(categoryCombobox);
  const listbox = await screen.findByRole("listbox");

  expect(within(listbox).getByText("Hardware / Screws")).toBeInTheDocument();
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `npx vitest run src/features/products/ProductFormDialog.test.tsx`
Expected: FAIL — the category picker currently only lists `categoryA`/`categoryB` by plain name; `subCategory` isn't shown grouped/labeled with its parent yet.

- [ ] **Step 3: Implement the picker changes**

In `src/features/products/ProductFormDialog.tsx`, add `useMemo` to the existing React import (line 1) — change:
```tsx
import { useEffect } from "react";
```
to:
```tsx
import { useEffect, useMemo } from "react";
```
Add this import alongside the other `@/data/repositories/*` imports:
```tsx
import { orderCategoriesForDisplay } from "@/data/repositories/categories";
```
Inside the component body, before the `return`, add:
```tsx
const orderedCategories = useMemo(() => orderCategoriesForDisplay(categories), [categories]);

function categoryLabel(c: WithId<CategoryDoc>): string {
  if (!c.parentId) return c.name;
  const parent = categories.find((p) => p.id === c.parentId);
  return parent ? `${parent.name} / ${c.name}` : c.name;
}
```
Replace the category field's `SearchCombobox` (around lines 118-137) with:
```tsx
<SearchCombobox<WithId<CategoryDoc>>
  value={categories.find((c) => c.id === field.value) ?? null}
  onSelect={(c) => field.onChange(c?.id ?? "")}
  search={(prefix) =>
    Promise.resolve(
      orderedCategories.filter((c) => categoryLabel(c).toLowerCase().includes(prefix.toLowerCase())),
    )
  }
  getLabel={categoryLabel}
  placeholder="Pick category"
/>
```

Replace `src/features/products/ProductFiltersBar.tsx` in full:
```tsx
import { useMemo } from "react";
import { orderCategoriesForDisplay } from "@/data/repositories/categories";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import type { ProductFilters } from "@/data/repositories/products";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const ALL = "__all__";

export function ProductFiltersBar({
  search,
  onSearch,
  filters,
  onFilters,
  categories,
}: {
  search: string;
  onSearch: (v: string) => void;
  filters: ProductFilters;
  onFilters: (f: ProductFilters) => void;
  categories: WithId<CategoryDoc>[];
}) {
  const orderedCategories = useMemo(() => orderCategoriesForDisplay(categories), [categories]);

  return (
    <div className="flex flex-wrap items-center gap-2">
      <Input
        className="max-w-xs"
        placeholder="Search name…"
        value={search}
        onChange={(e) => onSearch(e.target.value)}
      />
      <Select
        value={filters.categoryId ?? ALL}
        onValueChange={(v) => onFilters({ ...filters, categoryId: v === ALL ? undefined : v })}
      >
        <SelectTrigger className="w-44">
          <SelectValue placeholder="All categories" />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={ALL}>All categories</SelectItem>
          {orderedCategories.map((c) => (
            <SelectItem key={c.id} value={c.id}>
              {c.parentId ? `— ${c.name}` : c.name}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <div className="flex items-center gap-1">
        <span className="text-sm text-muted-foreground">Stock ≤</span>
        <Input
          className="w-20"
          type="number"
          min="0"
          value={filters.maxStock ?? ""}
          onChange={(e) =>
            onFilters({ ...filters, maxStock: e.target.value === "" ? undefined : Number(e.target.value) })
          }
        />
      </div>
    </div>
  );
}
```
This file's tail (the `maxStock` input's `onChange` and anything below it) is unchanged from the current file — keep the rest of the file exactly as it already is; only the imports, the new `orderedCategories` line, and the `SelectContent` block above change.

- [ ] **Step 4: Run test to verify it passes**

Run: `npx vitest run src/features/products/ProductFormDialog.test.tsx`
Expected: PASS.

- [ ] **Step 5: Run the full frontend suite and type-check**

Run: `npx vitest run`
Expected: all pass, no compile failures anywhere.

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 6: Extend the e2e coverage**

Add this test to the end of `e2e/specs/02-categories.spec.ts` (after the sub-category test added in Task 3):
```ts
test("the product form's category picker shows a sub-category under its parent", async () => {
  const page = await connectToApp();
  await login(page);

  const parentName = `E2E Parent ${Date.now()}`;
  await createCategory(page, parentName);
  const childName = `E2E Child ${Date.now()}`;
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(childName);
  await pickFromCombobox(page, page.getByRole("combobox"), parentName, "None (top-level)", parentName);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("row", { name: new RegExp(childName) })).toBeVisible({ timeout: 10_000 });

  await navigateTo(page, "Products");
  await page.getByRole("button", { name: "New product" }).click();
  await pickFromCombobox(
    page,
    page.getByRole("combobox").first(),
    `${parentName} / ${childName}`,
    "Pick category",
    childName,
  );
  await expect(page.getByRole("combobox").first()).toHaveText(`${parentName} / ${childName}`);
  await page.keyboard.press("Escape");

  await removeCategory(page, childName);
  await removeCategory(page, parentName);
});
```

Run: `npm run test:e2e -- --reporter=list --grep "02-categories"`
Expected: all three tests in this spec pass.

Run: `npm run test:e2e -- --reporter=list`
Expected: all 11 specs pass (full regression check — this task touched shared picker components used by the Products page, which other specs also exercise).

- [ ] **Step 7: Commit**

```bash
git add src/features/products/ProductFormDialog.tsx src/features/products/ProductFormDialog.test.tsx src/features/products/ProductFiltersBar.tsx e2e/specs/02-categories.spec.ts
git commit -m "feat(desktop): product category pickers show sub-categories under their parent"
```
