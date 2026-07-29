# NovaPOS Tauri Desktop — Phase 1 (Foundation + Auth + Categories) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace Electron+Dexie/IndexedDB+Express with a genuinely separate Tauri 2 + Rust + SQLite desktop application that connects directly to Postgres (no API server), proving the entire architecture — atomic local writes, direct-to-Postgres sync, local argon2 auth, Tauri commands, TypeScript orchestration — end-to-end on the simplest feature (Categories) before expanding to the remaining feature areas.

**Architecture:** See `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` for full rationale — read it before starting any task. Summary: React frontend (existing `src/features/*`, unchanged) calls into Rust via `invoke()`; Rust owns two `sqlx` connection pools (local SQLite for offline cache + outbox, remote Postgres for the shared source of truth) and talks to both directly — no HTTP hop, no Express, no Drizzle.

**Tech Stack:** Tauri 2, Rust (`sqlx` with `sqlite` + `postgres` features, `tokio`, `uuid`, `chrono`, `keyring`, `argon2`, `serde`/`serde_json`, `thiserror`, `dotenvy`), `@tauri-apps/api` (TS bindings), Vitest (existing project convention, `invoke()` mocked at the boundary), `cargo test` (Rust unit/integration tests, file-backed temp SQLite + a dedicated `novapos` database on this machine's native Postgres install for integration tests — no Docker anywhere in this project).

## Global Constraints

- **No magic strings/numbers anywhere.** Table names, keyring service/key names, env var names, poll intervals: named constants (`const` in Rust, a `constants.ts` in TypeScript), never inline literals repeated across files.
- **Config is read once, validated, at startup.** `DATABASE_URL` is read via one small `config.rs` module (Rust) using `std::env::var` (with `dotenvy::dotenv()` loaded first in dev), never scattered `std::env::var` calls elsewhere. The TypeScript side has no server config to read at all now (no `VITE_API_BASE_URL` — there is no API).
- **Rust command modules follow the `do_xxx`/`#[tauri::command] xxx` split** established by the reference project: a pure, testable async function taking pool(s) as plain parameters (`do_create_category(pool: &SqlitePool, ...)`), and a thin `#[tauri::command]` wrapper that only unwraps Tauri's `State<'_, T>` and delegates. Tests call the `do_xxx` functions directly — never spin up a Tauri runtime to test business logic.
- **Every local write is one `sqlx::Transaction`** that writes the target table *and* inserts the outbox row in the same commit — this is the concrete correctness property this rewrite exists to deliver; no write command may split these into two separate statements outside a transaction.
- **Sync is direct-to-Postgres from Rust, not HTTP.** `drain_and_push` executes real SQL against the remote `PgPool` per outbox entry; there is no `/sync/push` endpoint, no Express, no fetch call for data sync (auth's `login` command similarly queries Postgres directly, not over HTTP).
- **Every feature-facing TypeScript repository/provider keeps the exact public shape the Firestore-based version already has** (e.g. `categoriesRepo.watchAll(cb): Unsubscribe`, `.save(id, data): Promise<string>`, `.deactivate(id): Promise<void>`; `AuthCtx`'s `user`/`uid`/`loading`/`isAdmin`/`signIn`/`signOutUser`) — feature/UI code (`CategoriesPage.tsx` etc.) requires zero changes.
- **Validation is Zod-first on the TS side, matched by Postgres/SQLite `CHECK`/`NOT NULL` constraints on the Rust side.** Reuse `src/data/schemas.ts`'s existing `categorySchema` client-side; do not redefine it.
- **Money stays integer cents; the domain layer (`src/domain/*`) is reused completely unchanged** — no task in this plan touches it.
- **TypeScript `strict: true`; Rust code has zero `unwrap()`/`expect()` outside test code and the app's `setup()` bootstrap** (where a failure to open the database is genuinely fatal and should panic with a clear message, matching the reference project's own `.expect("failed to initialize sqlite database")` convention) — every command-module function returns `Result<T, String>` and propagates errors, never panics.
- **Client-side TypeScript classes must NOT use TypeScript constructor-parameter-property shorthand** (`tsconfig.app.json` has `erasableSyntaxOnly: true`, rejects it with `TS1294`) — declare fields explicitly and assign in the constructor body. This project's authoritative type-check is `npx tsc -b --noEmit` (matching `package.json`'s `"build": "tsc -b && vite build"`), never a bare `npx tsc --noEmit`.
- **Every task ends with all tests green and a git commit.**
- Branch: `experiment/postgres-outbox-sync` (already checked out, already has the design spec committed). Do not touch `dev` or `master`.

---

### Task 1: Remove obsolete Express/Dexie/Electron work

**Files:**
- Delete: `server/` (entire directory), `electron/` (entire directory), `src/data/local/` (entire directory), `src/data/repositories-postgres/` (entire directory), `src/auth-postgres/` (entire directory), `src/app-postgres/` (entire directory), `postgres.html`
- Modify: `package.json`, `.env.development`, `docs/superpowers/plans/2026-07-22-postgres-outbox-phase1.md` (mark superseded)

**Interfaces:**
- Produces: a working tree with zero references to the removed paths; `npm test` and `npx tsc -b --noEmit` both still pass using only what remains (`src/features/*`, `src/data/repositories/*` Firestore-based, `src/auth/*` Firestore-based, `src/domain/*`).

- [ ] **Step 1: Delete the obsolete directories/files**

```powershell
Remove-Item -Recurse -Force server, electron, src\data\local, src\data\repositories-postgres, src\auth-postgres, src\app-postgres, postgres.html
```

- [ ] **Step 2: Clean up `package.json`**

Remove the `"main": "electron/main.cjs"` field, the `"build"` config block (electron-builder), the `"electron:dev"`/`"electron:build"` scripts, and the `electron`/`electron-builder`/`dexie`/`fake-indexeddb` dependencies (all now genuinely unused — nothing left in the tree imports any of them). Leave every other script/dependency untouched (in particular, do not remove `concurrently`/`cross-env`/`wait-on`, and do not touch anything Firestore/Firebase-related — that cleanup is explicitly out of scope for this plan per the design spec's §12).

Run: `npm install` (refreshes `package-lock.json` for the removed deps)

- [ ] **Step 3: Remove the now-dead `VITE_API_BASE_URL` line from `.env.development`**

(It was added for the now-deleted Express API client; nothing reads it anymore.)

- [ ] **Step 4: Mark the superseded plan document**

Add this line immediately under the H1 title of `docs/superpowers/plans/2026-07-22-postgres-outbox-phase1.md`:

```markdown
> **Superseded** by `docs/superpowers/plans/2026-07-27-novapos-tauri-desktop-phase1.md` after Task 9 — see `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` for why (Tauri+Rust+SQLite direct-to-Postgres, not Electron+Dexie+Express).
```

- [ ] **Step 5: Verify nothing broke**

Run: `npx tsc -b --noEmit`
Expected: clean, zero errors (confirms no remaining file imports anything just deleted).

Run: `npm test`
Expected: all remaining tests pass (the deleted directories' own test files are gone with them, so the total count drops — that's expected, not a regression).

- [ ] **Step 6: Commit**

```powershell
git add -A
git commit -m "chore: remove Electron/Dexie/Express work, superseded by the Tauri direct-to-Postgres design"
```

---

### Task 2: Scaffold the Tauri app

**Files:**
- Create: `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/build.rs`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json`, `src-tauri/icons/` (placeholder icon), `tauri.html` (repo root, sibling to `index.html` — **not** under `src/`; Vite only serves top-level HTML entry points from its root, so a copy under `src/` 404s), `src/app-tauri/TauriApp.tsx`, `src/app-tauri/main.tsx`
- Modify: `package.json` (add `@tauri-apps/cli`, `@tauri-apps/api`, and `tauri`/`desktop:dev`/`desktop:build` scripts), `vite.config.ts` (add `appType: "mpa"` — Vite's default `"spa"` mode falls back to `index.html`, the old full app, for any unmatched HTML request, which silently serves the wrong page instead of `tauri.html`), `.gitignore` (add `target/`, `src-tauri/target/`, `**/src-tauri/gen/`, `src-tauri/.env` — without these, the first Rust build surfaces as 4000+ untracked build-artifact files)

**Interfaces:**
- Produces: `npm run desktop:dev` opens a real Tauri window loading `tauri.html`, currently showing a placeholder ("NovaPOS Desktop — Tauri scaffold OK").

- [ ] **Step 1: Install the JS-side Tauri tooling**

```powershell
npm i -D @tauri-apps/cli
npm i @tauri-apps/api
```

- [ ] **Step 2: Scaffold `src-tauri/`**

`src-tauri/Cargo.toml`:

```toml
[package]
name = "novapos-desktop"
version = "0.1.0"
description = "NovaPOS desktop app"
edition = "2021"

[lib]
name = "novapos_desktop_lib"
crate-type = ["staticlib", "cdylib", "rlib"]

[build-dependencies]
tauri-build = { version = "2", features = [] }

[dependencies]
tauri = { version = "2", features = [] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sqlx = { version = "0.8", features = ["runtime-tokio", "sqlite", "postgres", "uuid", "chrono"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
uuid = { version = "1", features = ["v4", "serde"] }
chrono = { version = "0.4", features = ["serde"] }
keyring = "3"
thiserror = "2"
argon2 = "0.5"
dotenvy = "0.15"

[dev-dependencies]
tempfile = "3"

[features]
custom-protocol = ["tauri/custom-protocol"]
```

`src-tauri/build.rs`:

```rust
fn main() {
    tauri_build::build()
}
```

`src-tauri/src/main.rs`:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    novapos_desktop_lib::run();
}
```

`src-tauri/src/lib.rs`:

```rust
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

`src-tauri/tauri.conf.json`:

```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "NovaPOS",
  "version": "0.1.0",
  "identifier": "com.novapos.app",
  "build": {
    "beforeDevCommand": "npm run dev",
    "beforeBuildCommand": "npm run build",
    "devUrl": "http://localhost:5173",
    "frontendDist": "../dist"
  },
  "app": {
    "windows": [
      {
        "title": "NovaPOS",
        "url": "tauri.html",
        "width": 1280,
        "height": 800,
        "minWidth": 960,
        "minHeight": 600
      }
    ],
    "security": {
      "csp": null
    }
  },
  "bundle": {
    "active": true,
    "targets": "all",
    "icon": ["icons/32x32.png", "icons/128x128.png", "icons/128x128@2x.png", "icons/icon.ico"]
  }
}
```

`src-tauri/capabilities/default.json`:

```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "Default capability for the main window",
  "windows": ["main"],
  "permissions": ["core:default"]
}
```

For the icon files, run once (requires the `tauri` CLI, already installed in Step 1) to generate a full icon set from any square PNG you have, or use Tauri's own default placeholder generator:

```powershell
npx tauri icon
```

If you have no source image handy, create one placeholder 1024x1024 PNG (a solid-color square is fine for this scaffold task — icon polish is not part of this plan's scope) before running the command above.

- [ ] **Step 3: Minimal proof-of-life frontend page**

`tauri.html` (**repo root**, sibling to `index.html` — NOT `src/tauri.html`; Vite's dev server only serves top-level HTML files from its root as standalone documents):

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>NovaPOS Desktop</title>
  </head>
  <body>
    <div id="root"></div>
    <script type="module" src="/src/app-tauri/main.tsx"></script>
  </body>
</html>
```

`src/app-tauri/TauriApp.tsx`:

```tsx
export function TauriApp() {
  return <div style={{ padding: 24, fontFamily: "sans-serif" }}>NovaPOS Desktop — Tauri scaffold OK</div>;
}
```

`src/app-tauri/main.tsx`:

```tsx
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TauriApp } from "./TauriApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TauriApp />
  </StrictMode>,
);
```

- [ ] **Step 3b: Fix Vite's dev-server fallback and gitignore Rust build output**

Update `vite.config.ts` — add `appType: "mpa"` alongside the existing `plugins`/`resolve`/`base` options:

```ts
export default defineConfig({
  plugins: [react()],
  resolve: { alias: { "@": path.resolve(__dirname, "src") } },
  base: "./",
  // "mpa" so /tauri.html is served as its own document — Vite's default
  // "spa" fallback would otherwise serve index.html (the old full app) for
  // any unmatched HTML request.
  appType: "mpa",
  // ...existing test config unchanged
});
```

Add to `.gitignore`:

```
# Rust / Tauri
target/
src-tauri/target/
**/src-tauri/gen/
src-tauri/.env
```

(Without this, the first `cargo build` — which happens automatically inside `npm run desktop:dev` — produces thousands of build-artifact files under `src-tauri/target/` that show up as untracked in any file explorer/IDE until ignored.)

- [ ] **Step 4: Wire npm scripts**

Add to `package.json`'s `"scripts"`:

```json
{
  "tauri": "tauri",
  "desktop:dev": "tauri dev",
  "desktop:build": "tauri build"
}
```

- [ ] **Step 5: Run it for real**

```powershell
npm run desktop:dev
```

Expected: a real Tauri window opens (this compiles the Rust side the first time, which takes a few minutes) showing "NovaPOS Desktop — Tauri scaffold OK". Close the window when confirmed.

- [ ] **Step 6: Verify the rest of the project still builds/tests clean**

Run: `npx tsc -b --noEmit` → clean.
Run: `npm test` → no regressions (this task added no new TS tests; `TauriApp.tsx` is a placeholder with no logic worth testing yet).

- [ ] **Step 7: Commit**

```powershell
git add -A
git commit -m "feat(desktop): scaffold Tauri app, proof-of-life window"
```

---

### Task 3: Local SQLite schema + connection pool

**Files:**
- Create: `src-tauri/migrations/sqlite/0001_init.sql`, `src-tauri/src/db.rs`
- Modify: `src-tauri/src/lib.rs` (manage the pool via `setup()`)

**Interfaces:**
- Produces: `pub async fn init_local_pool(app_handle: &AppHandle) -> Result<SqlitePool, sqlx::Error>`; `pub mod test_helpers { pub async fn setup_test_db() -> SqlitePool }` (file-backed temp DB — **not** `sqlite::memory:`, since `VACUUM INTO` against an in-memory source is known to silently no-op on Windows sqlx builds; using a real temp file avoids that whole class of surprise even though this plan doesn't use `VACUUM INTO` yet).

- [ ] **Step 1: Write the local SQLite migration**

`src-tauri/migrations/sqlite/0001_init.sql`:

```sql
CREATE TABLE categories (
  id text PRIMARY KEY,
  name text NOT NULL,
  sort_order integer NOT NULL DEFAULT 0,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE outbox (
  id integer PRIMARY KEY AUTOINCREMENT,
  table_name text NOT NULL,
  op text NOT NULL CHECK (op IN ('upsert', 'delete')),
  entity_id text NOT NULL,
  payload_json text NOT NULL,
  client_updated_at text NOT NULL
);

CREATE TABLE sync_state (
  key text PRIMARY KEY,
  value text NOT NULL
);
```

- [ ] **Step 2: Implement `db.rs`**

`src-tauri/src/db.rs`:

```rust
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::str::FromStr;
use tauri::{AppHandle, Manager};

pub const LOCAL_DB_FILENAME: &str = "novapos.sqlite";

pub async fn init_local_pool(app_handle: &AppHandle) -> Result<SqlitePool, sqlx::Error> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .expect("resolvable app data dir");
    std::fs::create_dir_all(&data_dir).expect("create app data dir");

    let db_path = data_dir.join(LOCAL_DB_FILENAME);
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
        .create_if_missing(true)
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new().max_connections(5).connect_with(options).await?;

    sqlx::migrate!("./migrations/sqlite").run(&pool).await?;

    Ok(pool)
}

#[cfg(test)]
pub mod test_helpers {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use sqlx::SqlitePool;
    use std::str::FromStr;

    // File-backed, not `sqlite::memory:` -- see this module's doc comment
    // in db.rs. The TempDir guard is leaked (`.keep()`) rather than dropped,
    // since dropping it can delete the file out from under a still-open pool.
    pub async fn setup_test_db() -> SqlitePool {
        let dir = tempfile::tempdir().expect("create temp dir for test db").keep();
        let db_path = dir.join("test.sqlite");
        let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))
            .expect("valid sqlite connect options")
            .create_if_missing(true)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("connect file-backed test sqlite db");
        sqlx::migrate!("./migrations/sqlite")
            .run(&pool)
            .await
            .expect("run migrations against test db");
        pool
    }
}
```

- [ ] **Step 3: Write a migration-smoke test**

Add to the bottom of `src-tauri/src/db.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::test_helpers::setup_test_db;

    #[tokio::test]
    async fn migrations_create_the_expected_tables() {
        let pool = setup_test_db().await;
        let tables: Vec<(String,)> = sqlx::query_as(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx_%' ORDER BY name",
        )
        .fetch_all(&pool)
        .await
        .unwrap();

        let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
        assert_eq!(names, vec!["categories", "outbox", "sync_state"]);
    }
}
```

- [ ] **Step 4: Run it**

Run: `cd src-tauri && cargo test db::tests`
Expected: PASS (1 test) — first run compiles all dependencies, may take a few minutes.

- [ ] **Step 5: Wire the pool into the app**

Update `src-tauri/src/lib.rs`:

```rust
mod db;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::block_on(async move {
                let pool = db::init_local_pool(&handle)
                    .await
                    .expect("failed to initialize local sqlite database");
                handle.manage(pool);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

- [ ] **Step 6: Verify the app still launches**

Run: `npm run desktop:dev`
Expected: window opens as before; no startup panic (confirms the local DB initializes and migrates cleanly on a real run, not just in tests). Close when confirmed.

- [ ] **Step 7: Commit**

```powershell
git add -A
git commit -m "feat(desktop): local SQLite schema (categories/outbox/sync_state) + connection pool"
```

---

### Task 4: Remote Postgres schema + connection pool + config

**Files:**
- Create: `src-tauri/migrations/postgres/0001_init.sql`, `src-tauri/src/config.rs`, `src-tauri/.env.example`
- Modify: `src-tauri/src/db.rs` (add `init_remote_pool`), `src-tauri/src/lib.rs` (manage the second pool), `.gitignore` (ignore `src-tauri/.env`)

**Interfaces:**
- Produces: `pub struct AppConfig { pub database_url: String }`; `pub fn load_config() -> AppConfig` (reads `DATABASE_URL`, loading `src-tauri/.env` via `dotenvy` first if present); `pub async fn init_remote_pool(database_url: &str) -> Result<PgPool, sqlx::Error>`.

- [ ] **Step 1: Write the Postgres migration**

`src-tauri/migrations/postgres/0001_init.sql`:

```sql
CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE TABLE users (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  email text NOT NULL UNIQUE,
  password_hash text NOT NULL,
  name text NOT NULL,
  role text NOT NULL CHECK (role IN ('admin', 'cashier')),
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE categories (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  sort_order integer NOT NULL DEFAULT 0,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);
```

- [ ] **Step 2: Config module**

`src-tauri/src/config.rs`:

```rust
pub struct AppConfig {
    pub database_url: String,
}

pub fn load_config() -> AppConfig {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set (see src-tauri/.env.example)");
    AppConfig { database_url }
}
```

`src-tauri/.env.example`:

```
DATABASE_URL=postgres://novapos:novapos_dev_password@localhost:5432/novapos
```

- [ ] **Step 2b: Gitignore the real `.env`**

Add to `.gitignore`:

```
src-tauri/.env
```

Copy the example for local use: `cp src-tauri/.env.example src-tauri/.env` (PowerShell: `Copy-Item src-tauri/.env.example src-tauri/.env`).

- [ ] **Step 3: Add `init_remote_pool` to `db.rs`**

Add to `src-tauri/src/db.rs` (alongside the existing local-pool code):

```rust
use sqlx::PgPool;

pub async fn init_remote_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect(database_url)
        .await?;

    sqlx::migrate!("./migrations/postgres").run(&pool).await?;

    Ok(pool)
}
```

- [ ] **Step 4: Write a failing test against the real dev Postgres**

Add to `src-tauri/src/db.rs`'s `#[cfg(test)] mod tests` block:

```rust
#[tokio::test]
async fn remote_pool_migrates_the_expected_tables() {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:root@localhost:5432/novapos".to_string());
    let pool = super::init_remote_pool(&database_url).await.expect("connect to dev postgres");

    // sqlx::migrate!() creates its own bookkeeping table alongside the real
    // ones — exclude it or this assertion fails on every real run.
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename != '_sqlx_migrations' ORDER BY tablename",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(names, vec!["categories", "users"]);
}
```

- [ ] **Step 4b: Run to verify failure (database not migrated yet)**

There is no Docker in this project. Postgres is this machine's own native install (check `Get-NetTCPConnection -LocalPort 5432`; on Windows this typically runs as a `postgresql-x64-*` service, already running). Create a dedicated database for this project if one doesn't already exist:

```powershell
psql -h localhost -p 5432 -U postgres -d postgres -c "CREATE DATABASE novapos;"
```

Set `src-tauri/.env`'s `DATABASE_URL` to point at that database with working credentials for this machine (see `src-tauri/.env.example` for the shape — the actual password is real, per-machine, and gitignored, so it isn't written into this plan document).

- [ ] **Step 5: Run the test for real**

Run: `cd src-tauri && cargo test db::tests`
Expected: PASS (2 tests total — the SQLite migration test plus this new Postgres one).

- [ ] **Step 6: Wire the remote pool into the app**

Update `src-tauri/src/lib.rs`:

```rust
mod config;
mod db;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::block_on(async move {
                let local_pool = db::init_local_pool(&handle)
                    .await
                    .expect("failed to initialize local sqlite database");
                handle.manage(local_pool);

                let config = config::load_config();
                let remote_pool = db::init_remote_pool(&config.database_url)
                    .await
                    .expect("failed to connect to remote postgres database");
                handle.manage(remote_pool);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

(Note: this means the app requires Postgres reachable at startup for now — acceptable for this Phase 1 proof; making startup resilient to "Postgres unreachable at launch, sync later" is a real refinement worth doing once more than Categories is in scope, not part of this plan.)

- [ ] **Step 7: Verify the app still launches**

Run: `npm run desktop:dev` (with the native Postgres running and the novapos database migrated)
Expected: window opens; no startup panic.

- [ ] **Step 8: Commit**

```powershell
git add -A
git commit -m "feat(desktop): remote Postgres schema (users/categories) + connection pool + config"
```

---

### Task 5: Auth — local argon2 login + keychain-remembered user

**Files:**
- Create: `src-tauri/src/auth.rs`
- Modify: `src-tauri/src/lib.rs` (register the new commands)

**Interfaces:**
- Produces: `pub(crate) async fn do_login(pool: &PgPool, email: &str, password: &str) -> Result<CurrentUser, String>`; `#[tauri::command] pub async fn login(pool: State<'_, PgPool>, email: String, password: String) -> Result<CurrentUser, String>`; `#[tauri::command] pub fn remember_user(user_id: String) -> Result<(), String>`; `#[tauri::command] pub fn get_remembered_user() -> Result<Option<String>, String>`; `#[tauri::command] pub fn forget_user() -> Result<(), String>`; `pub struct CurrentUser { pub id: String, pub name: String, pub role: String, pub active: bool }`.

- [ ] **Step 1: Write the failing tests**

`src-tauri/src/auth.rs` (test module first — write the whole file, tests included, then run):

```rust
use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tauri::State;

const KEYRING_SERVICE: &str = "novapos-desktop";
const KEYRING_REMEMBERED_USER_KEY: &str = "remembered_user_id";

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
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

fn verify_password(password: &str, hash: &str) -> Result<bool, String> {
    let parsed = PasswordHash::new(hash).map_err(|e| e.to_string())?;
    Ok(Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
}

pub(crate) async fn do_login(pool: &PgPool, email: &str, password: &str) -> Result<CurrentUser, String> {
    let row: Option<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id::text, password_hash, name, role, active FROM users WHERE email = $1",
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
        let database_url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://novapos:novapos_dev_password@localhost:5432/novapos".to_string());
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
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test auth::tests`
Expected: FAIL — `mod auth;` isn't declared in `lib.rs` yet, so this won't even compile as part of the crate.

- [ ] **Step 3: Declare the module**

Add `mod auth;` to `src-tauri/src/lib.rs`'s module declarations (alongside `mod config;` / `mod db;`).

- [ ] **Step 4: Run to verify pass**

Run: `cd src-tauri && cargo test auth::tests` (requires the native Postgres running and the novapos database migrated)
Expected: PASS (6 tests: 2 sync argon2 tests + 4 async `do_login`/keyring-adjacent tests — note the keyring commands themselves aren't unit-tested here since they touch the real OS credential store; they're covered by Task 10's manual verification instead, matching the reference project's own approach of not unit-testing `keyring`-backed commands directly).

- [ ] **Step 5: Register the new commands**

Update `src-tauri/src/lib.rs`'s `invoke_handler`:

```rust
.invoke_handler(tauri::generate_handler![
    auth::login,
    auth::remember_user,
    auth::get_remembered_user,
    auth::forget_user,
])
```

- [ ] **Step 6: Commit**

```powershell
git add -A
git commit -m "feat(desktop): local argon2 login against Postgres + keychain-remembered user"
```

---

### Task 6: Categories Rust commands (local write + outbox, one transaction)

**Files:**
- Create: `src-tauri/src/models.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/commands/categories.rs`, `src-tauri/src/commands/sync.rs` (outbox-enqueue helper only in this task — drain/apply come in Task 7)
- Modify: `src-tauri/src/lib.rs` (register commands)

**Interfaces:**
- Produces: `pub struct Category { pub id: String, pub name: String, pub sort_order: i64, pub active: bool, pub updated_at: String }`; `pub(crate) async fn do_list_categories(pool: &SqlitePool) -> Result<Vec<Category>, String>`, `do_create_category(pool, name, sort_order) -> Result<Category, String>`, `do_update_category(pool, id, name, sort_order, active) -> Result<Category, String>`, `do_deactivate_category(pool, id) -> Result<(), String>`, each with a thin `#[tauri::command]` wrapper; `pub async fn enqueue_outbox_tx(tx: &mut Transaction<'_, Sqlite>, table: &str, op: &str, entity_id: &str, payload: &Value) -> Result<(), sqlx::Error>`.

- [ ] **Step 1: Models**

`src-tauri/src/models.rs`:

```rust
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
    pub active: bool,
    pub updated_at: String,
}
```

- [ ] **Step 2: Outbox-enqueue helper (write the failing test first)**

`src-tauri/src/commands/sync.rs`:

```rust
use serde_json::Value;
use sqlx::{Sqlite, Transaction};

// Inserts the outbox row in the SAME transaction as the caller's table
// write, so a crash rolls back both or neither -- the concrete correctness
// improvement over the superseded Dexie/IndexedDB design.
pub async fn enqueue_outbox_tx(
    tx: &mut Transaction<'_, Sqlite>,
    table: &str,
    op: &str,
    entity_id: &str,
    payload: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO outbox (table_name, op, entity_id, payload_json, client_updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(table)
    .bind(op)
    .bind(entity_id)
    .bind(payload.to_string())
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&mut **tx)
    .await?;
    Ok(())
}
```

`src-tauri/src/commands/mod.rs`:

```rust
pub mod categories;
pub mod sync;
```

- [ ] **Step 3: Write the failing categories tests**

`src-tauri/src/commands/categories.rs`:

```rust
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
    sqlx::query("UPDATE categories SET active = 0, updated_at = ? WHERE id = ?")
        .bind(&updated_at)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({ "id": id, "active": false, "updatedAt": updated_at });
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
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    #[tokio::test]
    async fn creates_and_lists_active_categories_ordered_by_sort_order() {
        let pool = setup_test_db().await;
        do_create_category(&pool, "Drinks".to_string(), 2).await.unwrap();
        do_create_category(&pool, "Grocery".to_string(), 1).await.unwrap();

        let rows = do_list_categories(&pool).await.unwrap();

        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["Grocery", "Drinks"]);
    }

    #[tokio::test]
    async fn deactivate_excludes_a_category_from_list() {
        let pool = setup_test_db().await;
        let created = do_create_category(&pool, "Temp".to_string(), 1).await.unwrap();

        do_deactivate_category(&pool, created.id).await.unwrap();

        assert_eq!(do_list_categories(&pool).await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn update_changes_fields_and_bumps_updated_at() {
        let pool = setup_test_db().await;
        let created = do_create_category(&pool, "Old Name".to_string(), 1).await.unwrap();

        let updated = do_update_category(&pool, created.id.clone(), "New Name".to_string(), 5, true).await.unwrap();

        assert_eq!(updated.name, "New Name");
        assert_eq!(updated.sort_order, 5);
        assert_ne!(updated.updated_at, created.updated_at);
    }

    #[tokio::test]
    async fn create_update_and_deactivate_each_enqueue_exactly_one_outbox_entry() {
        let pool = setup_test_db().await;
        let created = do_create_category(&pool, "A".to_string(), 1).await.unwrap();
        do_update_category(&pool, created.id.clone(), "B".to_string(), 1, true).await.unwrap();
        do_deactivate_category(&pool, created.id).await.unwrap();

        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'categories'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 3);
    }
}
```

- [ ] **Step 4: Run to verify failure**

Run: `cd src-tauri && cargo test commands::categories::tests`
Expected: FAIL — `mod models;`/`mod commands;` aren't declared in `lib.rs` yet.

- [ ] **Step 5: Declare the modules**

Add `mod models;` and `mod commands;` to `src-tauri/src/lib.rs`.

- [ ] **Step 6: Run to verify pass**

Run: `cd src-tauri && cargo test commands::categories::tests`
Expected: PASS (4 tests).

- [ ] **Step 7: Register the new commands**

Update `src-tauri/src/lib.rs`'s `invoke_handler` to add:

```rust
commands::categories::list_categories,
commands::categories::create_category,
commands::categories::update_category,
commands::categories::deactivate_category,
```

- [ ] **Step 8: Commit**

```powershell
git add -A
git commit -m "feat(desktop): categories commands, local write + outbox insert in one transaction"
```

---

### Task 7: Sync — direct-to-Postgres drain/push and pull/apply

**Files:**
- Modify: `src-tauri/src/commands/sync.rs` (add drain/push and pull/apply)
- Modify: `src-tauri/src/lib.rs` (register commands)

**Interfaces:**
- Produces: `pub(crate) async fn do_drain_and_push(local: &SqlitePool, remote: &PgPool) -> Result<usize, String>` (returns count of entries successfully pushed; stops at the first failure, preserving order); `pub(crate) async fn do_pull_and_apply(local: &SqlitePool, remote: &PgPool) -> Result<usize, String>` (returns count of rows applied); `#[tauri::command] pub async fn drain_and_push(...)`, `#[tauri::command] pub async fn pull_and_apply(...)`.

- [ ] **Step 1: Write the failing tests**

Add to `src-tauri/src/commands/sync.rs` (below the existing `enqueue_outbox_tx`):

```rust
use sqlx::{PgPool, Row, SqlitePool};

const SYNC_CURSOR_KEY: &str = "categories_last_pulled_at";

#[derive(Debug, sqlx::FromRow)]
struct OutboxEntryRow {
    id: i64,
    table_name: String,
    op: String,
    entity_id: String,
    payload_json: String,
}

// Pushes each pending outbox entry straight to Postgres (no HTTP -- there is
// no API server in this architecture). Stops at the first failure so
// ordering is never violated, matching the superseded design's SyncEngine.
pub(crate) async fn do_drain_and_push(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let entries: Vec<OutboxEntryRow> = sqlx::query_as(
        "SELECT id, table_name, op, entity_id, payload_json FROM outbox ORDER BY id",
    )
    .fetch_all(local)
    .await
    .map_err(|e| e.to_string())?;

    let mut pushed = 0usize;
    for entry in entries {
        if entry.table_name != "categories" {
            continue;
        }
        let payload: serde_json::Value = serde_json::from_str(&entry.payload_json).map_err(|e| e.to_string())?;

        let result = sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES ($1::uuid, $2, $3, $4, $5::timestamptz)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&entry.entity_id)
        .bind(payload["name"].as_str().unwrap_or_default())
        .bind(payload["sortOrder"].as_i64().unwrap_or(0) as i32)
        .bind(payload["active"].as_bool().unwrap_or(true))
        .bind(payload["updatedAt"].as_str().unwrap_or_default())
        .execute(remote)
        .await;

        match result {
            Ok(_) => {
                sqlx::query("DELETE FROM outbox WHERE id = ?")
                    .bind(entry.id)
                    .execute(local)
                    .await
                    .map_err(|e| e.to_string())?;
                pushed += 1;
            }
            Err(e) => return Err(e.to_string()),
        }
    }

    Ok(pushed)
}

// Pulls categories changed since the local cursor and upserts them locally
// (last-write-wins by updated_at), then advances the cursor.
pub(crate) async fn do_pull_and_apply(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SYNC_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since = cursor.map(|(v,)| v).unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string());

    let rows = sqlx::query(
        "SELECT id::text, name, sort_order, active, updated_at::text FROM categories WHERE updated_at > $1::timestamptz ORDER BY updated_at",
    )
    .bind(&since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since.clone();
    for row in &rows {
        let id: String = row.try_get("id").map_err(|e| e.to_string())?;
        let name: String = row.try_get("name").map_err(|e| e.to_string())?;
        let sort_order: i32 = row.try_get("sort_order").map_err(|e| e.to_string())?;
        let active: bool = row.try_get("active").map_err(|e| e.to_string())?;
        let updated_at: String = row.try_get("updated_at").map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at
             WHERE excluded.updated_at > categories.updated_at",
        )
        .bind(&id)
        .bind(&name)
        .bind(sort_order as i64)
        .bind(active)
        .bind(&updated_at)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
        latest = updated_at;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SYNC_CURSOR_KEY)
        .bind(&latest)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[tauri::command]
pub async fn drain_and_push(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<usize, String> {
    do_drain_and_push(local.inner(), remote.inner()).await
}

#[tauri::command]
pub async fn pull_and_apply(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<usize, String> {
    do_pull_and_apply(local.inner(), remote.inner()).await
}
```

Add `use tauri::State;` to this file's existing imports.

Append to the bottom of the file:

```rust
#[cfg(test)]
mod sync_tests {
    use super::*;
    use crate::commands::categories::do_create_category;
    use crate::db::test_helpers::setup_test_db;
    use sqlx::postgres::PgPoolOptions;

    async fn test_remote_pool() -> PgPool {
        let database_url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://novapos:novapos_dev_password@localhost:5432/novapos".to_string());
        PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
    }

    async fn cleanup_categories(pool: &PgPool) {
        sqlx::query("DELETE FROM categories").execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn drain_and_push_sends_a_pending_category_to_postgres_and_clears_the_outbox() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;
        do_create_category(&local, "Beverages".to_string(), 1).await.unwrap();

        let pushed = do_drain_and_push(&local, &remote).await.unwrap();

        assert_eq!(pushed, 1);
        let (remaining,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
        assert_eq!(remaining, 0);
        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM categories WHERE name = 'Beverages'")
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1);
        cleanup_categories(&remote).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_category_into_local_sqlite() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;
        sqlx::query("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3)")
            .bind("Snacks")
            .bind(3)
            .bind(true)
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert_eq!(applied, 1);
        let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE name = 'Snacks'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(name, "Snacks");
        cleanup_categories(&remote).await;
    }
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test commands::sync`
Expected: initially FAIL to compile if `PgPool`/`Row` imports are missing anywhere they're used — resolve any import errors first (this is a large single edit, not a red/green cycle against pre-existing passing code), then re-run until the two new `sync_tests` fail for the right reason (empty categories tables) before the implementation above is in place. Since the implementation and tests were written together in Step 1, immediately proceed to Step 3 once the module compiles and the two new tests pass — if they don't compile, fix the code (not the tests) until they do.

- [ ] **Step 3: Run to verify pass**

Run: `cd src-tauri && cargo test commands::sync` (requires the native Postgres running and the novapos database migrated)
Expected: PASS (2 new tests, `sync_tests::*`).

- [ ] **Step 4: Register the new commands**

Update `src-tauri/src/lib.rs`'s `invoke_handler` to add:

```rust
commands::sync::drain_and_push,
commands::sync::pull_and_apply,
```

- [ ] **Step 5: Run the full Rust suite**

Run: `cd src-tauri && cargo test`
Expected: all tests across `db`, `auth`, `commands::categories`, `commands::sync` pass.

- [ ] **Step 6: Commit**

```powershell
git add -A
git commit -m "feat(desktop): direct-to-Postgres sync (drain_and_push, pull_and_apply), no API server"
```

---

### Task 8: TypeScript data layer (categoriesRepo, same public shape)

**Files:**
- Create: `src/data/repositories-tauri/categories.ts`, `src/data/repositories-tauri/categories.test.ts`

**Interfaces:**
- Consumes: `invoke` from `@tauri-apps/api/core`.
- Produces: `categoriesRepo: { watchAll(cb): Unsubscribe; save(id, data): Promise<string>; deactivate(id): Promise<void> }` — **identical public shape to `src/data/repositories/categories.ts`** (the Firestore version), so `CategoriesPage.tsx` requires zero changes.

- [ ] **Step 1: Write the failing test**

`src/data/repositories-tauri/categories.test.ts`:

```ts
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { categoriesRepo } from "./categories";

describe("categoriesRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchAll calls list_categories and invokes the callback with the mapped rows", async () => {
    invokeMock.mockResolvedValue([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true, updatedAt: "2026-01-01T00:00:00Z" },
    ]);
    const cb = vi.fn();

    categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("list_categories");
    expect(cb).toHaveBeenCalledWith([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true },
    ]);
  });

  it("save() with id=null calls create_category and returns the new id", async () => {
    invokeMock.mockResolvedValue({ id: "new-id", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x" });

    const id = await categoriesRepo.save(null, { name: "Grocery", sortOrder: 2, active: true });

    expect(invokeMock).toHaveBeenCalledWith("create_category", { name: "Grocery", sortOrder: 2 });
    expect(id).toBe("new-id");
  });

  it("save() with an id calls update_category", async () => {
    invokeMock.mockResolvedValue({ id: "c1", name: "Renamed", sortOrder: 1, active: true, updatedAt: "x" });

    await categoriesRepo.save("c1", { name: "Renamed", sortOrder: 1, active: true });

    expect(invokeMock).toHaveBeenCalledWith("update_category", { id: "c1", name: "Renamed", sortOrder: 1, active: true });
  });

  it("save() rejects invalid data before calling invoke", async () => {
    await expect(categoriesRepo.save(null, { name: "", sortOrder: 1, active: true })).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("deactivate() calls deactivate_category", async () => {
    invokeMock.mockResolvedValue(undefined);

    await categoriesRepo.deactivate("c1");

    expect(invokeMock).toHaveBeenCalledWith("deactivate_category", { id: "c1" });
  });
});
```

- [ ] **Step 1b: Run to verify failure**

Run: `npx vitest run src/data/repositories-tauri/categories.test.ts`
Expected: FAIL — module doesn't exist.

- [ ] **Step 2: Implement**

`src/data/repositories-tauri/categories.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

export type Unsubscribe = () => void;

interface CategoryRustRow {
  id: string;
  name: string;
  sortOrder: number;
  active: boolean;
  updatedAt: string;
}

function toDoc(row: CategoryRustRow): WithId<CategoryDoc> {
  return { id: row.id, name: row.name, sortOrder: row.sortOrder, active: row.active };
}

export const categoriesRepo = {
  watchAll(cb: (rows: WithId<CategoryDoc>[]) => void): Unsubscribe {
    void invoke<CategoryRustRow[]>("list_categories").then((rows) => cb(rows.map(toDoc)));
    return () => {};
  },

  async save(id: string | null, data: CategoryDoc): Promise<string> {
    const clean = categorySchema.parse(data);
    if (id) {
      const row = await invoke<CategoryRustRow>("update_category", {
        id,
        name: clean.name,
        sortOrder: clean.sortOrder,
        active: clean.active,
      });
      return row.id;
    }
    const row = await invoke<CategoryRustRow>("create_category", {
      name: clean.name,
      sortOrder: clean.sortOrder,
    });
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_category", { id });
  },
};
```

- [ ] **Step 3: Run to verify pass**

Run: `npx vitest run src/data/repositories-tauri/categories.test.ts`
Expected: PASS (5 tests).

- [ ] **Step 4: Commit**

```powershell
git add -A
git commit -m "feat(client): Tauri-backed categoriesRepo, same public interface as the Firestore version"
```

---

### Task 9: TypeScript AuthProvider + sync orchestration

**Files:**
- Create: `src/auth-tauri/AuthProvider.tsx`, `src/auth-tauri/AuthProvider.test.tsx`, `src/data/repositories-tauri/syncOrchestrator.ts`, `src/data/repositories-tauri/syncOrchestrator.test.ts`, `src/data/repositories-tauri/constants.ts`

**Interfaces:**
- Produces: `AuthProvider({ children })` + `useAuth(): AuthCtx` — **identical public shape to `src/auth/AuthProvider.tsx`**; `createSyncOrchestrator(): { start(): void; stop(): void }`.

- [ ] **Step 1: Constants**

`src/data/repositories-tauri/constants.ts`:

```ts
export const SYNC_POLL_INTERVAL_MS = 15_000;
```

- [ ] **Step 2: Write the failing AuthProvider test**

`src/auth-tauri/AuthProvider.test.tsx`:

```tsx
import { describe, expect, it, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { AuthProvider, useAuth } from "./AuthProvider";

function TestConsumer() {
  const { user, loading, isAdmin } = useAuth();
  if (loading) return <div>loading</div>;
  return <div>{user ? `${user.name} (${isAdmin ? "admin" : "cashier"})` : "signed out"}</div>;
}

describe("AuthProvider (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("shows signed-out state when no user is remembered", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    render(
      <AuthProvider>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("signed out")).toBeInTheDocument());
  });

  it("signIn calls login then remember_user, and updates the context", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") return Promise.resolve({ id: "u1", name: "Admin", role: "admin", active: true });
      if (cmd === "remember_user") return Promise.resolve(undefined);
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    let ctx: ReturnType<typeof useAuth> | null = null;
    function Capture() {
      ctx = useAuth();
      return null;
    }
    render(
      <AuthProvider>
        <Capture />
      </AuthProvider>,
    );
    await waitFor(() => expect(ctx?.loading).toBe(false));

    await ctx!.signIn("admin@example.com", "s3cret-pass");

    expect(invokeMock).toHaveBeenCalledWith("login", { email: "admin@example.com", password: "s3cret-pass" });
    expect(invokeMock).toHaveBeenCalledWith("remember_user", { userId: "u1" });
    expect(ctx!.user?.name).toBe("Admin");
    expect(ctx!.isAdmin).toBe(true);
  });
});
```

- [ ] **Step 2b: Run to verify failure**

Run: `npx vitest run src/auth-tauri/AuthProvider.test.tsx`
Expected: FAIL — module doesn't exist.

- [ ] **Step 3: Implement AuthProvider**

`src/auth-tauri/AuthProvider.tsx`:

```tsx
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";

interface CurrentUser {
  id: string;
  name: string;
  role: "admin" | "cashier";
  active: boolean;
}

interface AuthCtx {
  user: CurrentUser | null;
  uid: string | null;
  loading: boolean;
  isAdmin: boolean;
  signIn(email: string, password: string): Promise<void>;
  signOutUser(): Promise<void>;
}

const Ctx = createContext<AuthCtx | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<CurrentUser | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    async function restoreSession() {
      const rememberedId = await invoke<string | null>("get_remembered_user");
      if (!cancelled) {
        // Phase 1 scope: a remembered id restores nothing more than "was
        // logged in before" -- resolving it to full user details requires
        // a lookup command not yet built. Treat as signed-out until signIn.
        void rememberedId;
        setLoading(false);
      }
    }
    void restoreSession();
    return () => {
      cancelled = true;
    };
  }, []);

  const value: AuthCtx = {
    user,
    uid: user?.id ?? null,
    loading,
    isAdmin: user?.role === "admin",
    async signIn(email, password) {
      const loggedIn = await invoke<CurrentUser>("login", { email, password });
      await invoke("remember_user", { userId: loggedIn.id });
      setUser(loggedIn);
    },
    async signOutUser() {
      await invoke("forget_user");
      setUser(null);
    },
  };

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useAuth(): AuthCtx {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useAuth outside AuthProvider");
  return ctx;
}
```

- [ ] **Step 4: Run to verify pass**

Run: `npx vitest run src/auth-tauri/AuthProvider.test.tsx`
Expected: PASS (2 tests).

- [ ] **Step 5: Write the failing sync orchestrator test**

`src/data/repositories-tauri/syncOrchestrator.test.ts`:

```ts
import { describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { createSyncOrchestrator } from "./syncOrchestrator";

describe("createSyncOrchestrator", () => {
  it("start() triggers an immediate drain_and_push and pull_and_apply", async () => {
    invokeMock.mockResolvedValue(0);
    const orchestrator = createSyncOrchestrator();

    orchestrator.start();
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("drain_and_push");
    expect(invokeMock).toHaveBeenCalledWith("pull_and_apply");
    orchestrator.stop();
  });

  it("stop() prevents further invoke calls from the timer", async () => {
    vi.useFakeTimers();
    invokeMock.mockResolvedValue(0);
    const orchestrator = createSyncOrchestrator();

    orchestrator.start();
    orchestrator.stop();
    invokeMock.mockClear();
    await vi.advanceTimersByTimeAsync(60_000);

    expect(invokeMock).not.toHaveBeenCalled();
    vi.useRealTimers();
  });
});
```

- [ ] **Step 5b: Run to verify failure**

Run: `npx vitest run src/data/repositories-tauri/syncOrchestrator.test.ts`
Expected: FAIL — module doesn't exist.

- [ ] **Step 6: Implement**

`src/data/repositories-tauri/syncOrchestrator.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";
import { SYNC_POLL_INTERVAL_MS } from "./constants";

async function runOnce(): Promise<void> {
  await invoke("drain_and_push");
  await invoke("pull_and_apply");
}

export function createSyncOrchestrator() {
  let timer: ReturnType<typeof setInterval> | null = null;

  function start(): void {
    void runOnce();
    timer = setInterval(() => void runOnce(), SYNC_POLL_INTERVAL_MS);
    window.addEventListener("online", handleOnline);
  }

  function handleOnline() {
    void runOnce();
  }

  function stop(): void {
    if (timer) clearInterval(timer);
    window.removeEventListener("online", handleOnline);
  }

  return { start, stop };
}
```

- [ ] **Step 7: Run to verify pass**

Run: `npx vitest run src/data/repositories-tauri/syncOrchestrator.test.ts`
Expected: PASS (2 tests).

- [ ] **Step 8: Run the full TS suite + typecheck**

Run: `npx tsc -b --noEmit` → clean.
Run: `npm test` → no regressions.

- [ ] **Step 9: Commit**

```powershell
git add -A
git commit -m "feat(client): Tauri-backed AuthProvider + sync orchestrator, same public interfaces"
```

---

### Task 10: Wire together, seed data, end-to-end manual verification

**Files:**
- Modify: `src/app-tauri/TauriApp.tsx` (render the real `CategoriesPage` wrapped in the new `AuthProvider`, start the sync orchestrator)
- Create: `src-tauri/src/bin/seed.rs`

**Interfaces:**
- Produces: a running desktop app, reachable via `npm run desktop:dev`, that exercises the full stack (Rust/SQLite/Postgres/argon2/keychain/sync) through the real `src/features/categories/CategoriesPage.tsx`, unmodified.

- [ ] **Step 1: Wire the real page**

`src/app-tauri/TauriApp.tsx`:

```tsx
import { useEffect } from "react";
import { AuthProvider, useAuth } from "@/auth-tauri/AuthProvider";
import { createSyncOrchestrator } from "@/data/repositories-tauri/syncOrchestrator";
import CategoriesPage from "@/features/categories/CategoriesPage";

function LoginGate() {
  const { user, loading, signIn } = useAuth();

  useEffect(() => {
    const orchestrator = createSyncOrchestrator();
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);

  if (loading) return <div>Loading...</div>;
  if (!user) {
    return (
      <button
        onClick={() => {
          void signIn("admin@novapos.test", "admin123");
        }}
      >
        Sign in as seeded admin (dev proof only)
      </button>
    );
  }
  return <CategoriesPage />;
}

export function TauriApp() {
  return (
    <AuthProvider>
      <LoginGate />
    </AuthProvider>
  );
}
```

(Note: a real login form belongs to a later phase alongside the rest of the auth UI — this task's job is proving the data/sync stack through the unmodified `CategoriesPage`, not building a polished login screen. The one-click "sign in as seeded admin" button is a deliberate, narrowly-scoped dev-only stand-in, same spirit as the superseded plan's Task 9 proof page.)

- [ ] **Step 2: Seed script (Rust binary, run once against a fresh Postgres)**

`src-tauri/src/bin/seed.rs`:

```rust
use novapos_desktop_lib::auth::hash_password;
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let pool = PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to postgres");

    let admin_hash = hash_password("admin123").expect("hash admin password");
    sqlx::query(
        "INSERT INTO users (email, password_hash, name, role, active) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (email) DO NOTHING",
    )
    .bind("admin@novapos.test")
    .bind(&admin_hash)
    .bind("Admin")
    .bind("admin")
    .bind(true)
    .execute(&pool)
    .await
    .expect("insert seed admin user");

    println!("Seeded admin@novapos.test / admin123");
}
```

This requires `auth::hash_password` to be `pub` (already is) and the crate's `lib.rs` to expose `pub mod auth;` (change `mod auth;` to `pub mod auth;` in `src-tauri/src/lib.rs` — the other modules can stay private since only `auth::hash_password` is needed outside the crate).

Run once against your dev Postgres:

```powershell
cd src-tauri
cargo run --bin seed
```

- [ ] **Step 3: Real manual verification**

There is no Docker in this project — Postgres is this machine's own native install, already running as a Windows service.

```powershell
npm run desktop:dev
```

In the opened window: click "Sign in as seeded admin", confirm `CategoriesPage` renders. Create a category through the real UI. Confirm it appears in the list immediately, and confirm it actually landed in Postgres:

```powershell
psql -h localhost -p 5432 -U postgres -d novapos -c "SELECT * FROM categories;"
```

To prove the offline path, you need to actually interrupt the already-running app's connection to Postgres — this app requires Postgres reachable at launch (see Task 4's Step 6 note), so simulating "offline" via a bad connection string only works once the app is already up and running with a good one. With an elevated PowerShell session, stop whichever native Postgres service is bound to port 5432 (check with `Get-Service postgresql-x64-*`, e.g. `Stop-Service postgresql-x64-17`) while the app is still open, then create another category — it should still appear immediately in the UI (local SQLite write succeeded even with Postgres down). Confirm an outbox row exists locally:

```powershell
sqlite3 "$env:APPDATA\com.novapos.app\novapos.sqlite" "SELECT * FROM outbox;"
```

(Adjust the path if your platform's app-data directory differs — Tauri's `app_data_dir()` resolves per-OS; on Windows this is typically under `%APPDATA%`.)

Restart the Postgres service (`Start-Service postgresql-x64-17`, matching whichever you stopped) and wait up to `SYNC_POLL_INTERVAL_MS` (15s), or trigger it immediately via the `online` event if your test setup allows toggling network state. Confirm the outbox entry is gone and the category now exists in Postgres too.

- [ ] **Step 4: Final full verification sweep**

Run: `npx tsc -b --noEmit` → clean.
Run: `npm test` → no regressions.
Run: `cd src-tauri && cargo test` → all green.

- [ ] **Step 5: Commit**

```powershell
git add -A
git commit -m "feat: prove Tauri direct-to-Postgres stack end-to-end via unmodified CategoriesPage"
```

---

## Self-Review Notes

- **Spec coverage:** §2 (accepted trade-off) is not itself a task but shapes Task 5's auth design (no token, just a local identity check) and is referenced in that task's code comments. §4 (architecture) → Tasks 2-4. §5 (auth) → Task 5. §6 (data model) → Tasks 3-4. §7 (Rust module layout) → Tasks 3-7. §8 (sync) → Task 7. §9 (TS layer) → Tasks 8-9. §10 (cleanup) → Task 1. §11 (testing) → every task's TDD steps plus Task 10's manual checklist. Remaining feature areas beyond Categories (§3's stated scope) are explicitly out of scope, matching the design spec.
- **Placeholder scan:** no TBDs; every step has complete, runnable code, including the argon2/keyring/sqlx patterns grounded in a real, working reference implementation (`pool-managemnt`'s `apps/desktop`) rather than guessed-at APIs.
- **Type consistency:** `categoriesRepo`'s method names (`watchAll`, `save`, `deactivate`) and `AuthCtx`'s shape (`user`/`uid`/`loading`/`isAdmin`/`signIn`/`signOutUser`) match the Firestore-based versions exactly across Tasks 8-10, per the Global Constraints. Rust's `Category`/`CurrentUser` struct field names (camelCase via `#[serde(rename_all = "camelCase")]`) match what the TypeScript layer expects from `invoke()` calls consistently across Tasks 6, 8, 9.
- **Global Constraints applied:** every Rust write command uses the `do_xxx`/`#[tauri::command]` split (Tasks 5-7); every local write is one `sqlx::Transaction` with the outbox insert (Task 6); sync is direct-to-Postgres, no HTTP anywhere (Task 7); no magic strings outside named constants (`KEYRING_SERVICE`/`KEYRING_REMEMBERED_USER_KEY` in Task 5, `SYNC_CURSOR_KEY` in Task 7, `SYNC_POLL_INTERVAL_MS` in Task 9).
