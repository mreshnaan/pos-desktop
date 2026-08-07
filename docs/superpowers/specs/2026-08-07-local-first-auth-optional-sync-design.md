# Local-first auth and optional cloud sync — design

## Context

novapos already treats local SQLite as the primary write target for every
business entity — products, customers, categories, suppliers, purchases,
sales, settings all write locally first and push to Postgres later via the
outbox pattern (`enqueue_outbox_tx` + `drain_and_push`/`pull_and_apply`),
which is what makes the app usable offline for day-to-day operation.

**Auth is the one exception.** `do_login` (`auth.rs:68`) queries `users`
directly against `PgPool` — a live Postgres query, not a local check. And
`do_create_user`/`do_update_user` (`users.rs:59,101`) write directly to
`PgPool` too, with only a best-effort local mirror afterward. On top of
that, `config::load_config()` (`config.rs:7`) and `lib.rs`'s `.setup()`
(`lib.rs:22-24`) both `.expect()`-panic if `DATABASE_URL` is missing or
Postgres is unreachable — the app never shows a window at all in that case.

The user's own framing, confirmed through this conversation: **this is a
local-first desktop app; the cloud database is for cross-device sync, not
a requirement to operate.** That means:
- Login must work fully offline once a device has ever synced.
- User creation (including the very first admin, on a brand-new install)
  must also work fully offline — otherwise "local-first" is a lie for the
  one operation that gates everything else.
- `DATABASE_URL` becomes optional application-wide: the app must never
  fail to launch because it's missing or unreachable.
- None of this changes how cloud sync behaves when a URL *is* configured
  and reachable — push/pull continue exactly as today, purely additive.

**The one genuine constraint that can't be engineered away**: user
accounts need a stable identity across every device that might one day
sync with the same business. This design gives users locally-generated
UUIDs (matching every other entity in the app — categories, customers,
etc. already do this) and routes user create/update through the same
local-write-then-outbox-push pattern everything else uses. That fully
removes the "one mandatory internet moment" this conversation earlier
thought was unavoidable — a brand-new install's first admin is created
100% locally, exactly like creating a product, and syncs up automatically
whenever/if this device later gets a working cloud connection.

## Goals

1. `DATABASE_URL` is optional. Missing or unreachable Postgres never
   prevents the app from launching or from creating users/logging in.
2. `do_login` checks local SQLite first. A user who exists locally can log
   in with zero network activity. A user not yet cached locally falls back
   to a live Postgres check only if a remote connection is currently
   available — and caches the result locally on success, so that device
   can log that user in offline from then on.
3. `do_create_user`/`do_update_user` write to local SQLite first and push
   to Postgres via the outbox, exactly like every other entity — working
   fully offline, including for the very first admin on a fresh install.
4. A first-run setup screen (shown when local SQLite has zero users and no
   database URL is configured) offers to enter a Postgres connection
   string, with a clear option to skip and work offline-only. Skipping is
   fully legitimate — nothing else in the app requires it.
5. A normal admin-only Settings control lets an admin add or change the
   configured database URL later, whether or not one is currently set.
6. Cloud sync (existing `pull_and_apply`/`drain_and_push`, run continuously
   by `syncOrchestrator.ts`) behaves as a no-op — not an error — when no
   database URL is configured, so the background sync loop never spams
   errors on a legitimately offline-only install.

## Non-goals

- No change to sync semantics, conflict resolution, or the outbox pattern
  itself for any entity other than users — this design only closes the one
  remaining gap (auth) in an already-established pattern.
- No online/offline connectivity indicator or sync-progress UI in this
  design — a real, wanted follow-up (discussed separately in this
  conversation), but it depends on this work existing first (a meaningful
  "online/offline" indicator needs the app to genuinely function in both
  states, which is what this design delivers) and is scoped as its own
  piece of work afterward.
- No support for two different devices independently creating an admin
  with the *same username* offline and later discovering a collision when
  both connect to the same cloud database. This is a real edge case for a
  business that starts as two separate offline installs and later decides
  to merge them — out of scope here; the ordinary case (one device
  bootstraps online or offline, other devices join and sync down the
  existing user list) works correctly.
- No change to how `list_users`/user management authorization works
  (`require_admin` gating stays exactly as-is) — only the storage/sync
  path for create and update changes.
- No encryption-at-rest for the locally-persisted database URL (which may
  contain a password). It's stored in local SQLite's `sync_state` table,
  the same trust model already used for `remembered_user_id` — physical/
  local access to the device is already required to read it, matching
  every other local secret in this app.

## Design

### 1. Local `users` table gains `username`/`pin_hash`

New migration `src-tauri/migrations/sqlite/0014_users_auth_columns.sql`:

```sql
ALTER TABLE users ADD COLUMN username text;
ALTER TABLE users ADD COLUMN pin_hash text;
CREATE UNIQUE INDEX idx_users_username ON users(username);
```

(SQLite's `ALTER TABLE ADD COLUMN` can't add a `NOT NULL` column without a
default to an existing table with rows in one statement in all SQLite
versions cleanly, so the columns are nullable at the schema level; the
application layer treats a user row with a null `pin_hash` as "known but
not yet fully synced," which `do_login`'s local lookup treats as a miss,
falling through to the online-fallback path.)

### 2. `config::load_config()` returns `Option<String>`

```rust
pub struct AppConfig {
    pub database_url: Option<String>,
}

pub fn load_config() -> AppConfig {
    let _ = dotenvy::dotenv();
    AppConfig { database_url: std::env::var("DATABASE_URL").ok() }
}
```

`.env`'s `DATABASE_URL` (dev convenience, unchanged) still wins if present.
On an installed app with no `.env`, this now returns `None` instead of
panicking — the actually-configured URL (if any) comes from local SQLite,
handled in the next section.

### 3. Remote pool becomes `Mutex<Option<PgPool>>` managed state

`lib.rs`'s `.setup()`:

```rust
.setup(|app| {
    let handle = app.handle().clone();
    tauri::async_runtime::block_on(async move {
        let local_pool = db::init_local_pool(&handle)
            .await
            .expect("failed to initialize local sqlite database");
        handle.manage(local_pool.clone());

        let database_url = config::load_config().database_url
            .or(auth::do_get_remote_database_url(&local_pool).await.ok().flatten());

        let remote_pool = match database_url {
            Some(url) => db::init_remote_pool(&url).await.ok(), // None on failure, not a panic
            None => None,
        };
        handle.manage(RemotePool(std::sync::Mutex::new(remote_pool)));

        handle.manage(auth::SessionState(std::sync::Mutex::new(None)));
    });
    Ok(())
})
```

`RemotePool(pub Mutex<Option<PgPool>>)` (new type in `db.rs`, alongside the
existing `SessionState` pattern in `auth.rs` — same shape, same locking
convention already established in this codebase) replaces bare
`State<'_, PgPool>` everywhere a command currently takes the remote pool
directly. This is what makes the URL changeable **live**, without an app
restart: `save_remote_database_url` (section 8) locks this mutex and
swaps the `Option<PgPool>` in place.

The persisted-URL read used above (`do_get_remote_database_url`) is a new
small helper in `db.rs`, mirroring `auth.rs`'s existing
`do_get_remembered_user`/`do_remember_user` shape exactly (same
`sync_state` key-value table, same `SELECT value FROM sync_state WHERE
key = ?` pattern) — just reading the `remote_database_url` key that
section 8's `save_remote_database_url` writes:

```rust
pub(crate) async fn do_get_remote_database_url(local: &SqlitePool) -> Result<Option<String>, String> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = 'remote_database_url'")
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    Ok(row.map(|(v,)| v).filter(|v| !v.is_empty()))
}
```

(`.filter(|v| !v.is_empty())` because section 8 stores an empty string,
not a deleted row, when the URL is cleared — `ON CONFLICT ... DO UPDATE`
always upserts one row for this key rather than sometimes deleting it, so
reading it back needs to treat `""` the same as "not configured.")

Every command that currently takes `pool: State<'_, PgPool>` for a
*sync-layer* operation (the `pull_*`/`push_*` functions and the
`pull_and_apply`/`drain_and_push` command wrappers) is updated to take
`remote: State<'_, RemotePool>`, lock it, and match on `Option`:

```rust
#[tauri::command]
pub async fn pull_and_apply(local: State<'_, SqlitePool>, remote: State<'_, RemotePool>) -> Result<usize, String> {
    let pool = remote.0.lock().unwrap().clone();
    let Some(pool) = pool else { return Ok(0) }; // not configured -- no-op, not an error
    do_pull_and_apply(local.inner(), &pool).await
}
```

(`drain_and_push` gets the identical treatment.) This is the mechanism
behind Goal 6: the frontend's `syncOrchestrator.ts` keeps calling these
every `SYNC_POLL_INTERVAL_MS` exactly as today, and they just quietly
return `0` when nothing is configured — no error toasts, no console spam,
no behavior change needed on the frontend at all.

### 4. `do_login` checks local SQLite first

```rust
pub(crate) async fn do_login(
    local: &SqlitePool,
    remote: Option<&PgPool>,
    username: &str,
    pin: &str,
) -> Result<CurrentUser, String> {
    let username = username.trim();

    // Local check first -- this is the whole point.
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

    // Not cached locally (or cached without a pin_hash yet, e.g. pulled
    // via the read-only sync path before this design's changes reach that
    // device) -- fall back to Postgres only if currently reachable.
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

    // Cache locally so this device can log this user in offline next time.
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

The `#[tauri::command] login` wrapper (`auth.rs:92`) changes to pull the
remote pool from `RemotePool` state (cloning the `Option<PgPool>` out from
under the lock, same pattern as section 3) and pass it through.

### 5. `do_create_user`/`do_update_user` become local-first + outbox

```rust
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
    let pin_hash = hash_pin(&pin)?;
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

    Ok(User { id, username, name, role, active })
}
```

`do_update_user` follows the identical shape (local `UPDATE` in a
transaction + outbox enqueue, no more `remote: &PgPool` parameter, no more
`do_get_user_from_remote` existence check — checks the local row instead).

### 6. New `push_users_upsert` (sync layer)

`src-tauri/src/commands/sync/users.rs` currently only has `pull_users`
(explicitly documented as read-only pending this exact future phase — see
its own comment: *"a future Users-admin phase will add writes and their
own sync, at which point this pull function does not need to change"*).
Add, mirroring `push_category_upsert`'s established shape exactly
(`sync/categories.rs:12-29`):

```rust
pub(super) async fn push_users_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let username = payload["username"].as_str().ok_or_else(|| "outbox payload missing username".to_string())?;
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let role = payload["role"].as_str().ok_or_else(|| "outbox payload missing role".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let pin_hash = payload["pinHash"].as_str().ok_or_else(|| "outbox payload missing pinHash".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO users (id, username, pin_hash, name, role, active, updated_at) VALUES ($1::uuid, $2, $3, $4, $5, $6, $7::timestamptz)
         ON CONFLICT (id) DO UPDATE SET username = excluded.username, pin_hash = excluded.pin_hash,
           name = excluded.name, role = excluded.role, active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id).bind(username).bind(pin_hash).bind(name).bind(role).bind(active).bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

Wired into `do_drain_and_push`'s existing entity-type dispatch (wherever
that switches on the outbox row's `entity_type` to call the right
`push_*` function — same place `"categories"` already dispatches to
`push_category_upsert`). `pull_users` also gains `pin_hash`/`username` to
its `SELECT`/`UPDATE` (mirroring `pull_categories`'s shape) so a *second*
device pulls a first device's locally-created user down correctly.

Postgres's `users` table already has `username`/`pin_hash` columns (this
predates the current session — only the *local* SQLite mirror was
missing them), so no Postgres-side migration is needed.

### 7. First-run setup screen

Shown when: local SQLite has zero rows in `users` AND no database URL is
resolved (neither `.env` nor the persisted `sync_state` value). A new
route, gated before the normal `/login` route in `App.tsx`'s router (an
`index`-style check on app mount, similar to how `RequireAuth` already
gates the authenticated route tree).

Two paths from this screen:
- **Enter a connection string**: calls a new `save_remote_database_url`
  command (below), which tests the connection before persisting. On
  success, proceeds to the normal first-admin-creation form (reusing
  `UserFormDialog`'s existing fields, unauthenticated at this one moment
  by necessity — there's no admin session yet to gate behind).
- **Skip — work offline**: proceeds directly to the same first-admin-
  creation form, no connection attempted.

Either way, the resulting `create_user` call goes through the local-first
path from section 5 — works identically whether or not a database URL was
configured, which is the whole point.

### 8. `save_remote_database_url` command (new, used by both first-run and Settings)

```rust
#[tauri::command]
pub async fn save_remote_database_url(
    local: State<'_, SqlitePool>,
    remote: State<'_, RemotePool>,
    session: State<'_, SessionState>,
    url: Option<String>,
) -> Result<(), String> {
    // Only gate with require_admin if a session already exists -- the
    // first-run call happens before any user/session exists at all.
    if session.0.lock().unwrap().is_some() {
        require_admin(session.0.lock().unwrap().as_ref())?;
    }

    let new_pool = match &url {
        Some(u) => Some(db::init_remote_pool(u).await.map_err(|e| format!("could not connect: {e}"))?),
        None => None,
    };

    sqlx::query("INSERT INTO sync_state (key, value) VALUES ('remote_database_url', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(url.as_deref().unwrap_or(""))
        .execute(local.inner())
        .await
        .map_err(|e| e.to_string())?;

    *remote.0.lock().unwrap() = new_pool;
    Ok(())
}
```

Tests the connection before persisting or swapping the live pool — a bad
URL returns a clear error and changes nothing, rather than silently
breaking sync. Swaps `RemotePool`'s mutex live, so `syncOrchestrator.ts`'s
very next poll cycle picks up the new connection with no app restart.

### 9. Settings UI

A new field in the existing Settings page (which tab exactly is an
implementation-planning detail, not a design fork — likely alongside the
Appearance tab added earlier this session, or its own small "Sync" tab)
showing the current connection status (configured+reachable / configured
but unreachable / not configured) and a form to change it, calling
`save_remote_database_url`. Admin-gated normally via the existing
`require_admin` pattern, since by the time this screen is reachable, a
local admin session already exists.

## Testing

- **Rust**: `do_login`'s three paths (local hit, remote fallback + cache,
  neither) each get a dedicated test in `auth_test.rs`, using the existing
  `setup_test_db()`/`test_remote_pool()` helpers. `do_create_user`/
  `do_update_user` move from `users_test.rs`'s current remote-pool-based
  assertions to local-SQLite + outbox assertions, mirroring how
  `categories_test.rs`/`customers_test.rs` already test their own
  local-first create/update paths. New `push_users_upsert`/extended
  `pull_users` tests mirror `categories_test.rs`'s existing shape exactly
  (round-trip, idempotency, two-devices-both-create).
- **Rust**: a `pull_and_apply`/`drain_and_push` test with `RemotePool`
  holding `None` asserts `Ok(0)` and zero panics — locks in Goal 6.
- **Vitest**: the new first-run screen's two paths (configure vs. skip),
  each leading to a working first-admin creation.
- **E2e**: this is the one place a new spec is warranted rather than
  extending an existing one — the existing suite always launches against
  an already-seeded, already-connected Postgres, which is exactly the
  scenario this design is building an alternative to. A new spec that
  wipes local SQLite, launches with no `DATABASE_URL` in the environment,
  confirms the first-run screen appears, chooses "skip," creates the first
  admin, logs in, and confirms a normal session works — end to end, with
  zero Postgres involvement — is the real proof this design works.
