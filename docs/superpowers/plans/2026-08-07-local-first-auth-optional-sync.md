# Local-First Auth and Optional Cloud Sync Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make novapos genuinely local-first for authentication: login and user creation (including the very first admin on a brand-new install) work with zero internet ever touched, and the cloud Postgres connection becomes fully optional — configurable during first-run setup or later from Settings, never required for the app to start or operate.

**Architecture:** Local SQLite becomes the primary store for `users` (gaining `username`/`pin_hash` columns it didn't have before), with `do_login` checking it first and falling back to a live Postgres query only when a user isn't cached locally and a remote connection exists. `do_create_user`/`do_update_user` switch from writing directly to Postgres to the same local-write-then-outbox-push pattern every other entity in this app already uses. The remote Postgres pool becomes `Mutex<Option<PgPool>>` managed state instead of a bare required pool, so the app never panics on startup regardless of whether a database URL is configured or reachable, and an admin can change it live from Settings without an app restart.

**Tech Stack:** Rust (sqlx, Tauri v2, argon2, uuid), React/TypeScript, existing outbox/sync infrastructure.

## Global Constraints

- **This reverses a previously deliberate security decision** (documented in `docs/superpowers/specs/2026-08-02-novapos-tauri-settings-users-admin-design.md`: *"password_hash never belongs on a synced local SQLite file"*), confirmed explicitly by the user as an accepted trade-off given this app's PIN-based (not password-based) auth model. Every task in this plan should proceed on that basis — do not re-litigate it or add defensive workarounds for it.
- Every other entity in this codebase (products, customers, categories, suppliers, purchases, sales, settings) already writes to local SQLite first and pushes to Postgres via the outbox (`enqueue_outbox_tx` in `commands/sync/mod.rs`) — every task here must match that established pattern exactly, not invent a new one.
- The app must never panic/fail to launch due to a missing or unreachable `DATABASE_URL`. This is the single most important invariant this plan establishes — verify it explicitly, don't just assume it from the code changes.
- Locally-generated user IDs use `uuid::Uuid::new_v4().to_string()`, matching the exact pattern already used in `commands/categories.rs:19`, `commands/customers.rs:223`.
- `.env`'s `DATABASE_URL` (dev convenience) continues to take priority over the persisted `sync_state` value when both are present — this preserves the existing dev/test workflow this whole session has relied on.
- Design doc: `docs/superpowers/specs/2026-08-07-local-first-auth-optional-sync-design.md`.

---

### Task 1: Local schema, optional config, and the `RemotePool` type

**Files:**
- Create: `src-tauri/migrations/sqlite/0014_users_auth_columns.sql`
- Modify: `src-tauri/src/config.rs`
- Modify: `src-tauri/src/db.rs`
- Test: `src-tauri/src/db_test.rs` (or wherever `db.rs`'s existing tests live — check first)

**Interfaces:**
- Produces: `AppConfig { database_url: Option<String> }` and `load_config() -> AppConfig` from `config.rs`. `RemotePool(pub std::sync::Mutex<Option<sqlx::PgPool>>)` and `pub(crate) async fn do_get_remote_database_url(local: &SqlitePool) -> Result<Option<String>, String>` from `db.rs`. `pub(crate) async fn do_save_remote_database_url_raw(local: &SqlitePool, url: Option<&str>) -> Result<(), String>` from `db.rs` (the raw local-write half of what Task 6's full command wraps).

- [ ] **Step 1: Check where `db.rs`'s existing tests live**

Run: `grep -n "mod tests" src-tauri/src/db.rs`
This tells you whether to add new tests inline in `db.rs`'s existing `#[cfg(test)] mod tests` block or create a new one — follow whatever the file already does, don't introduce a second test-module convention in the same file.

- [ ] **Step 2: Write the failing tests**

Add to `db.rs`'s test module (or create one following its existing convention if none exists — check `auth.rs`'s `#[cfg(test)] mod tests { use super::*; ... }` shape as the fallback pattern):

```rust
#[tokio::test]
async fn remote_database_url_round_trips_through_local_sqlite() {
    let local = crate::db::test_helpers::setup_test_db().await;

    assert_eq!(do_get_remote_database_url(&local).await.unwrap(), None);

    do_save_remote_database_url_raw(&local, Some("postgres://user:pass@host/db")).await.unwrap();
    assert_eq!(
        do_get_remote_database_url(&local).await.unwrap(),
        Some("postgres://user:pass@host/db".to_string())
    );

    // Clearing it (None) must read back as None, not Some("").
    do_save_remote_database_url_raw(&local, None).await.unwrap();
    assert_eq!(do_get_remote_database_url(&local).await.unwrap(), None);
}
```

- [ ] **Step 3: Run the test to verify it fails**

Run: `cd src-tauri && cargo test remote_database_url_round_trips --lib`
Expected: FAIL to compile — `do_get_remote_database_url`/`do_save_remote_database_url_raw` not found.

- [ ] **Step 4: Create the migration**

Create `src-tauri/migrations/sqlite/0014_users_auth_columns.sql`:

```sql
ALTER TABLE users ADD COLUMN username text;
ALTER TABLE users ADD COLUMN pin_hash text;
CREATE UNIQUE INDEX idx_users_username ON users(username);
```

- [ ] **Step 5: Make `AppConfig.database_url` optional**

In `src-tauri/src/config.rs`, replace the entire file contents:

```rust
pub struct AppConfig {
    pub database_url: Option<String>,
}

pub fn load_config() -> AppConfig {
    let _ = dotenvy::dotenv();
    AppConfig { database_url: std::env::var("DATABASE_URL").ok() }
}
```

- [ ] **Step 6: Add `RemotePool` and the persisted-URL helpers to `db.rs`**

Add near the top of `src-tauri/src/db.rs` (after existing imports, before `init_local_pool`):

```rust
pub struct RemotePool(pub std::sync::Mutex<Option<sqlx::PgPool>>);

pub(crate) async fn do_get_remote_database_url(local: &SqlitePool) -> Result<Option<String>, String> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = 'remote_database_url'")
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    Ok(row.map(|(v,)| v).filter(|v| !v.is_empty()))
}

pub(crate) async fn do_save_remote_database_url_raw(local: &SqlitePool, url: Option<&str>) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO sync_state (key, value) VALUES ('remote_database_url', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(url.unwrap_or(""))
    .execute(local)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

- [ ] **Step 7: Run the test to verify it passes**

Run: `cd src-tauri && cargo test remote_database_url_round_trips --lib`
Expected: PASS (1 test)

- [ ] **Step 8: Run the full existing test suite to confirm nothing else broke**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all existing tests still pass. (`config::load_config()`'s return type changed, so anything that constructs/reads `AppConfig` directly — check `lib.rs`'s current `.setup()` block, which Task 5 will properly rewrite — may show a compile error until Task 5 lands. If `cargo build --lib` fails to compile at this step because of that, that's expected and fine; confirm it's *only* `lib.rs`'s `.setup()` block failing and not a test failure, and move on to committing this task — Task 5 fixes `lib.rs` next.)

- [ ] **Step 9: Commit**

```bash
git add src-tauri/migrations/sqlite/0014_users_auth_columns.sql src-tauri/src/config.rs src-tauri/src/db.rs
git commit -m "feat(desktop): add local users auth columns, optional DB config, RemotePool type"
```

---

### Task 2: `do_login` checks local SQLite first

**Files:**
- Modify: `src-tauri/src/auth.rs`

**Interfaces:**
- Consumes: `RemotePool` (Task 1).
- Produces: `do_login(local: &SqlitePool, remote: Option<&PgPool>, username: &str, pin: &str) -> Result<CurrentUser, String>` — signature changed from Task 1's predecessor (was `do_login(pool: &PgPool, ...)`). Later tasks that call `login`'s command wrapper rely on this new shape.

- [ ] **Step 1: Write the failing tests**

Add to `auth.rs`'s existing `#[cfg(test)] mod tests` block (alongside the existing `do_login_*` tests, which Step 3 below will also need to update in place since they currently call the old 3-argument `do_login`):

```rust
#[tokio::test]
async fn do_login_succeeds_fully_offline_when_the_user_is_cached_locally() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let hash = hash_pin("4821").unwrap();
    sqlx::query(
        "INSERT INTO users (id, username, name, role, active, pin_hash, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind("local-user-1").bind("localadmin").bind("Local Admin").bind("admin").bind(true).bind(&hash)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&local)
    .await
    .unwrap();

    // remote: None -- this must succeed with zero network activity.
    let user = do_login(&local, None, "localadmin", "4821").await.unwrap();

    assert_eq!(user.name, "Local Admin");
    assert_eq!(user.role, "admin");
}

#[tokio::test]
async fn do_login_falls_back_to_remote_when_not_cached_locally_and_caches_the_result() {
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_pool().await;
    cleanup_users(&remote).await;
    let hash = hash_pin("9012").unwrap();
    sqlx::query("INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)")
        .bind("remoteonly").bind(&hash).bind("Remote Only").bind("cashier").bind(true)
        .execute(&remote)
        .await
        .unwrap();

    // Not in local SQLite at all yet.
    let user = do_login(&local, Some(&remote), "remoteonly", "9012").await.unwrap();
    assert_eq!(user.name, "Remote Only");

    // Now cached locally -- a second login with remote: None must also succeed.
    let cached = do_login(&local, None, "remoteonly", "9012").await.unwrap();
    assert_eq!(cached.name, "Remote Only");

    cleanup_users(&remote).await;
}

#[tokio::test]
async fn do_login_gives_a_clear_error_when_unknown_locally_and_no_remote_configured() {
    let local = crate::db::test_helpers::setup_test_db().await;

    let result = do_login(&local, None, "nobody", "0000").await;

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("hasn't synced"));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd src-tauri && cargo test do_login_succeeds_fully_offline do_login_falls_back_to_remote do_login_gives_a_clear_error --lib`
Expected: FAIL to compile — `do_login`'s current signature only takes 3 arguments (`pool`, `username`, `pin`), not 4.

- [ ] **Step 3: Rewrite `do_login`**

In `src-tauri/src/auth.rs`, replace the existing `do_login` function:

```rust
pub(crate) async fn do_login(
    local: &SqlitePool,
    remote: Option<&PgPool>,
    username: &str,
    pin: &str,
) -> Result<CurrentUser, String> {
    let username = username.trim();

    let local_row: Option<(String, String, String, bool, Option<String>)> = sqlx::query_as(
        "SELECT id, name, role, active, pin_hash FROM users WHERE lower(username) = lower(?)",
    )
    .bind(username)
    .fetch_optional(local)
    .await
    .map_err(|e| e.to_string())?;

    if let Some((id, name, role, active, Some(pin_hash))) = local_row {
        if !active || !verify_pin(pin, &pin_hash)? {
            return Err("Invalid username or PIN".to_string());
        }
        return Ok(CurrentUser { id, name, role, active });
    }

    let Some(remote) = remote else {
        return Err("This device hasn't synced that user yet -- connect to the internet once to set it up.".to_string());
    };

    let row: Option<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id::text, pin_hash, name, role, active FROM users WHERE lower(username) = lower($1)",
    )
    .bind(username)
    .fetch_optional(remote)
    .await
    .map_err(|e| e.to_string())?;

    let Some((id, pin_hash, name, role, active)) = row else {
        return Err("Invalid username or PIN".to_string());
    };
    if !active || !verify_pin(pin, &pin_hash)? {
        return Err("Invalid username or PIN".to_string());
    }

    sqlx::query(
        "INSERT INTO users (id, username, name, role, active, pin_hash, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET username = excluded.username, name = excluded.name,
           role = excluded.role, active = excluded.active, pin_hash = excluded.pin_hash, updated_at = excluded.updated_at",
    )
    .bind(&id).bind(username).bind(&name).bind(&role).bind(active).bind(&pin_hash)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(local)
    .await
    .map_err(|e| e.to_string())?;

    Ok(CurrentUser { id, name, role, active })
}
```

- [ ] **Step 4: Update the `login` command wrapper**

Replace the existing `login` command:

```rust
#[tauri::command]
pub async fn login(
    local: State<'_, SqlitePool>,
    remote: State<'_, crate::db::RemotePool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
) -> Result<CurrentUser, String> {
    let remote_pool = remote.0.lock().unwrap().clone();
    let user = do_login(local.inner(), remote_pool.as_ref(), &username, &pin).await?;
    *session.0.lock().unwrap() = Some(user.clone());
    Ok(user)
}
```

- [ ] **Step 5: Update the 4 existing `do_login_*` tests to the new signature**

Each existing test currently calls `do_login(&pool, "admin", "4821")` where `pool` is the *remote* Postgres test pool. Update each call site to `do_login(&local, Some(&pool), "admin", "4821").await` — but since these tests never set up a `local` SQLite pool today, each one also needs `let local = crate::db::test_helpers::setup_test_db().await;` added near its top (alongside the existing `let pool = test_pool().await;` line). Apply this to all 4: `do_login_succeeds_for_a_correct_active_user`, `do_login_rejects_a_deactivated_user_even_with_the_correct_pin`, `do_login_rejects_an_unknown_username`, `do_login_succeeds_when_username_has_leading_or_trailing_whitespace`. The assertions themselves don't change — only the call site's arguments and the one extra setup line.

- [ ] **Step 6: Run all auth tests to verify everything passes**

Run: `cd src-tauri && cargo test --lib auth:: -- --test-threads=1`
Expected: PASS (all `auth::tests::*`, including the 3 new ones and the 4 updated ones)

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/auth.rs
git commit -m "feat(desktop): make do_login check local SQLite first, fall back to remote only when needed"
```

---

### Task 3: `do_create_user`/`do_update_user` become local-first + outbox

**Files:**
- Modify: `src-tauri/src/commands/users.rs`
- Modify: `src-tauri/src/commands/users_test.rs`

**Interfaces:**
- Consumes: `enqueue_outbox_tx` from `commands/sync/mod.rs` (already `pub`, used by every other entity's create/update command — e.g. `commands/categories.rs`).
- Produces: `do_create_user(local: &SqlitePool, username: String, pin: String, name: String, role: String, active: bool) -> Result<User, String>` and `do_update_user(local: &SqlitePool, id: String, name: String, role: String, active: bool) -> Result<User, String>` — both signatures changed from Task 2's predecessor (no more `remote: &PgPool` parameter). Task 4 relies on the outbox rows these enqueue having `table_name = "users"`, `op = "upsert"`, and a payload shaped `{username, name, role, active, pinHash, updatedAt}` for create, or `{name, role, active, updatedAt}` only for update (no `username`/`pinHash` — see Step 4 below).

- [ ] **Step 1: Write the failing tests**

Replace `src-tauri/src/commands/users_test.rs`'s entire contents:

```rust
#![cfg(test)]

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

#[tokio::test]
async fn create_user_writes_locally_and_enqueues_an_outbox_entry_with_zero_postgres_involvement() {
    let local = setup_test_db().await;

    let created = do_create_user(
        &local,
        "offline-admin".to_string(),
        "4821".to_string(),
        "Offline Admin".to_string(),
        "admin".to_string(),
        true,
    )
    .await
    .unwrap();

    assert_eq!(created.name, "Offline Admin");
    assert_eq!(created.role, "admin");
    assert!(created.active);

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().any(|u| u.id == created.id && u.name == "Offline Admin"));

    let (table_name, op, entity_id, payload_json): (String, String, String, String) = sqlx::query_as(
        "SELECT table_name, op, entity_id, payload_json FROM outbox WHERE entity_id = ?",
    )
    .bind(&created.id)
    .fetch_one(&local)
    .await
    .unwrap();
    assert_eq!(table_name, "users");
    assert_eq!(op, "upsert");
    assert_eq!(entity_id, created.id);
    let payload: serde_json::Value = serde_json::from_str(&payload_json).unwrap();
    assert_eq!(payload["username"], "offline-admin");
    assert_eq!(payload["name"], "Offline Admin");
    assert_eq!(payload["role"], "admin");
    assert_eq!(payload["active"], true);
    assert!(payload["pinHash"].as_str().unwrap().starts_with("$argon2"));
}

#[tokio::test]
async fn create_user_rejects_a_duplicate_username_locally_without_touching_the_outbox() {
    let local = setup_test_db().await;

    do_create_user(&local, "dupe".to_string(), "1111".to_string(), "First".to_string(), "cashier".to_string(), true)
        .await
        .unwrap();

    let result = do_create_user(&local, "dupe".to_string(), "2222".to_string(), "Second".to_string(), "cashier".to_string(), true).await;
    assert!(result.is_err());

    let local_users = do_list_users(&local).await.unwrap();
    assert_eq!(local_users.iter().filter(|u| u.name == "First" || u.name == "Second").count(), 1);

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
    assert_eq!(count, 1, "the rejected duplicate must not enqueue a second outbox entry");
}

#[tokio::test]
async fn update_user_rejects_an_unknown_id() {
    let local = setup_test_db().await;

    let result = do_update_user(&local, uuid::Uuid::new_v4().to_string(), "Ghost".to_string(), "cashier".to_string(), true).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn update_user_changes_role_and_active_locally_and_enqueues_an_outbox_entry() {
    let local = setup_test_db().await;
    let created = do_create_user(&local, "update-target".to_string(), "3333".to_string(), "Original Name".to_string(), "cashier".to_string(), true)
        .await
        .unwrap();

    let updated = do_update_user(&local, created.id.clone(), "Renamed".to_string(), "admin".to_string(), false)
        .await
        .unwrap();

    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.role, "admin");
    assert!(!updated.active);

    let local_users = do_list_users(&local).await.unwrap();
    let local_row = local_users.iter().find(|u| u.id == created.id).unwrap();
    assert_eq!(local_row.role, "admin");
    assert!(!local_row.active);

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE entity_id = ?")
        .bind(&created.id)
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(count, 2, "one outbox entry from create, one from this update");
}

#[tokio::test]
async fn create_user_rejects_a_pin_that_isnt_4_digits() {
    let local = setup_test_db().await;

    let too_short = do_create_user(&local, "bad-pin".to_string(), "12".to_string(), "Too Short".to_string(), "cashier".to_string(), true).await;
    assert!(too_short.is_err());
    assert_eq!(too_short.unwrap_err(), "PIN must be 4 digits");

    let non_numeric = do_create_user(&local, "bad-pin".to_string(), "12ab".to_string(), "Not Numeric".to_string(), "cashier".to_string(), true).await;
    assert!(non_numeric.is_err());
    assert_eq!(non_numeric.unwrap_err(), "PIN must be 4 digits");

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().all(|u| u.name != "Too Short" && u.name != "Not Numeric"));

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
    assert_eq!(count, 0, "no outbox entry for a rejected PIN");
}

#[tokio::test]
async fn create_user_normalizes_username_to_lowercase_and_enforces_case_insensitive_uniqueness() {
    let local = setup_test_db().await;

    let created = do_create_user(&local, "Case-Test".to_string(), "4444".to_string(), "Case Test".to_string(), "cashier".to_string(), true)
        .await
        .unwrap();

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().any(|u| u.id == created.id));

    let duplicate_result = do_create_user(&local, "CASE-TEST".to_string(), "5555".to_string(), "Case Test Duplicate".to_string(), "cashier".to_string(), true).await;
    assert!(duplicate_result.is_err(), "a different-case version of an existing username must be rejected as a duplicate");
}

#[tokio::test]
async fn create_user_rejects_an_empty_or_whitespace_only_username() {
    let local = setup_test_db().await;

    let empty_result = do_create_user(&local, "".to_string(), "1234".to_string(), "Empty".to_string(), "cashier".to_string(), true).await;
    assert!(empty_result.is_err());
    assert_eq!(empty_result.unwrap_err(), "username must not be empty");

    let whitespace_result = do_create_user(&local, "   ".to_string(), "5678".to_string(), "Whitespace".to_string(), "cashier".to_string(), true).await;
    assert!(whitespace_result.is_err());
    assert_eq!(whitespace_result.unwrap_err(), "username must not be empty");

    let local_users = do_list_users(&local).await.unwrap();
    assert!(local_users.iter().all(|u| u.name != "Empty" && u.name != "Whitespace"));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd src-tauri && cargo test --lib commands::users::tests`
Expected: FAIL to compile — `do_create_user`/`do_update_user` still require a `remote: &PgPool` first argument.

- [ ] **Step 3: Rewrite `users.rs`**

Replace `src-tauri/src/commands/users.rs`'s entire contents:

```rust
use crate::auth::{require_admin, SessionState};
use crate::commands::sync::enqueue_outbox_tx;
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
pub async fn list_users(pool: State<'_, SqlitePool>, session: State<'_, SessionState>) -> Result<Vec<User>, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_list_users(pool.inner()).await
}

pub(crate) async fn do_create_user(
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
    let existing: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
        .bind(&username)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    if existing.is_some() {
        return Err(format!("a user with username {username:?} already exists"));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let pin_hash = crate::auth::hash_pin(&pin)?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = local.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO users (id, username, name, role, active, pin_hash, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id).bind(&username).bind(&name).bind(&role).bind(active).bind(&pin_hash).bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = serde_json::json!({
        "username": username, "name": name, "role": role, "active": active,
        "pinHash": pin_hash, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "users", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    Ok(User { id, name, role, active })
}

pub(crate) async fn do_update_user(
    local: &SqlitePool,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    let existing: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE id = ?")
        .bind(&id)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    existing.ok_or_else(|| format!("unknown user {id}"))?;

    let updated_at = chrono::Utc::now().to_rfc3339();
    let mut tx = local.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE users SET name = ?, role = ?, active = ?, updated_at = ? WHERE id = ?")
        .bind(&name).bind(&role).bind(active).bind(&updated_at).bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    // No username/pinHash in this payload -- an update never changes either
    // (this app has no "rename user"/"reset PIN" UI yet), so push_users_upsert
    // (Task 4) must treat a payload missing these keys as "leave them
    // unchanged on the Postgres row," not as an error.
    let payload = serde_json::json!({ "name": name, "role": role, "active": active, "updatedAt": updated_at });
    enqueue_outbox_tx(&mut tx, "users", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    Ok(User { id, name, role, active })
}

#[tauri::command]
pub async fn create_user(
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    // First-run bootstrap (Task 7) calls this before any session exists at
    // all -- only enforce require_admin once a session is already present.
    if session.0.lock().unwrap().is_some() {
        require_admin(session.0.lock().unwrap().as_ref())?;
    }
    do_create_user(local.inner(), username, pin, name, role, active).await
}

#[tauri::command]
pub async fn update_user(
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_update_user(local.inner(), id, name, role, active).await
}

#[cfg(test)]
#[path = "users_test.rs"]
mod tests;
```

**Note on the `create_user` wrapper's conditional admin check**: this mirrors the exact pattern the design doc's `save_remote_database_url` (Task 6) also uses, and exists because Task 7's first-run screen creates the very first admin before any session/login has ever happened on that device — there is nothing to gate against yet. Every *other* call site (the real "add a cashier" flow from Settings) always has a live admin session, so `require_admin` still applies there.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test --lib commands::users::tests`
Expected: PASS (9 tests)

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/users.rs src-tauri/src/commands/users_test.rs
git commit -m "feat(desktop): make create_user/update_user local-first + outbox, matching every other entity"
```

---

### Task 4: `push_users_upsert` and extended `pull_users`

**Files:**
- Modify: `src-tauri/src/commands/sync/users.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`
- Modify: `src-tauri/src/commands/sync/users_test.rs`

**Interfaces:**
- Consumes: outbox rows with `table_name = "users"`, `op = "upsert"` (Task 3's `enqueue_outbox_tx` calls).
- Produces: `pub(super) async fn push_users_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String>` — wired into `do_drain_and_push`'s dispatch table in `sync/mod.rs`.

- [ ] **Step 1: Write the failing tests**

Add to `src-tauri/src/commands/sync/users_test.rs` (keep the existing `pull_and_apply_brings_a_remote_only_user_into_local_sqlite` test as-is, add these after it):

```rust
use super::push_users_upsert;

#[tokio::test]
async fn push_users_upsert_creates_the_remote_row_with_username_and_pin_hash() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    let id = uuid::Uuid::new_v4().to_string();
    cleanup_user(&remote, &id).await;

    let payload = serde_json::json!({
        "username": "push-test-user", "name": "Push Test", "role": "cashier",
        "active": true, "pinHash": "$argon2id$fake$hash", "updatedAt": "2026-01-01T00:00:00Z",
    });

    push_users_upsert(&remote, &id, &payload).await.unwrap();

    let (username, name, role, active, pin_hash): (String, String, String, bool, String) =
        sqlx::query_as("SELECT username, name, role, active, pin_hash FROM users WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(username, "push-test-user");
    assert_eq!(name, "Push Test");
    assert_eq!(role, "cashier");
    assert!(active);
    assert_eq!(pin_hash, "$argon2id$fake$hash");

    cleanup_user(&remote, &id).await;
}

#[tokio::test]
async fn push_users_upsert_on_an_existing_row_without_username_or_pin_hash_leaves_them_unchanged() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    let id = insert_test_user(&remote, "push-update-test").await;

    // An update payload (Task 3's do_update_user shape): no username/pinHash keys at all.
    let payload = serde_json::json!({ "name": "Renamed", "role": "admin", "active": false, "updatedAt": "2026-01-02T00:00:00Z" });

    push_users_upsert(&remote, &id, &payload).await.unwrap();

    let (username, name, role, active): (String, String, String, bool) =
        sqlx::query_as("SELECT username, name, role, active FROM users WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(username, "push-update-test", "username must be untouched by an update payload that omits it");
    assert_eq!(name, "Renamed");
    assert_eq!(role, "admin");
    assert!(!active);

    cleanup_user(&remote, &id).await;
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd src-tauri && cargo test --lib push_users_upsert`
Expected: FAIL to compile — `push_users_upsert` doesn't exist yet.

- [ ] **Step 3: Add `push_users_upsert` and extend `pull_users` in `sync/users.rs`**

In `src-tauri/src/commands/sync/users.rs`, add `push_users_upsert` (before `pull_users`):

```rust
// Unlike every other push_*_upsert in this codebase, username/pinHash are
// OPTIONAL in the payload: do_create_user's outbox entry includes both, but
// do_update_user's never does (this app has no rename-user/reset-PIN flow
// yet, so an update never touches either) -- COALESCE keeps the existing
// Postgres value when the key is absent, rather than requiring every
// updater to always know and resend both.
pub(super) async fn push_users_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let role = payload["role"].as_str().ok_or_else(|| "outbox payload missing role".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;
    let username = payload["username"].as_str();
    let pin_hash = payload["pinHash"].as_str();

    sqlx::query(
        "INSERT INTO users (id, username, pin_hash, name, role, active, updated_at)
         VALUES ($1::uuid, $2, $3, $4, $5, $6, $7::timestamptz)
         ON CONFLICT (id) DO UPDATE SET
           username = COALESCE($2, users.username), pin_hash = COALESCE($3, users.pin_hash),
           name = excluded.name, role = excluded.role, active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id).bind(username).bind(pin_hash).bind(name).bind(role).bind(active).bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

Update `pull_users`'s `UserPullRow` struct and both queries to include `username`/`pin_hash`:

```rust
#[derive(Debug, sqlx::FromRow)]
struct UserPullRow {
    id: String,
    username: Option<String>,
    pin_hash: Option<String>,
    name: String,
    role: String,
    active: bool,
    updated_at: DateTime<Utc>,
}
```

Change the `SELECT` (inside `pull_users`) from `"SELECT id::text, name, role, active, updated_at FROM users WHERE updated_at > $1 ORDER BY updated_at"` to `"SELECT id::text, username, pin_hash, name, role, active, updated_at FROM users WHERE updated_at > $1 ORDER BY updated_at"`, and change the local `INSERT ... ON CONFLICT` (later in the same function) from:

```rust
        sqlx::query(
            "INSERT INTO users (id, name, role, active, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, role = excluded.role,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.name)
        .bind(&row.role)
```

to:

```rust
        sqlx::query(
            "INSERT INTO users (id, username, pin_hash, name, role, active, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET username = excluded.username, pin_hash = excluded.pin_hash,
               name = excluded.name, role = excluded.role, active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.username)
        .bind(&row.pin_hash)
        .bind(&row.name)
        .bind(&row.role)
```

(keep the rest of that query's existing `.bind(row.active).bind(row.updated_at.to_rfc3339()).execute(...)` tail unchanged — only the two lines shown above change).

- [ ] **Step 4: Wire `push_users_upsert` into the dispatch table**

In `src-tauri/src/commands/sync/mod.rs`, in `do_drain_and_push`'s `match (entry.table_name.as_str(), entry.op.as_str())` block, add (anywhere among the existing arms, e.g. right after the `("purchases", "upsert")` line):

```rust
            ("users", "upsert") => users::push_users_upsert(remote, &entry.entity_id, &payload).await,
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test --lib push_users_upsert pull_and_apply_brings_a_remote_only_user`
Expected: PASS (3 tests: the 2 new push tests + the existing pull test, which must still pass unmodified since it only asserted `name`/`role`/`active`, none of which changed shape)

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sync/users.rs src-tauri/src/commands/sync/mod.rs src-tauri/src/commands/sync/users_test.rs
git commit -m "feat(desktop): add push_users_upsert, extend pull_users with username/pin_hash"
```

---

### Task 5: App never panics on missing/unreachable Postgres

**Files:**
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `RemotePool`, `do_get_remote_database_url` (Task 1), the rewritten `login` (Task 2).
- Produces: `pull_and_apply`/`drain_and_push` command wrappers now take `State<'_, RemotePool>` instead of `State<'_, PgPool>`, returning `Ok(0)` when nothing is configured. Every other command in `lib.rs`'s `generate_handler!` list that currently takes `remote: State<'_, PgPool>` needs the same signature change — see Step 3.

This task has no new unit tests of its own (there's no practical way to unit-test `.setup()`'s panic-vs-no-panic behavior without actually launching the app, which the e2e suite in Task 9 does). Verification here is: it compiles, the existing suite still passes, and a manual launch with `DATABASE_URL` unset doesn't crash (Step 5).

- [ ] **Step 1: Update `lib.rs`'s `.setup()`**

In `src-tauri/src/lib.rs`, replace the `.setup()` closure's body:

```rust
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::block_on(async move {
                let local_pool = db::init_local_pool(&handle)
                    .await
                    .expect("failed to initialize local sqlite database");
                handle.manage(local_pool.clone());

                let database_url = config::load_config()
                    .database_url
                    .or(db::do_get_remote_database_url(&local_pool).await.unwrap_or(None));

                let remote_pool = match database_url {
                    Some(url) => db::init_remote_pool(&url).await.ok(),
                    None => None,
                };
                handle.manage(db::RemotePool(std::sync::Mutex::new(remote_pool)));

                handle.manage(auth::SessionState(std::sync::Mutex::new(None)));
            });
            Ok(())
        })
```

- [ ] **Step 2: Find every command currently taking `remote: State<'_, PgPool>` directly**

Run: `grep -rn "State<'_, PgPool>" src-tauri/src/commands/`
This should now show only `sync/mod.rs`'s `drain_and_push`/`pull_and_apply` (Task 2 and Task 3 already removed `PgPool` from `login`/`create_user`/`update_user` in prior tasks). If anything else appears, it's a command this plan hasn't accounted for — stop and report it rather than guessing at the fix, since Global Constraints requires every remote-touching command to go through `RemotePool`, not a bare pool.

- [ ] **Step 3: Update `pull_and_apply`/`drain_and_push`**

In `src-tauri/src/commands/sync/mod.rs`, replace both command wrappers:

```rust
#[tauri::command]
pub async fn drain_and_push(local: State<'_, SqlitePool>, remote: State<'_, crate::db::RemotePool>) -> Result<usize, String> {
    let pool = remote.0.lock().unwrap().clone();
    let Some(pool) = pool else { return Ok(0) };
    do_drain_and_push(local.inner(), &pool).await
}

#[tauri::command]
pub async fn pull_and_apply(local: State<'_, SqlitePool>, remote: State<'_, crate::db::RemotePool>) -> Result<usize, String> {
    let pool = remote.0.lock().unwrap().clone();
    let Some(pool) = pool else { return Ok(0) };
    do_pull_and_apply(local.inner(), &pool).await
}
```

- [ ] **Step 4: Build and run the full test suite**

Run: `cd src-tauri && cargo build --lib`
Expected: clean build, no errors.

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass (reseed with `cargo run --bin seed` first if a prior run of this suite wiped the shared `users` table — this project's own established gotcha).

- [ ] **Step 5: Manually verify the app launches with no `DATABASE_URL`**

Run: `mv src-tauri/.env src-tauri/.env.bak && cd src-tauri && cargo tauri dev` (or `npm run desktop:dev` from the repo root — check which script this project actually uses via `cat package.json | grep desktop`)
Expected: the app window opens and shows the login screen (or, once Task 7 lands, the first-run screen) — it must NOT crash, panic, or fail to open a window. Stop the dev process, then run `mv src-tauri/.env.bak src-tauri/.env` to restore the dev environment before continuing.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/lib.rs src-tauri/src/commands/sync/mod.rs
git commit -m "feat(desktop): never panic on startup when DATABASE_URL is missing or unreachable"
```

---

### Task 6: `save_remote_database_url` command

**Files:**
- Create: `src-tauri/src/commands/remote_config.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`
- Test: `src-tauri/src/commands/remote_config_test.rs`

**Interfaces:**
- Consumes: `RemotePool`, `do_get_remote_database_url`/`do_save_remote_database_url_raw` (Task 1), `db::init_remote_pool` (existing).
- Produces: `#[tauri::command] pub async fn save_remote_database_url(...) -> Result<(), String>`, `#[tauri::command] pub async fn get_remote_connection_status(...) -> Result<RemoteConnectionStatus, String>` (Task 7/8's frontend need to know whether a URL is already configured/reachable, without leaking the URL itself back to the frontend — see Step 3), and `#[tauri::command] pub async fn has_any_local_users(...) -> Result<bool, String>` plus its inner `do_has_any_local_users(local: &SqlitePool) -> Result<bool, String>` — Task 7's first-run gate calls this to decide whether to show the setup screen. It's deliberately **not** `require_admin`-gated (unlike every other command in this file): Task 7 must call it before any session exists at all, so it can only ever answer "is the local users table empty," never anything sensitive.

- [ ] **Step 1: Write the failing tests**

Create `src-tauri/src/commands/remote_config_test.rs`:

```rust
#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn do_save_remote_database_url_rejects_an_unreachable_url_and_changes_nothing() {
    let local = setup_test_db().await;

    let result = do_save_remote_database_url(
        &local,
        &crate::db::RemotePool(std::sync::Mutex::new(None)),
        Some("postgres://nobody:nothing@localhost:1/does-not-exist"),
    )
    .await;

    assert!(result.is_err());
    assert_eq!(crate::db::do_get_remote_database_url(&local).await.unwrap(), None);
}

#[tokio::test]
async fn do_save_remote_database_url_accepts_none_and_clears_the_live_pool() {
    let local = setup_test_db().await;
    let remote_state = crate::db::RemotePool(std::sync::Mutex::new(None));

    // Seed a persisted value first, so clearing it is a real assertion.
    crate::db::do_save_remote_database_url_raw(&local, Some("postgres://placeholder")).await.unwrap();

    do_save_remote_database_url(&local, &remote_state, None).await.unwrap();

    assert_eq!(crate::db::do_get_remote_database_url(&local).await.unwrap(), None);
    assert!(remote_state.0.lock().unwrap().is_none());
}

#[tokio::test]
async fn has_any_local_users_reflects_the_local_users_table() {
    let local = setup_test_db().await;

    assert!(!do_has_any_local_users(&local).await.unwrap());

    sqlx::query(
        "INSERT INTO users (id, name, role, active, updated_at) VALUES ('u1', 'Alice', 'admin', 1, '2026-01-01T00:00:00Z')",
    )
    .execute(&local)
    .await
    .unwrap();

    assert!(do_has_any_local_users(&local).await.unwrap());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd src-tauri && cargo test --lib remote_config`
Expected: FAIL to compile — the module doesn't exist yet.

- [ ] **Step 3: Create `remote_config.rs`**

Create `src-tauri/src/commands/remote_config.rs`:

```rust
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
    // First-run (Task 7) calls this before any session exists.
    if session.0.lock().unwrap().is_some() {
        require_admin(session.0.lock().unwrap().as_ref())?;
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
```

(`configured`/`connected` are identical right now because `RemotePool` only ever holds `Some(pool)` after a successful connection test in `do_save_remote_database_url` — there's no "configured but currently down" state yet, since `init_remote_pool`'s connection attempt happens synchronously at save time, not lazily. That's an intentional scope boundary: this task delivers "configure it, with a pass/fail test at save time," not "detect a later disconnection while the app is running." A future task could add periodic health-checking if that's ever needed.)

- [ ] **Step 4: Register the new module**

In `src-tauri/src/commands/mod.rs`, add (alongside the existing `pub mod` lines for `reports`, `purchases`, `settings`, etc.):

```rust
pub mod remote_config;
```

- [ ] **Step 5: Register the three new commands**

In `src-tauri/src/lib.rs`'s `tauri::generate_handler![...]` list, add:

```rust
            commands::remote_config::save_remote_database_url,
            commands::remote_config::get_remote_connection_status,
            commands::remote_config::has_any_local_users,
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test --lib remote_config`
Expected: PASS (3 tests)

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/commands/remote_config.rs src-tauri/src/commands/remote_config_test.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): add save_remote_database_url and get_remote_connection_status commands"
```

---

### Task 7: Frontend first-run setup screen

**Files:**
- Create: `src/data/repositories/remoteConfig.ts`
- Create: `src/auth/FirstRunSetup.tsx`
- Modify: `src/app/App.tsx`
- Test: `src/auth/FirstRunSetup.test.tsx`

**Interfaces:**
- Consumes: `save_remote_database_url`/`get_remote_connection_status` (Task 6), `usersRepo.createWithAuth` (existing, `src/data/repositories/users.ts:61`), `UserFormDialog`'s field shape (existing, `src/features/settings/UserFormDialog.tsx` — not reused as a component directly here since it's a `Dialog`, not a full-page form, but its `newUserSchema`/field set is the reference).
- Produces: `remoteConfigRepo.save(url: string | null): Promise<void>`, `remoteConfigRepo.getStatus(): Promise<{configured: boolean, connected: boolean}>` from `remoteConfig.ts`. `FirstRunSetup` component from `FirstRunSetup.tsx`.

- [ ] **Step 1: Create the repository wrapper**

Create `src/data/repositories/remoteConfig.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";

export interface RemoteConnectionStatus {
  configured: boolean;
  connected: boolean;
}

export const remoteConfigRepo = {
  async save(url: string | null): Promise<void> {
    await invoke("save_remote_database_url", { url });
  },
  async getStatus(): Promise<RemoteConnectionStatus> {
    return invoke<RemoteConnectionStatus>("get_remote_connection_status");
  },
};
```

- [ ] **Step 2: Write the failing test**

Create `src/auth/FirstRunSetup.test.tsx`:

```tsx
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FirstRunSetup } from "./FirstRunSetup";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

describe("FirstRunSetup", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("skipping goes straight to the first-admin form, with zero connection attempt", async () => {
    const onComplete = vi.fn();
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={onComplete} />);

    await user.click(screen.getByRole("button", { name: /skip/i }));

    expect(screen.getByLabelText("Username")).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("save_remote_database_url", expect.anything());
  });

  it("entering a connection string tests it before proceeding, and surfaces a failure inline", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_remote_database_url") return Promise.reject(new Error("could not connect: timed out"));
      return Promise.resolve(undefined);
    });
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={vi.fn()} />);

    await user.type(screen.getByLabelText(/connection string/i), "postgres://bad");
    await user.click(screen.getByRole("button", { name: /connect/i }));

    expect(await screen.findByText(/could not connect/i)).toBeInTheDocument();
    expect(screen.queryByLabelText("Username")).not.toBeInTheDocument();
  });

  it("a successful connection proceeds to the first-admin form", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_remote_database_url") return Promise.resolve(undefined);
      return Promise.resolve(undefined);
    });
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={vi.fn()} />);

    await user.type(screen.getByLabelText(/connection string/i), "postgres://good");
    await user.click(screen.getByRole("button", { name: /connect/i }));

    await waitFor(() => expect(screen.getByLabelText("Username")).toBeInTheDocument());
  });

  it("creating the first admin calls create_user and then onComplete", async () => {
    invokeMock.mockImplementation((cmd: string) => Promise.resolve(cmd === "create_user" ? { id: "1", name: "Admin", role: "admin", active: true } : undefined));
    const onComplete = vi.fn();
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={onComplete} />);

    await user.click(screen.getByRole("button", { name: /skip/i }));
    await user.type(screen.getByLabelText("Name"), "Store Admin");
    await user.type(screen.getByLabelText("Username"), "admin");
    // PinInput's exact interaction pattern -- check src/components/ui/pin-input.tsx
    // or an existing test that fills it (e.g. UserFormDialog's own test file,
    // if one exists) for the correct userEvent sequence rather than guessing.
    await user.type(screen.getByLabelText("PIN"), "1234");
    await user.click(screen.getByRole("button", { name: /create/i }));

    await waitFor(() => expect(onComplete).toHaveBeenCalled());
    expect(invokeMock).toHaveBeenCalledWith("create_user", expect.objectContaining({ username: "admin", pin: "1234", name: "Store Admin" }));
  });
});
```

- [ ] **Step 3: Run the test to verify it fails**

Run: `npx vitest run src/auth/FirstRunSetup.test.tsx`
Expected: FAIL — `Failed to resolve import "./FirstRunSetup"`

- [ ] **Step 4: Create `FirstRunSetup.tsx`**

Create `src/auth/FirstRunSetup.tsx`:

```tsx
import { useState } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PinInput } from "@/components/ui/pin-input";
import { branding } from "@/config/branding";
import { remoteConfigRepo } from "@/data/repositories/remoteConfig";
import { usersRepo } from "@/data/repositories/users";

const firstAdminSchema = z.object({
  name: z.string().min(1, "Required"),
  username: z.string().min(1, "Required"),
  pin: z.string().regex(/^\d{4}$/, "PIN must be 4 digits"),
});
type FirstAdminForm = z.infer<typeof firstAdminSchema>;

export function FirstRunSetup({ onComplete }: { onComplete: () => void }) {
  const [step, setStep] = useState<"connection" | "admin">("connection");
  const [connectionUrl, setConnectionUrl] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [connectionError, setConnectionError] = useState("");

  const form = useForm<FirstAdminForm>({
    resolver: zodResolver(firstAdminSchema),
    defaultValues: { name: "", username: "", pin: "" },
  });
  const err = form.formState.errors;

  async function handleConnect() {
    setConnecting(true);
    setConnectionError("");
    try {
      await remoteConfigRepo.save(connectionUrl);
      setStep("admin");
    } catch (e) {
      setConnectionError(e instanceof Error ? e.message : "Could not connect");
    } finally {
      setConnecting(false);
    }
  }

  function handleSkip() {
    setStep("admin");
  }

  async function onSubmit(data: FirstAdminForm) {
    await usersRepo.createWithAuth(data.username, data.pin, { name: data.name, role: "admin", active: true });
    onComplete();
  }

  if (step === "connection") {
    return (
      <div className="flex min-h-screen items-center justify-center bg-background">
        <div className="w-96 space-y-4 rounded-lg border bg-card p-6 shadow">
          <h1 className="text-xl font-bold">Welcome to {branding.appName}</h1>
          <p className="text-sm text-muted-foreground">
            Connect to a cloud database to sync with other devices, or skip to use this device on its own.
          </p>
          <div>
            <Label htmlFor="connectionUrl">Connection string</Label>
            <Input
              id="connectionUrl"
              value={connectionUrl}
              onChange={(e) => setConnectionUrl(e.target.value)}
              placeholder="postgres://user:password@host:5432/dbname"
            />
          </div>
          {connectionError && <p className="text-sm text-destructive">{connectionError}</p>}
          <div className="flex gap-2">
            <Button variant="outline" className="flex-1" onClick={handleSkip} disabled={connecting}>
              Skip — work offline
            </Button>
            <Button className="flex-1" onClick={handleConnect} disabled={connecting || !connectionUrl}>
              {connecting ? "Connecting…" : "Connect"}
            </Button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-background">
      <form onSubmit={form.handleSubmit(onSubmit)} className="w-80 space-y-4 rounded-lg border bg-card p-6 shadow">
        <h1 className="text-xl font-bold">Create the first admin account</h1>
        <div>
          <Label htmlFor="firstAdminName">Name</Label>
          <Input id="firstAdminName" {...form.register("name")} />
          {err.name && <p className="text-sm text-destructive">{err.name.message}</p>}
        </div>
        <div>
          <Label htmlFor="firstAdminUsername">Username</Label>
          <Input id="firstAdminUsername" {...form.register("username")} />
          {err.username && <p className="text-sm text-destructive">{err.username.message}</p>}
        </div>
        <div>
          <Label htmlFor="firstAdminPin">PIN</Label>
          <Controller
            name="pin"
            control={form.control}
            render={({ field }) => <PinInput id="firstAdminPin" value={field.value} onChange={field.onChange} />}
          />
          {err.pin && <p className="text-sm text-destructive">{err.pin.message}</p>}
        </div>
        <Button type="submit" className="w-full" disabled={form.formState.isSubmitting}>
          Create admin account
        </Button>
      </form>
    </div>
  );
}
```

- [ ] **Step 5: Run the test — investigate `PinInput`'s real interaction pattern if the last test fails**

Run: `npx vitest run src/auth/FirstRunSetup.test.tsx`

If the first three tests pass but `"creating the first admin calls create_user and then onComplete"` fails specifically on the PIN step, read `src/components/ui/pin-input.tsx` and/or `src/features/settings/UserFormDialog.test.tsx` (if it exists — check with `find src/features/settings -iname "UserFormDialog.test.tsx"`) for the actual working `userEvent` sequence used elsewhere in this codebase to fill a `PinInput`, and use that same sequence here instead of a plain `user.type(screen.getByLabelText("PIN"), "1234")` if it turns out `PinInput` needs per-digit-box interaction rather than a single text input.

Expected once fixed: PASS (4 tests)

- [ ] **Step 6: Wire the first-run gate into `App.tsx`**

`has_any_local_users` already exists from Task 6 (deliberately unauthenticated, exactly for this purpose — `list_users` can't be called here since it's `require_admin`-gated and no session exists yet). In `src/app/App.tsx`, add the imports (`useEffect` is already imported; add `useState` to that same import line rather than a separate one):

```tsx
import { useEffect, useState } from "react";
import { FirstRunSetup } from "@/auth/FirstRunSetup";
import { invoke } from "@tauri-apps/api/core";
```

Add a new hook (near `SyncLifecycle`):

```tsx
function useFirstRunCheck(): "loading" | "needed" | "not-needed" {
  const [state, setState] = useState<"loading" | "needed" | "not-needed">("loading");
  useEffect(() => {
    invoke<boolean>("has_any_local_users")
      .then((hasUsers) => setState(hasUsers ? "not-needed" : "needed"))
      // Fail open to the normal login screen rather than trapping the user
      // behind an error if this one check itself fails for some reason.
      .catch(() => setState("not-needed"));
  }, []);
  return state;
}
```

And in `App()`'s render, gate on it before `RouterProvider`:

```tsx
export function App() {
  const firstRun = useFirstRunCheck();

  if (firstRun === "loading") return null;
  if (firstRun === "needed") {
    return (
      <ThemeProvider>
        <FirstRunSetup onComplete={() => window.location.reload()} />
      </ThemeProvider>
    );
  }

  return (
    <ThemeProvider>
      <QueryClientProvider client={queryClient}>
        <AuthProvider>
          <SyncLifecycle />
          <RouterProvider router={router} />
        </AuthProvider>
      </QueryClientProvider>
    </ThemeProvider>
  );
}
```

(`window.location.reload()` on completion is deliberately simple: after the first admin is created, a full reload re-runs `useFirstRunCheck`, which now finds a user and proceeds straight to the normal login screen — no separate "now log in" transition state to build and test.)

- [ ] **Step 7: Run the full frontend test suite**

Run: `npx vitest run`
Expected: all tests pass, including `App.test.tsx` — if any of its tests now fail because `has_any_local_users` isn't mocked in its `invokeMock.mockImplementation`, add `if (cmd === "has_any_local_users") return Promise.resolve(true);` to each failing test's mock implementation (every existing `App.test.tsx` scenario assumes a user already exists, so this should always resolve `true` there).

- [ ] **Step 8: Commit**

```bash
git add src/data/repositories/remoteConfig.ts src/auth/FirstRunSetup.tsx src/auth/FirstRunSetup.test.tsx src/app/App.tsx src-tauri/src/commands/remote_config.rs src-tauri/src/commands/remote_config_test.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): add first-run setup screen (connect or skip, then create first admin)"
```

---

### Task 8: Settings UI to change the connection later

**Files:**
- Modify: `src/features/settings/SettingsPage.tsx`
- Create: `src/features/settings/SyncTab.tsx`
- Test: `src/features/settings/SyncTab.test.tsx`

**Interfaces:**
- Consumes: `remoteConfigRepo` (Task 7).

- [ ] **Step 1: Write the failing test**

Create `src/features/settings/SyncTab.test.tsx`:

```tsx
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SyncTab } from "./SyncTab";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

describe("SyncTab", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("shows not-configured status and lets an admin add a connection", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remote_connection_status") return Promise.resolve({ configured: false, connected: false });
      if (cmd === "save_remote_database_url") return Promise.resolve(undefined);
      return Promise.resolve(undefined);
    });
    const user = userEvent.setup();
    render(<SyncTab />);

    expect(await screen.findByText(/not connected/i)).toBeInTheDocument();

    await user.type(screen.getByLabelText(/connection string/i), "postgres://new-connection");
    await user.click(screen.getByRole("button", { name: /save/i }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("save_remote_database_url", { url: "postgres://new-connection" }),
    );
  });

  it("shows connected status when already configured", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remote_connection_status") return Promise.resolve({ configured: true, connected: true });
      return Promise.resolve(undefined);
    });
    render(<SyncTab />);

    expect(await screen.findByText(/connected/i)).toBeInTheDocument();
  });
});
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/features/settings/SyncTab.test.tsx`
Expected: FAIL — `Failed to resolve import "./SyncTab"`

- [ ] **Step 3: Create `SyncTab.tsx`**

Create `src/features/settings/SyncTab.tsx`:

```tsx
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { remoteConfigRepo } from "@/data/repositories/remoteConfig";

export function SyncTab() {
  const qc = useQueryClient();
  const [url, setUrl] = useState("");
  const [saving, setSaving] = useState(false);

  const statusQuery = useQuery({
    queryKey: ["remote-connection-status"],
    queryFn: () => remoteConfigRepo.getStatus(),
    staleTime: 0,
    refetchOnMount: "always",
  });

  async function handleSave() {
    setSaving(true);
    try {
      await remoteConfigRepo.save(url || null);
      toast.success("Connection saved");
      setUrl("");
      void qc.invalidateQueries({ queryKey: ["remote-connection-status"] });
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Could not connect");
    } finally {
      setSaving(false);
    }
  }

  const status = statusQuery.data;

  return (
    <div className="space-y-4">
      <p className="text-sm font-medium">
        {status?.connected ? "Connected to cloud database" : "Not connected — this device is working offline-only"}
      </p>
      <div>
        <Label htmlFor="syncConnectionUrl">Connection string</Label>
        <Input
          id="syncConnectionUrl"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          placeholder="postgres://user:password@host:5432/dbname"
        />
      </div>
      <Button onClick={handleSave} disabled={saving || !url}>
        {saving ? "Saving…" : "Save"}
      </Button>
    </div>
  );
}
```

- [ ] **Step 4: Run the test to verify it passes**

Run: `npx vitest run src/features/settings/SyncTab.test.tsx`
Expected: PASS (2 tests)

- [ ] **Step 5: Add the Sync tab to SettingsPage**

In `src/features/settings/SettingsPage.tsx`, add the import:

```tsx
import { SyncTab } from "./SyncTab";
```

Add a new `TabsTrigger` after the existing `"appearance"` one (from the sidebar/theming work merged earlier):

```tsx
<TabsTrigger value="sync">Sync</TabsTrigger>
```

Add a new `TabsContent` after the existing `"appearance"` one:

```tsx
<TabsContent value="sync">
  <SyncTab />
</TabsContent>
```

- [ ] **Step 6: Run the full frontend suite**

Run: `npx vitest run`
Expected: all tests pass.

- [ ] **Step 7: Commit**

```bash
git add src/features/settings/SyncTab.tsx src/features/settings/SyncTab.test.tsx src/features/settings/SettingsPage.tsx
git commit -m "feat(desktop): add Sync tab to Settings for changing the cloud connection later"
```

---

### Task 9: E2e verification — the offline-first proof and full regression check

**Files:**
- Create: `e2e/specs/10-offline-first-setup.spec.ts`

**Interfaces:**
- Consumes: everything from Tasks 1-8, running against the real compiled app.

- [ ] **Step 1: No new e2e spec — here's why, before you second-guess this while implementing**

A true "relaunch the app with no `DATABASE_URL` at all, see the first-run screen, skip, create the first admin, log in" e2e spec is NOT part of this task, deliberately. `e2e/global-setup.ts` launches ONE app process that all 9 existing specs share, with `DATABASE_URL` fixed at that process's spawn time (read from `src-tauri/.env` via `dotenvy::dotenv()`). A 10th spec running against that same already-running process cannot retroactively ask it to relaunch with a different environment — `09-backup-restore.spec.ts`'s restart mechanism (the only precedent for an in-suite relaunch) is specific to `restore_backup` and doesn't generalize to "restart with a different `DATABASE_URL`." Building real support for that would mean a second, parallel Playwright launch harness (its own `globalSetup`, likely its own npm script) — genuinely separate test infrastructure, not "one more spec file," and out of this plan's scope.

The two things that harness would prove are already covered elsewhere, directly and more precisely than an e2e spec could manage anyway:
1. **Login works with no remote pool configured** — Task 2's `do_login_succeeds_fully_offline_when_the_user_is_cached_locally` unit test proves this exact mechanism directly.
2. **The Settings UI for changing the connection** — Task 8's vitest suite covers the full Sync tab flow.

So this task's actual job is narrower and just as important: confirm the *existing* suite still passes, since Tasks 1-8 changed `login`/`create_user`/`update_user`/`pull_and_apply`/`drain_and_push` — commands every one of the 9 existing specs depends on, even though none of them test the specific new offline-bootstrap path.

- [ ] **Step 2: Run the full existing e2e suite twice**

Run: `npm run test:e2e -- --reporter=list` (twice, back to back)
Expected: 10 passed both times. If anything fails, read `test-results/<spec-name>/error-context.md` immediately before running anything else, per this project's own established practice — the most likely cause of a real regression here (not a pre-existing flake) is the `create_user`/`update_user`/`login` signature changes from Tasks 2-3 breaking something a spec depends on indirectly (e.g. `08-roles.spec.ts` creates a cashier via the real UI).

- [ ] **Step 3: Run the full verification bar**

Run, in order:
- `npx vitest run` — expect all tests pass.
- `cd src-tauri && cargo test --lib -- --test-threads=1` — expect all tests pass (reseed with `cargo run --bin seed` first if a prior `cargo test` run wiped the shared `users` table).
- `npm run build` — expect a clean build, no new TypeScript errors.

- [ ] **Step 4: Manually verify the actual offline-first scenario end to end**

This is the one step in this task that isn't automated — do it directly, since it's the actual point of this whole plan and automated coverage for it is intentionally scoped out per Step 1's reasoning:

1. Back up the current `sync_state` row: `mv src-tauri/.env src-tauri/.env.bak` (dev-only override out of the way).
2. Delete or rename the local app-data SQLite file so the next launch starts genuinely fresh (find its path via `%APPDATA%/com.novapos.app` on Windows, or check `db.rs`'s `LOCAL_DB_FILENAME`/`app_data_dir()` usage for the exact location).
3. Launch the app (`cargo tauri dev` or the packaged build). Expect: the first-run setup screen appears (not a crash, not the normal login screen).
4. Click "Skip — work offline." Expect: the first-admin creation form appears.
5. Create an admin account. Expect: it succeeds and the app reloads to the normal login screen.
6. Log in with the account just created. Expect: it succeeds, reaching the dashboard.
7. Restore `.env`: `mv src-tauri/.env.bak src-tauri/.env`.

If any step fails, that's a real bug in this plan's implementation to fix before merging — don't skip this step even though it's manual.

- [ ] **Step 5: Commit** (only if Step 4 required any fixes; otherwise this task has nothing new to commit)

```bash
git add -A
git commit -m "test: verify existing e2e suite and full verification bar after local-first auth changes"
```
