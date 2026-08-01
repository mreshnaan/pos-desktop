# NovaPOS Tauri Desktop — Settings: Users Admin Phase Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make `usersRepo.save`/`createWithAuth` real in the Tauri build, so `UsersTab.tsx`/`UserFormDialog.tsx` (already rendered today via the already-wired `/settings` route) actually work instead of throwing a caught/toasted error on every write.

**Architecture:** `create_user`/`update_user` write directly to Postgres (mirroring `auth.rs`'s existing `login` — no local SQLite write, no outbox), then also write the non-sensitive fields into the local SQLite `users` mirror for immediate UI feedback. `password_hash` never leaves Postgres. This is the final remaining feature area before the Firebase/API-server code becomes eligible for deletion.

**Tech Stack:** Rust (sqlx, Tauri commands, the existing `hash_password` Argon2 helper), Postgres + SQLite (this phase's two write commands are the one write path in the codebase using neither a transaction pairing nor an outbox entry, by design), React + react-hook-form (unchanged, reused), Vitest.

## Global Constraints

- `create_user`/`update_user` write to Postgres first (authoritative), then the local SQLite mirror — never the other order, and never through the outbox.
- No new migrations — `users` already exists in both Postgres (`0001_init.sql`) and local SQLite (the Reports phase's `0012_users.sql`).
- No server-side role/authorization enforcement on either command — consistent with every other command in this codebase (authorization is UI-level only).
- No changes to `UsersTab.tsx`, `UserFormDialog.tsx`, `SettingsPage.tsx` — real, unmodified, already reachable via the existing `/settings` route from the prior phase.
- `usersRepo.watch`/`.get` stay untouched, throwing stubs — confirmed via grep that neither is called anywhere reachable in the Tauri build.
- The two Postgres/local-mirror writes inside `do_create_user`/`do_update_user` are sequential with plain error propagation — no partial-failure-tolerance logic invented for the (rare, effectively unreachable) case where Postgres succeeds but the local mirror write fails.

---

### Task 1: `create_user`/`update_user` Rust commands

**Files:**
- Modify: `src-tauri/src/commands/users.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `crate::auth::hash_password(password: &str) -> Result<String, String>` (already exists); the `User` model (already exists: `{ id: String, name: String, role: String, active: bool }`, no `email`/`password_hash`).
- Produces: `#[tauri::command] pub async fn create_user(remote: State<'_, PgPool>, local: State<'_, SqlitePool>, email: String, password: String, name: String, role: String, active: bool) -> Result<User, String>`; `#[tauri::command] pub async fn update_user(remote: State<'_, PgPool>, local: State<'_, SqlitePool>, id: String, name: String, role: String, active: bool) -> Result<User, String>`.

- [ ] **Step 1: Replace `src-tauri/src/commands/users.rs`**

Full new file contents. `do_get_user_from_remote`/`upsert_local_user_mirror` are private helpers shared by both create and update, mirroring how `do_get_supplier` is reused by both `do_create_supplier`/`do_update_supplier`. `do_update_user` preflight-checks the user exists before mutating anything, matching `do_update_supplier`'s established "fail loudly on unknown id" convention:

```rust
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

    upsert_local_user_mirror(local, &row).await?;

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

    upsert_local_user_mirror(local, &row).await?;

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
}
```

- [ ] **Step 2: Register the two new commands in `lib.rs`**

In `src-tauri/src/lib.rs`'s `tauri::generate_handler![...]` list, add after `commands::users::list_users,` and before `commands::settings::get_business_settings,`:

```rust
            commands::users::list_users,
            commands::users::create_user,
            commands::users::update_user,
            commands::settings::get_business_settings,
```

- [ ] **Step 3: Run the tests**

```bash
cd src-tauri
cargo test commands::users::tests -- --nocapture --test-threads=1
cargo build --lib
```

Expected: 6 passed (the 2 existing `list_users` tests plus 4 new ones). Build compiles clean.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/commands/users.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): create_user, update_user commands (direct-to-Postgres)"
```

---

### Task 2: `usersRepo.save`/`createWithAuth` (Tauri TS repo)

**Files:**
- Modify: `src/data/repositories-tauri/users.ts`
- Modify: `src/data/repositories-tauri/users.test.ts`

**Interfaces:**
- Consumes: `create_user`, `update_user` Tauri commands from Task 1.
- Produces: `usersRepo.save(uid, data): Promise<void>`, `usersRepo.createWithAuth(email, password, data): Promise<void>` — real implementations, replacing the throwing stubs. `usersRepo.watch`/`.get` remain unchanged.

No `vite.config.ts` change needed — `@/data/repositories/users` is already aliased to this file.

- [ ] **Step 1: Replace `src/data/repositories-tauri/users.ts`**

Full new file contents. `refreshListeners` has existed since the Reports phase, guarded by `// @ts-expect-error TS6133: unused until a future Users-admin save()/deactivate() calls it` — that guard is removed here, since `save`/`createWithAuth` are now its real callers:

```typescript
import { userSchema, type UserDoc } from "@/data/schemas";
import type { Unsubscribe, Watcher, WithId } from "@/data/repositories/helpers";
import { invoke } from "@tauri-apps/api/core";

interface UserRustRow {
  id: string;
  name: string;
  role: "admin" | "cashier";
  active: boolean;
}

function toDoc(row: UserRustRow): WithId<UserDoc> {
  return { id: row.id, name: row.name, role: row.role, active: row.active };
}

const listeners = new Set<(rows: WithId<UserDoc>[]) => void>();

// Genuinely used now by save()/createWithAuth() below -- this function has
// existed since the Reports phase but was dormant (no caller) until this
// phase, guarded there by a self-cleaning @ts-expect-error that is no longer
// needed now that a real caller exists.
function refreshListeners(): void {
  invoke<UserRustRow[]>("list_users")
    .then((rows) => {
      const mapped = rows.map(toDoc);
      listeners.forEach((cb) => cb(mapped));
    })
    .catch((error: unknown) => {
      console.error("usersRepo: refresh after mutation failed", error);
    });
}

export const usersRepo = {
  watchAll(cb: Watcher<UserDoc>): Unsubscribe {
    listeners.add(cb);
    invoke<UserRustRow[]>("list_users")
      .then((rows) => cb(rows.map(toDoc)))
      .catch((error: unknown) => {
        console.error("usersRepo.watchAll: list_users failed", error);
      });
    return () => {
      listeners.delete(cb);
    };
  },
  watch(_uid: string, _cb: (u: WithId<UserDoc> | null) => void): Unsubscribe {
    throw new Error("usersRepo.watch is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async get(_uid: string): Promise<WithId<UserDoc> | null> {
    throw new Error("usersRepo.get is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async save(uid: string, data: UserDoc): Promise<void> {
    const clean = userSchema.parse(data);
    await invoke<UserRustRow>("update_user", {
      id: uid,
      name: clean.name,
      role: clean.role,
      active: clean.active,
    });
    refreshListeners();
  },
  async createWithAuth(email: string, password: string, data: UserDoc): Promise<void> {
    const clean = userSchema.parse(data);
    await invoke<UserRustRow>("create_user", {
      email,
      password,
      name: clean.name,
      role: clean.role,
      active: clean.active,
    });
    refreshListeners();
  },
};
```

- [ ] **Step 2: Add tests to `src/data/repositories-tauri/users.test.ts`**

Add these four tests inside the existing `describe("usersRepo (Tauri-backed)", ...)` block, after the existing three `watchAll` tests:

```typescript
  it("save() calls update_user and re-broadcasts fresh rows to a registered watchAll callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_users") {
        return Promise.resolve([{ id: "u1", name: "Renamed", role: "admin", active: false }]);
      }
      if (cmd === "update_user") {
        return Promise.resolve({ id: "u1", name: "Renamed", role: "admin", active: false });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await usersRepo.save("u1", { name: "Renamed", role: "admin", active: false });
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("update_user", { id: "u1", name: "Renamed", role: "admin", active: false });
    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith([{ id: "u1", name: "Renamed", role: "admin", active: false }]);
    unsubscribe();
  });

  it("save() rejects invalid data before calling invoke", async () => {
    await expect(usersRepo.save("u1", { name: "", role: "admin", active: true })).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("createWithAuth() calls create_user and re-broadcasts fresh rows to a registered watchAll callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_users") {
        return Promise.resolve([{ id: "u2", name: "New Cashier", role: "cashier", active: true }]);
      }
      if (cmd === "create_user") {
        return Promise.resolve({ id: "u2", name: "New Cashier", role: "cashier", active: true });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await usersRepo.createWithAuth("new-cashier@example.com", "s3cret-pass", {
      name: "New Cashier",
      role: "cashier",
      active: true,
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("create_user", {
      email: "new-cashier@example.com",
      password: "s3cret-pass",
      name: "New Cashier",
      role: "cashier",
      active: true,
    });
    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith([{ id: "u2", name: "New Cashier", role: "cashier", active: true }]);
    unsubscribe();
  });

  it("createWithAuth() rejects invalid data before calling invoke", async () => {
    await expect(
      usersRepo.createWithAuth("bad@example.com", "pw", { name: "", role: "cashier", active: true }),
    ).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });
```

- [ ] **Step 3: Run the tests**

```bash
npx vitest run src/data/repositories-tauri/users.test.ts
npx tsc -b --noEmit
```

Expected: 7 passed (3 existing `watchAll` tests + 4 new). `tsc` clean — this confirms the `@ts-expect-error` removal was correct (if `refreshListeners` were somehow still unreachable, `tsc` would now fail with TS6133 again).

- [ ] **Step 4: Commit**

```bash
git add src/data/repositories-tauri/users.ts src/data/repositories-tauri/users.test.ts
git commit -m "feat(desktop): real usersRepo.save/createWithAuth backed by create_user/update_user"
```

---

### Task 3: End-to-end frontend test, manual verify

**Files:**
- Modify: `src/app-tauri/TauriApp.test.tsx`

**Interfaces:**
- Consumes: `usersRepo` (Task 2), `SettingsPage`/`UsersTab`/`UserFormDialog` (real, unmodified, already wired to `/settings` from the prior phase).

- [ ] **Step 1: Add an end-to-end create-user test**

Read `src/app-tauri/TauriApp.test.tsx`'s current full content first to confirm the exact shape of `renderAt`, `SEEDED_USER`, and the existing `"navigates to Settings via a real route change"` test (the insertion anchor — add this new test immediately after it). This is the first test in this file to interact with a dialog, so if `getByRole`/`getByLabelText` selectors below don't match the actual rendered DOM on your first run, use `screen.debug()` to inspect the real output and adjust selectors — the test's intent (a full create-user flow through the real UI, not a shortcut) must be preserved even if an exact selector string needs correcting:

```typescript
  it("creates a new user via the Settings page and the new user appears in the list", async () => {
    let listUsersCallCount = 0;
    invokeMock.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "get_business_settings") return Promise.resolve(null);
      if (cmd === "get_invoicing_settings") return Promise.resolve(null);
      if (cmd === "list_users") {
        listUsersCallCount += 1;
        if (listUsersCallCount === 1) return Promise.resolve([]);
        return Promise.resolve([{ id: "new-cashier-id", name: "New Cashier", role: "cashier", active: true }]);
      }
      if (cmd === "create_user") {
        expect(args).toEqual({
          email: "cashier2@novapos.test",
          password: "cashier123",
          name: "New Cashier",
          role: "cashier",
          active: true,
        });
        return Promise.resolve({ id: "new-cashier-id", name: "New Cashier", role: "cashier", active: true });
      }
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Settings"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));

    await user.click(screen.getByRole("tab", { name: "Users" }));
    await user.click(screen.getByRole("button", { name: "New user" }));

    await user.type(screen.getByLabelText("Name"), "New Cashier");
    await user.type(screen.getByLabelText("Email"), "cashier2@novapos.test");
    await user.type(screen.getByLabelText("Password"), "cashier123");
    await user.click(screen.getByRole("button", { name: "Create user" }));

    await waitFor(() => expect(screen.getByText("New Cashier")).toBeInTheDocument());
  });
```

- [ ] **Step 2: Run the frontend suite**

```bash
npx vitest run src/app-tauri
npx tsc -b --noEmit
npm test
```

Expected: all pass, including the new end-to-end test.

- [ ] **Step 3: Full verification sweep**

```bash
npx tsc -b --noEmit
npm test
cd src-tauri && cargo test --lib -- --test-threads=1
cd .. && npm run desktop:dev
```

Manually confirm the app boots cleanly. Be honest in the report about what could and couldn't be click-through verified (no GUI-automation tool available), matching this project's established discipline.

- [ ] **Step 4: Commit**

```bash
git add src/app-tauri/TauriApp.test.tsx
git commit -m "test(desktop): end-to-end create-user flow through the real Settings UI"
```

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review (most capable model) before considering this plan complete. Specifically re-verify, across task boundaries:
- `do_create_user`/`do_update_user` genuinely write Postgres first, then the local mirror, in that order — not the reverse, and not wrapped in any transaction pairing them (Global Constraint).
- `password_hash`/`email` never appear anywhere outside `src-tauri/src/commands/users.rs`'s Postgres-facing code — confirm the local SQLite `INSERT`/`ON CONFLICT` in `upsert_local_user_mirror` only ever touches `id, name, role, active, updated_at`.
- `usersRepo.save`/`createWithAuth`'s `invoke(...)` payload keys agree exactly with `create_user`/`update_user`'s Rust parameter names (accounting for Tauri's snake_case-to-camelCase auto-conversion, e.g. a hypothetical `password_hash` parameter would become `passwordHash` — confirm no such mismatch exists anywhere in this diff).
- `UsersTab.tsx`, `UserFormDialog.tsx`, `SettingsPage.tsx` were not modified anywhere in this phase's diff.
- The `@ts-expect-error` removal in `users.ts` didn't just move the problem — confirm `tsc -b --noEmit` is clean on the final state of the whole branch, not just this phase's own task-level runs.
- No new migration files were added anywhere in this phase (Global Constraint) — this phase should be the first in the whole project with zero `.sql` files in its diff.
