# Username + PIN Authentication Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace email+password login and user creation with username+4-digit-PIN throughout the NovaPOS Tauri desktop app.

**Architecture:** A field swap on the existing direct-to-Postgres, argon2-hashed, no-API-server auth architecture — not a rearchitecture. The Rust `login`/`create_user` commands, the `users` table, and the React `AuthProvider`/`UserFormDialog` all change their credential fields from `email`/`password` to `username`/`pin`; everything else (session "remember me" via OS keyring, the local SQLite mirror's shape, `update_user`) is untouched.

**Tech Stack:** Rust (Tauri 2, sqlx/Postgres, argon2), React + TypeScript (Vite, React Hook Form + Zod, Tailwind + shadcn/ui), Vitest, cargo test.

## Global Constraints

- PIN is exactly 4 digits, numeric only, no strength/weak-PIN validation.
- Username: non-empty, trimmed, case-insensitive unique — no character-set restrictions (same rules `email` had).
- The `users` table's `email` column is fully removed (not kept as an optional/vestigial field).
- Migration is a clean break: existing `users` rows are deleted (test/seed data only); no email→username backfill.
- `src/data/schemas.ts`'s `customerSchema.email` and everything in `src/data/repositories/customers.ts` / `src-tauri/src/commands/customers.rs` / `src-tauri/src/models.rs`'s `Customer.email` are **out of scope** — an unrelated Customer entity field. Do not touch.
- `do_update_user`/`update_user` (Rust) are **out of scope** — they never touched email/password before and won't touch username/PIN now (no PIN-reset UI exists, matching that no password-reset UI existed either).
- The PIN input UI (hidden numeric field + 4 dot indicators, ported from `C:\Users\mresh\Desktop\pool-managemnt\apps\desktop\src\components\ui\pin-input.tsx`) is used on both the login page and the admin's create-user dialog.

---

### Task 1: Postgres migration + Rust backend (auth, user creation, seed data)

**Files:**
- Create: `src-tauri/migrations/postgres/0011_username_pin_auth.sql`
- Modify: `src-tauri/src/auth.rs` (full rewrite)
- Modify: `src-tauri/src/commands/users.rs:57-94` (`do_create_user`), `:128-139` (`create_user` command), `:153-438` (tests module — full rewrite)
- Modify: `src-tauri/src/bin/seed.rs:1` (import), `:37-49` (seed insert)
- Modify: `src-tauri/src/commands/sync.rs:2264-2287` (`insert_test_user` test helper)

**Interfaces:**
- Produces: Tauri command `login(username: String, pin: String) -> Result<CurrentUser, String>`; Tauri command `create_user(username: String, pin: String, name: String, role: String, active: bool) -> Result<User, String>`; Postgres schema `users(id, username UNIQUE, pin_hash, name, role, active, created_at, updated_at)`; `crate::auth::hash_pin(pin: &str) -> Result<String, String>`.
- Consumes: nothing from other tasks (this task is Rust-only and self-contained; the migration is the shared dependency every later Rust-touching file needs, which is why they're bundled into one task — splitting them would leave `cargo test --lib` broken partway through).

This task bundles the migration with every Rust file whose SQL references the changed columns, because `cargo test --lib` runs the whole suite — after the migration lands, any file still querying `email`/`password_hash` fails at runtime (these are `sqlx::query`, not the compile-checked `sqlx::query!`, so it's a runtime failure, not a compile error). Splitting this into smaller tasks would leave the suite red between them.

- [ ] **Step 1: Create the migration**

Create `src-tauri/migrations/postgres/0011_username_pin_auth.sql`:

```sql
DELETE FROM users; -- test/seed data only; re-seed after this migration runs
ALTER TABLE users DROP COLUMN email;
ALTER TABLE users ADD COLUMN username text NOT NULL;
ALTER TABLE users ADD CONSTRAINT users_username_key UNIQUE (username);
ALTER TABLE users RENAME COLUMN password_hash TO pin_hash;
```

- [ ] **Step 2: Rewrite `src-tauri/src/auth.rs`**

Replace the entire file with:

```rust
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
pub async fn login(pool: State<'_, PgPool>, username: String, pin: String) -> Result<CurrentUser, String> {
    do_login(pool.inner(), &username, &pin).await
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
}
```

- [ ] **Step 3: Update `do_create_user`/`create_user` in `src-tauri/src/commands/users.rs`**

Replace lines 57-94 (the `do_create_user` function):

```rust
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
```

Replace lines 128-139 (the `create_user` tauri command):

```rust
#[tauri::command]
pub async fn create_user(
    remote: State<'_, PgPool>,
    local: State<'_, SqlitePool>,
    username: String,
    pin: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    do_create_user(remote.inner(), local.inner(), username, pin, name, role, active).await
}
```

- [ ] **Step 4: Rewrite the tests module in `src-tauri/src/commands/users.rs`**

Replace the entire `#[cfg(test)] mod tests { ... }` block (lines 153-438, everything from `#[cfg(test)]` through the file's final `}`) with:

```rust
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
}
```

- [ ] **Step 5: Update `src-tauri/src/bin/seed.rs`**

Replace line 1:

```rust
use novapos_desktop_lib::auth::hash_pin;
```

Replace lines 37-49:

```rust
    let admin_hash = hash_pin("1234").expect("hash admin PIN");
    sqlx::query(
        "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (username) DO NOTHING",
    )
    .bind("admin")
    .bind(&admin_hash)
    .bind("Admin")
    .bind("admin")
    .bind(true)
    .execute(&pool)
    .await
    .expect("insert seed admin user");
```

- [ ] **Step 6: Update `insert_test_user` in `src-tauri/src/commands/sync.rs`**

Replace lines 2264-2287:

```rust
    // stock_movements.by REFERENCES users(id), so any test that inserts a
    // real remote stock_movements row (needed now that push_stock_delta
    // requires a matching movement row to mark as applied) needs a real user
    // row to satisfy that FK.
    async fn insert_test_user(pool: &PgPool, username: &str) -> String {
        // Self-cleaning: a prior test run that panicked before reaching its own
        // cleanup can leave a stale row behind. Delete any leftover row for this
        // username first so re-runs don't fail on a unique-constraint violation
        // that masks the real assertion failure. cleanup_summaries first: a
        // stale user can be referenced by a stale summary_by_cashier row (see
        // cleanup_summaries' comment above), which would otherwise block this
        // delete with the same kind of FK violation.
        cleanup_summaries(pool).await;
        sqlx::query("DELETE FROM users WHERE username = $1").bind(username).execute(pool).await.unwrap();
        let (id,): (String,) = sqlx::query_as(
            "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, 'x', 'Test User', 'admin', true)
             RETURNING id::text",
        )
        .bind(username)
        .fetch_one(pool)
        .await
        .unwrap();
        id
    }
```

The 22 call sites of `insert_test_user(pool, "...")` elsewhere in `sync.rs` are unchanged — they each pass an arbitrary unique string, which serves equally well as a username as it did an email.

- [ ] **Step 7: Run the full Rust test suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass (the new migration applies automatically the first time any test connects to Postgres, since `sqlx::migrate!` runs at pool-connect time — this destructively clears any existing `users` rows, which is the intended clean break).

- [ ] **Step 8: Commit**

```bash
git add src-tauri/migrations/postgres/0011_username_pin_auth.sql src-tauri/src/auth.rs src-tauri/src/commands/users.rs src-tauri/src/bin/seed.rs src-tauri/src/commands/sync.rs
git commit -m "feat(desktop): replace email/password auth with username/PIN in the Rust backend"
```

---

### Task 2: PinInput component

**Files:**
- Create: `src/components/ui/pin-input.tsx`
- Test: `src/components/ui/pin-input.test.tsx`

**Interfaces:**
- Produces: `PinInput` component — `import { PinInput } from "@/components/ui/pin-input"`, props `{ value: string; onChange: (value: string) => void; id?: string; autoFocus?: boolean; "aria-invalid"?: boolean }`.
- Consumes: nothing from other tasks (uses the project's existing `cn` helper at `@/lib/utils`, already present).

- [ ] **Step 1: Write the failing test**

Create `src/components/ui/pin-input.test.tsx`:

```tsx
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Label } from "@/components/ui/label";
import { PinInput } from "./pin-input";

function Wrapper() {
  const [value, setValue] = useState("");
  return (
    <div>
      <Label htmlFor="pin">PIN</Label>
      <PinInput id="pin" value={value} onChange={setValue} />
    </div>
  );
}

describe("PinInput", () => {
  it("accepts up to 4 digits typed into the underlying input", async () => {
    render(<Wrapper />);
    const user = userEvent.setup();
    const input = screen.getByLabelText("PIN");

    await user.type(input, "42");

    expect(input).toHaveValue("42");
  });

  it("strips non-digit characters as they're typed", async () => {
    render(<Wrapper />);
    const user = userEvent.setup();
    const input = screen.getByLabelText("PIN");

    await user.type(input, "4a2b");

    expect(input).toHaveValue("42");
  });

  it("truncates input at 4 digits", async () => {
    render(<Wrapper />);
    const user = userEvent.setup();
    const input = screen.getByLabelText("PIN");

    await user.type(input, "123456");

    expect(input).toHaveValue("1234");
  });
});
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/components/ui/pin-input.test.tsx`
Expected: FAIL with "Failed to resolve import './pin-input'" (the component doesn't exist yet).

- [ ] **Step 3: Create the component**

Create `src/components/ui/pin-input.tsx`:

```tsx
import { useRef } from "react";
import { cn } from "@/lib/utils";

interface PinInputProps {
  value: string;
  onChange: (value: string) => void;
  id?: string;
  autoFocus?: boolean;
  "aria-invalid"?: boolean;
}

// A 4-digit PIN entry: a visually hidden numeric input captures keystrokes
// while 4 dot indicators show progress.
export function PinInput({ value, onChange, id, autoFocus, ...rest }: PinInputProps) {
  const inputRef = useRef<HTMLInputElement>(null);

  return (
    <div
      className="relative flex cursor-text items-center justify-center gap-4 rounded-md border border-input bg-transparent py-3"
      onClick={() => inputRef.current?.focus()}
    >
      <input
        ref={inputRef}
        id={id}
        type="password"
        inputMode="numeric"
        autoComplete="off"
        maxLength={4}
        autoFocus={autoFocus}
        value={value}
        onChange={(e) => onChange(e.target.value.replace(/\D/g, "").slice(0, 4))}
        className="absolute inset-0 h-full w-full cursor-text opacity-0"
        {...rest}
      />
      {[0, 1, 2, 3].map((i) => {
        const filled = i < value.length;
        const active = i === value.length;
        return (
          <span
            key={i}
            aria-hidden="true"
            className={cn(
              "h-4 w-4 rounded-full border-2 border-foreground/40 transition-colors",
              filled && "border-foreground bg-foreground",
              active && "ring-2 ring-primary ring-offset-2 ring-offset-background",
            )}
          />
        );
      })}
    </div>
  );
}
```

- [ ] **Step 4: Run the test to verify it passes**

Run: `npx vitest run src/components/ui/pin-input.test.tsx`
Expected: PASS (3/3 tests).

- [ ] **Step 5: Commit**

```bash
git add src/components/ui/pin-input.tsx src/components/ui/pin-input.test.tsx
git commit -m "feat(desktop): add PinInput component"
```

---

### Task 3: Login flow (LoginPage + AuthProvider)

**Files:**
- Modify: `src/auth/LoginPage.tsx` (full rewrite)
- Modify: `src/auth/AuthProvider.tsx:12-19` (interface), `:53-58` (`signIn`)
- Modify: `src/auth/AuthProvider.test.tsx:57-61`

**Interfaces:**
- Consumes: `PinInput` from Task 2; Rust `login(username, pin)` command from Task 1.
- Produces: `AuthProvider`'s `signIn(username: string, pin: string): Promise<void>`, used by Task 5's integration tests and by `LoginPage.tsx`.

- [ ] **Step 1: Update the failing test first**

In `src/auth/AuthProvider.test.tsx`, replace lines 57-61:

```tsx
    await act(async () => {
      await ctx!.signIn("admin", "4821");
    });

    expect(invokeMock).toHaveBeenCalledWith("login", { username: "admin", pin: "4821" });
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/auth/AuthProvider.test.tsx`
Expected: FAIL — `signIn` still calls `invoke("login", { email, password })` internally, so the mock assertion doesn't match.

- [ ] **Step 3: Update `src/auth/AuthProvider.tsx`**

Replace lines 12-19:

```tsx
interface AuthCtx {
  user: CurrentUser | null;
  uid: string | null;
  loading: boolean;
  isAdmin: boolean;
  signIn(username: string, pin: string): Promise<void>;
  signOutUser(): Promise<void>;
}
```

Replace lines 53-58:

```tsx
    async signIn(username, pin) {
      const loggedIn = await invoke<CurrentUser>("login", { username, pin });
      await invoke("remember_user", { userId: loggedIn.id });
      setUser(loggedIn);
      if (loggedIn.active) void devicesRepo.getDeviceCode(); // ensure device code exists early
    },
```

- [ ] **Step 4: Rewrite `src/auth/LoginPage.tsx`**

Replace the entire file:

```tsx
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PinInput } from "@/components/ui/pin-input";
import { useAuth } from "./AuthProvider";

export default function LoginPage() {
  const { signIn } = useAuth();
  const nav = useNavigate();
  const [username, setUsername] = useState("");
  const [pin, setPin] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await signIn(username, pin);
      nav("/");
    } catch {
      setError("Invalid username or PIN");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-gray-50">
      <form onSubmit={submit} className="w-80 space-y-4 rounded-lg border bg-white p-6 shadow">
        <h1 className="text-xl font-bold">NovaPOS</h1>
        <div>
          <Label htmlFor="username">Username</Label>
          <Input
            id="username"
            type="text"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            required
          />
        </div>
        <div>
          <Label htmlFor="pin">PIN</Label>
          <PinInput id="pin" value={pin} onChange={setPin} />
        </div>
        {error && <p className="text-sm text-red-600">{error}</p>}
        <Button type="submit" className="w-full" disabled={busy}>
          {busy ? "Signing in…" : "Sign in"}
        </Button>
      </form>
    </div>
  );
}
```

- [ ] **Step 5: Run the test to verify it passes**

Run: `npx vitest run src/auth/AuthProvider.test.tsx`
Expected: PASS (2/2 tests).

- [ ] **Step 6: Commit**

```bash
git add src/auth/LoginPage.tsx src/auth/AuthProvider.tsx src/auth/AuthProvider.test.tsx
git commit -m "feat(desktop): switch login to username/PIN"
```

---

### Task 4: User creation flow (UserFormDialog + usersRepo)

**Files:**
- Modify: `src/features/settings/UserFormDialog.tsx` (full rewrite)
- Modify: `src/data/repositories/users.ts:61-71` (`createWithAuth`)
- Modify: `src/data/repositories/users.test.ts:108-133`

**Interfaces:**
- Consumes: `PinInput` from Task 2; Rust `create_user(username, pin, name, role, active)` command from Task 1.
- Produces: `usersRepo.createWithAuth(username: string, pin: string, data: UserDoc): Promise<void>`, used by Task 5's integration test.

- [ ] **Step 1: Update the failing tests first**

In `src/data/repositories/users.test.ts`, replace lines 108-122 (inside the `"createWithAuth() calls create_user..."` test):

```ts
    await usersRepo.createWithAuth("new-cashier", "4821", {
      name: "New Cashier",
      role: "cashier",
      active: true,
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("create_user", {
      username: "new-cashier",
      pin: "4821",
      name: "New Cashier",
      role: "cashier",
      active: true,
    });
```

Replace lines 128-133 (the `"createWithAuth() rejects invalid data..."` test):

```ts
  it("createWithAuth() rejects invalid data before calling invoke", async () => {
    await expect(
      usersRepo.createWithAuth("newuser", "1234", { name: "", role: "cashier", active: true }),
    ).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `npx vitest run src/data/repositories/users.test.ts`
Expected: FAIL — `createWithAuth` still calls `invoke("create_user", { email, password, ... })` internally, so the mock assertion doesn't match.

- [ ] **Step 3: Update `src/data/repositories/users.ts`**

Replace lines 61-71:

```ts
  async createWithAuth(username: string, pin: string, data: UserDoc): Promise<void> {
    const clean = userSchema.parse(data);
    await invoke<UserRustRow>("create_user", {
      username,
      pin,
      name: clean.name,
      role: clean.role,
      active: clean.active,
    });
    refreshListeners();
  },
```

- [ ] **Step 4: Rewrite `src/features/settings/UserFormDialog.tsx`**

Replace the entire file:

```tsx
import { useEffect } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { toast } from "sonner";
import { usersRepo } from "@/data/repositories/users";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PinInput } from "@/components/ui/pin-input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

// Dialog-only input shape — username/PIN are account-creation fields, not part of userSchema
// (the persisted user doc itself only ever stores name/role/active), so this gets its own
// one-off local schema (same pattern as StockAdjustDialog/ReceivePaymentDialog).
const newUserSchema = z.object({
  username: z.string().min(1, "Required"),
  pin: z.string().regex(/^\d{4}$/, "PIN must be 4 digits"),
  name: z.string().min(1, "Required"),
  role: z.enum(["admin", "cashier"]),
});
type NewUserForm = z.infer<typeof newUserSchema>;

const EMPTY: NewUserForm = { username: "", pin: "", name: "", role: "cashier" };

export function UserFormDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const form = useForm<NewUserForm>({
    resolver: zodResolver(newUserSchema),
    defaultValues: EMPTY,
  });
  const err = form.formState.errors;

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across separate "new user" openings (a constant `values` never
  // triggers React Hook Form's deep-equality resync), so without an explicit
  // reset here a previously-typed (but not submitted) username/PIN/name
  // stays in the fields indefinitely and could be silently resubmitted.
  useEffect(() => {
    if (open) {
      form.reset(EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open]);

  async function onSubmit(data: NewUserForm) {
    try {
      await usersRepo.createWithAuth(data.username, data.pin, {
        name: data.name,
        role: data.role,
        active: true,
      });
      toast.success("User created");
      form.reset(EMPTY);
      onClose();
    } catch {
      toast.error("Failed to create user");
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New user</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="newUserName">Name</Label>
            <Input id="newUserName" {...form.register("name")} />
            {err.name && <p className="text-sm text-red-600">{err.name.message}</p>}
          </div>
          <div>
            <Label htmlFor="newUserUsername">Username</Label>
            <Input id="newUserUsername" {...form.register("username")} />
            {err.username && <p className="text-sm text-red-600">{err.username.message}</p>}
          </div>
          <div>
            <Label htmlFor="newUserPin">PIN</Label>
            <Controller
              name="pin"
              control={form.control}
              render={({ field }) => <PinInput id="newUserPin" value={field.value} onChange={field.onChange} />}
            />
            {err.pin && <p className="text-sm text-red-600">{err.pin.message}</p>}
          </div>
          <div>
            <Label>Role</Label>
            <Controller
              name="role"
              control={form.control}
              render={({ field }) => (
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="admin">Admin</SelectItem>
                    <SelectItem value="cashier">Cashier</SelectItem>
                  </SelectContent>
                </Select>
              )}
            />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Create user
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

Note the PIN field uses `Controller` (like `role` does), not `form.register`, because `PinInput`'s `onChange` signature is `(value: string) => void`, not a native DOM change event that `register` expects.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `npx vitest run src/data/repositories/users.test.ts`
Expected: PASS (6/6 tests).

- [ ] **Step 6: Commit**

```bash
git add src/features/settings/UserFormDialog.tsx src/data/repositories/users.ts src/data/repositories/users.test.ts
git commit -m "feat(desktop): switch user creation to username/PIN"
```

---

### Task 5: Integration test rewrite (App.test.tsx)

**Files:**
- Modify: `src/app/App.test.tsx` (11 line-anchored edits)

**Interfaces:**
- Consumes: `LoginPage`'s "Username"/"PIN" labels from Task 3; `UserFormDialog`'s "Username"/"PIN" labels from Task 4; `create_user`'s `{ username, pin, ... }` invoke shape from Task 1/4.

This task must run after Tasks 1, 3, and 4 are complete — it exercises the full app through the real `LoginPage` and `UserFormDialog`, so it can't pass (or even be meaningfully written against the final UI) until those land. The same two-line login block (`getByLabelText("Email")` / `getByLabelText("Password")`) appears verbatim at multiple line numbers below, so each occurrence is called out individually by line number — a text-based find/replace would be ambiguous since the strings aren't unique.

- [ ] **Step 1: Update the "redirects an unauthenticated visit" test**

Replace line 69:

```tsx
    expect(screen.getByLabelText("Username")).toBeInTheDocument();
```

- [ ] **Step 2: Update the "navigates to /dashboard after a successful login" test**

Replace lines 88-89:

```tsx
    await user.type(screen.getByLabelText("Username"), "admin");
    await user.type(screen.getByLabelText("PIN"), "4821");
```

- [ ] **Step 3: Update the "switches between tabs via real route changes" test**

Replace lines 116-117 with the same two lines as Step 2.

- [ ] **Step 4: Update the "navigates to POS and Invoices via real route changes" test**

Replace lines 150-151 with the same two lines as Step 2.

- [ ] **Step 5: Update the "navigates to Dashboard and the index route redirects there" test**

Replace lines 182-183 with the same two lines as Step 2.

- [ ] **Step 6: Update the "navigates to Suppliers and Purchases via real route changes" test**

Replace lines 207-208 with the same two lines as Step 2.

- [ ] **Step 7: Update the "hides admin-only nav buttons..." (cashier) test**

Replace lines 236-237:

```tsx
    await user.type(screen.getByLabelText("Username"), "cashier");
    await user.type(screen.getByLabelText("PIN"), "7734");
```

- [ ] **Step 8: Update the "navigates to Reports via a real route change" test**

Replace lines 272-273 with the same two lines as Step 2.

- [ ] **Step 9: Update the "navigates to Settings via a real route change" test**

Replace lines 300-301 with the same two lines as Step 2.

- [ ] **Step 10: Update the "creates a new user via the Settings page..." test**

Replace lines 328-336 (the `create_user` mock assertion):

```tsx
      if (cmd === "create_user") {
        expect(args).toEqual({
          username: "cashier2",
          pin: "5678",
          name: "New Cashier",
          role: "cashier",
          active: true,
        });
        return Promise.resolve({ id: "new-cashier-id", name: "New Cashier", role: "cashier", active: true });
      }
```

Replace lines 343-344 (the admin login at the top of this test) with the same two lines as Step 2.

Replace lines 354-356 (typing the new user's fields into `UserFormDialog`):

```tsx
    await user.type(screen.getByLabelText("Name"), "New Cashier");
    await user.type(screen.getByLabelText("Username"), "cashier2");
    await user.type(screen.getByLabelText("PIN"), "5678");
```

- [ ] **Step 11: Run the full test suite and typecheck**

Run: `npx tsc -b --noEmit && npm test`
Expected: both clean — `tsc` zero errors, all vitest suites passing.

- [ ] **Step 12: Commit**

```bash
git add src/app/App.test.tsx
git commit -m "test(desktop): update App integration tests for username/PIN auth"
```

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review (most capable model) before considering this feature complete. Specifically re-verify, across task boundaries:
- `npm run lint` is clean (no new warnings introduced by `UserFormDialog.tsx`'s `Controller`-wrapped `PinInput` field or `LoginPage.tsx`'s rewrite).
- `cd src-tauri && cargo test --lib -- --test-threads=1` passes in full, confirming the migration didn't silently break any other test file that happens to touch the `users` table (beyond the ones this plan explicitly updated).
- A manual `npm run desktop:dev` boot check: log in with the seeded `admin`/`1234` credentials (after running `cargo run --bin seed` from `src-tauri/`), confirm the PIN dots UI renders and behaves as expected, and create a second user via Settings → Users with a real PIN to confirm the whole path end-to-end (not just the mocked test suite).
- `src/data/schemas.ts`'s `customerSchema.email` and all Customer-entity files are confirmed untouched (`git diff <base>..HEAD -- src/data/repositories/customers.ts src-tauri/src/commands/customers.rs src-tauri/src/models.rs` should be empty, or show only unrelated changes if any exist independently of this plan).
- `do_update_user`/`update_user` (Rust) are confirmed untouched.
