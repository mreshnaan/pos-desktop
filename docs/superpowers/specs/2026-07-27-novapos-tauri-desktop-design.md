# NovaPOS Tauri Desktop — Design

**Status:** Approved for planning

**Supersedes:** `docs/superpowers/specs/2026-07-22-novapos-postgres-migration-design.md` (Express + Drizzle + Dexie/outbox-over-HTTP, implemented as Tasks 1-9 of `docs/superpowers/plans/2026-07-22-postgres-outbox-phase1.md`). That work proved the general "own Postgres, own outbox pattern" idea end-to-end, but ran through Electron wrapping a browser-style React+Dexie bundle talking to an Express API. This spec replaces that entirely with the pattern proven by a reference project (`pool-managemnt`/Cue Room's `apps/desktop`): a genuinely separate Tauri 2 + Rust + SQLite application — not a browser bundle in a shell — that owns its local data with atomic writes and syncs directly against Postgres.

## 1. Why

Three decisions, made in sequence, drive this rewrite:

1. **Tauri instead of Electron.** Electron just wraps the same web bundle; the "local-first" story was Dexie/IndexedDB, where a write and its outbox-enqueue are two separate, non-atomic browser operations — a crash between them silently drops a change from ever syncing. Tauri's Rust side can wrap both operations in one SQLite transaction, closing that gap for real.
2. **Desktop-only.** NovaPOS is not going to be a website. There is no browser build to keep alive, no Electron-wraps-the-web-bundle constraint to design around. This removes an entire axis of complexity (keeping one codebase working identically in a browser sandbox and a native shell).
3. **No API server.** Once there's no browser client to protect from Postgres's raw wire protocol, and the desktop app is trusted, staff-operated hardware (not a mass-distributed consumer app), a Rust process can hold real Postgres credentials and talk to it directly — the same way it already talks to local SQLite. Express, Drizzle, and everything under `server/` is removed, not adapted.

## 2. Accepted trade-off — no server-side enforcement boundary

This is the one decision in this spec worth stating plainly rather than glossing over: **every installed desktop app instance holds live Postgres credentials capable of full read/write access to the shared database.** There is no API layer left to double-check a business rule, log an action, or revoke one client's access without touching all of them. This was explicitly discussed and accepted, not overlooked — the mitigations available at this layer are:

- **Database constraints do the enforcement that services used to.** `NOT NULL`, foreign keys, and `CHECK` constraints on the Postgres schema are the backstop now (e.g. Task 2's original design already made `sales.customer_id NOT NULL` a real FK — that pattern carries forward and matters more here, not less).
- **Postgres roles/grants can narrow the embedded credential's permissions** (e.g. no `DROP`, no access to unrelated schemas) if/when this matters — out of scope for the Categories-only Phase 1 proof, but worth remembering as the feature set grows.
- This is a deliberate fit for a single-business, staff-operated POS terminal, not a mass-distributed or multi-tenant product. If NovaPOS's deployment model ever changes to "install on untrusted or public hardware," this trade-off should be revisited.

## 3. Scope (Phase 1)

Same incremental strategy as before: prove the whole architecture — Rust/SQLite local storage, atomic outbox, direct-to-Postgres sync, local auth, Tauri commands, TypeScript orchestration — end-to-end on the single simplest feature (Categories) before expanding to the other ~20 feature areas in later phases.

## 4. Architecture overview

```
┌─────────────────────────────┐
│  Tauri desktop app          │
│                              │
│  React (existing src/       │◄──invoke()──┐
│  features/*, unchanged)     │              │
│                              │              ▼
│  src/data/repositories-     │      ┌─────────────────┐
│  tauri/*, src/auth-tauri/*  │      │  Rust (src-tauri)│
│  (new, thin, invoke()-based)│      │  - db.rs (2 pools)│
└─────────────────────────────┘      │  - auth.rs        │
                                      │  - commands/*.rs   │
                                      └────────┬──────────┘
                                               │
                        ┌──────────────────────┼───────────────────────┐
                        ▼                                              ▼
              local SQLite file                              remote Postgres
              (offline cache + outbox,                        (shared source of truth,
               always available)                               reachable when online)
```

No Express, no Drizzle, no HTTP hop for sync. Rust is the only thing that ever touches either database.

## 5. Auth model — local identity check, not network auth

There is no API left to issue or validate a session/JWT against, so "login" is not a network authentication event — it's a **local identity check**, answering "which staff member is sitting at this terminal right now," for role-gating the UI (admin vs. cashier). Concretely:

- A Rust `login(email, password)` command queries the `users` table directly over the Postgres connection pool, and verifies the password with the `argon2` crate (`argon2id`, same cost parameters already chosen in the superseded design: time cost 3, memory cost 65536 KiB) — porting the algorithm, not the transport.
- On success, the user's id/name/role lives only in React state (`AuthProvider`) for the current app run — it is not cached in SQLite. Only a bare "remembered user id" persists across restarts, via the OS keychain (see below); resolving that id back into full user details on the next launch would need a lookup command that doesn't exist yet, so a restart is currently treated as signed-out until `signIn` runs again — re-fetching full user details after a restart is explicitly out of Phase 1 scope.
- The OS keychain (`keyring` crate — Credential Manager on Windows) stores only a "remembered user id" for convenience across app restarts — not a bearer token, since there's no API endpoint left that a bearer token would be presented to. Logging out clears it.
- Role-gating (admin-only screens/actions) is enforced in the React layer the same way it always was (`RequireRole`-equivalent) — but as §2 states, this is a UI convenience now, not a security boundary, since the same Postgres credential is available to the whole app regardless of which "user" is locally remembered.

## 6. Data model

Same shape on both sides — this symmetry is deliberate, so Rust's upsert/last-write-wins logic doesn't need to translate between two different schemas:

**Postgres (remote, shared):**
```sql
users (
  id uuid primary key default gen_random_uuid(),
  email text not null unique,
  password_hash text not null,
  name text not null,
  role text not null check (role in ('admin','cashier')),
  active boolean not null default true,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

categories (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  sort_order integer not null default 0,
  active boolean not null default true,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
```

**SQLite (local, per-device):**
```sql
categories (
  id text primary key,
  name text not null,
  sort_order integer not null,
  active integer not null,
  updated_at text not null
);

outbox (
  id integer primary key autoincrement,
  table_name text not null,
  op text not null check (op in ('upsert','delete')),
  entity_id text not null,
  payload_json text not null,
  client_updated_at text not null
);

sync_state (
  key text primary key,
  value text not null
);
```

Both schemas are managed by `sqlx::migrate!()` — one migration set targets local SQLite (run automatically on app startup, no manual step for end users), a separate migration set targets Postgres (run once against a fresh database, same "hand-applied, verified empty first" discipline the superseded design used for its Drizzle migrations).

## 7. Rust module layout

```
src-tauri/
  Cargo.toml
  tauri.conf.json
  migrations/
    sqlite/0001_init.sql
    postgres/0001_init.sql
  src/
    main.rs
    db.rs                 # two sqlx pools: local SQLite + remote Postgres
    auth.rs                # login/logout Tauri commands, keyring read/write
    commands/
      categories.rs         # list/create/update/deactivate — local write + outbox insert, one sqlx transaction
      sync.rs               # drain_and_push(), pull_and_apply() — both direct-to-Postgres
```

Every write command wraps its local table write and its `outbox` insert in one `sqlx::Transaction` against the local SQLite pool — this is the concrete correctness improvement over the superseded Dexie design (a crash between the two is now impossible; it rolls back both or neither).

## 8. Sync mechanism

1. TypeScript calls `invoke("drain_and_push")` on a timer (`setInterval`, matching the cadence already chosen in the superseded design) and on the `window.online` event.
2. Rust's `drain_and_push` reads pending `outbox` rows (oldest first) and, for each, executes the equivalent SQL directly against the Postgres pool — `INSERT`/`UPDATE` on `categories` — instead of an HTTP POST to an API that no longer exists. On success it deletes the local outbox row; on the first failure it stops draining, preserving ordering (same stop-on-first-failure discipline as the superseded design's `SyncEngine`).
3. TypeScript also calls `invoke("pull_and_apply")` periodically: Rust queries Postgres for rows with `updated_at` newer than the local `sync_state` cursor, upserts them into local SQLite (last-write-wins), and advances the cursor.
4. TypeScript owns *when* to trigger both of these (timer + online-detection) — reimplementing that in native Rust would add real complexity (a background thread, polling network state) for no behavioral gain, matching the reasoning in the reference project.

## 9. TypeScript layer

- `src/features/categories/CategoriesPage.tsx` — **unchanged**. This is the load-bearing proof that swapping the entire backend/transport requires zero feature-code changes.
- `src/data/repositories-tauri/categories.ts` (new) — same public shape as every prior version (`watchAll(cb): Unsubscribe`, `save(id, data): Promise<string>`, `deactivate(id): Promise<void>`), internally calling `invoke("list_categories")` / `invoke("create_category", ...)` / etc. via `@tauri-apps/api`.
- `src/auth-tauri/AuthProvider.tsx` (new) — same `AuthCtx` shape (`user`, `uid`, `loading`, `isAdmin`, `signIn`, `signOutUser`) as every prior version. `signIn` calls `invoke("login", { email, password })`; initial load calls `invoke("get_remembered_user")`.
- A small sync-orchestration module (TS) — timer + `window.online` listener calling `invoke("drain_and_push")` / `invoke("pull_and_apply")`.

## 10. Cleanup — removed entirely, not adapted

- `server/` (Express, Drizzle, all of Tasks 1-4's work)
- `electron/` (main.cjs, preload.cjs) and its npm scripts (`electron:dev`, `electron:build`, electron-builder config)
- `src/data/local/` (Dexie/outbox interfaces + implementations, Task 5)
- `src/data/repositories-postgres/`, `src/auth-postgres/`, `src/app-postgres/`, `postgres.html` (Tasks 7-9)
- Firebase remnants inherited from `dev`: `firebase/`, `firebase.json`, `.firebaserc`, `firestore.rules`, `firestore.indexes.json`, `src/data/firebase.ts`, and any Firestore-based repositories/auth under `src/data/repositories/` and `src/auth/` once the Tauri equivalents are proven — full removal of the Firestore path is a later-phase decision once more than Categories is proven, not part of this Phase 1 diff.
- `docker-compose.yml` — **removed** (revised from an earlier version of this spec). This machine already runs Postgres natively as a Windows service; a Docker container fighting over the same port added friction with no benefit. Dev/test now points `DATABASE_URL` straight at that native install (a dedicated `novapos` database, not shared with any other project); a real deployment still points at its own connection string exactly as before — this change only affects local dev convenience, not the architecture.

## 11. Testing strategy

- **Rust:** `cargo test` unit tests per command module (rate/business logic where relevant, outbox-transaction correctness, last-write-wins merge logic) using `sqlx::SqlitePool::connect(":memory:")` for local-storage tests, and a dedicated local Postgres database (native install, not Docker — see §10) for sync-correctness tests.
- **TypeScript:** Vitest unit tests for the repository/auth/sync-orchestration modules, with Rust `invoke()` calls mocked at the boundary — same pattern already used successfully for the superseded design's client-side tests.
- **Manual verification checklist** (run against the real built Tauri app, not just tests): login as a seeded admin; create a category online, confirm the row lands in real Postgres; go offline, create a category, confirm an `outbox` row exists locally; reconnect, confirm the outbox drains and the row appears in Postgres; confirm a second device/instance pulling from the same Postgres sees the first device's changes.

## 12. Out of scope for this plan

- Any feature area beyond Categories (Products, Sales, Customers, Purchases, Reports, etc.) — later phases, once this pattern is proven.
- Postgres role/grant hardening beyond the default embedded-credential model (§2) — revisit if the deployment model changes.
- Removing the Firestore-based `src/data/repositories/*`/`src/auth/*` and the `dev`/`feature/novapos-v1` branch's Electron/Firebase setup — those remain untouched production code on their own branch; only this experiment branch's now-obsolete Postgres/Dexie/Electron work (§10) is being removed.

## 13. Self-review

- **Placeholder scan:** no TBDs; every section states concrete values (argon2 cost params, table shapes, module paths) carried forward from the superseded spec where unchanged.
- **Internal consistency:** §2's accepted trade-off is referenced consistently in §5 (auth) and §10 (cleanup) rather than contradicted — the auth model explicitly is not a security boundary, and the design doesn't pretend otherwise anywhere else.
- **Scope check:** single subsystem (the desktop app's data/sync/auth architecture), Categories-only — appropriately sized for one implementation plan, consistent with §3's explicit scope statement.
- **Ambiguity check:** "remove electron and web" is resolved concretely in §10 as a file-level list, not left as a vague intention.
