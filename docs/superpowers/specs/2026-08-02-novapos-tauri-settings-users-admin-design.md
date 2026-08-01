# NovaPOS Tauri Desktop — Settings: Users Admin Phase Design

## 1. Goal

Make `usersRepo.save`/`createWithAuth` real in the Tauri build, so `UsersTab.tsx`/`UserFormDialog.tsx` (already rendered today via the already-wired `/settings` route, currently throwing a caught/toasted error on every write attempt) actually work. This is the final remaining feature area before the Firebase/API-server code becomes eligible for deletion, per the project's standing end-state (`project_firebase_deprecation` memory).

No new route wiring is needed — `/settings` and `SettingsPage`'s three tabs are already reachable; only the backend behind two of `usersRepo`'s five methods (`save`, `createWithAuth`) changes from a throwing stub to a real implementation. `watch`/`get` remain throwing stubs: confirmed via grep that neither is called anywhere reachable in the Tauri build (the one caller, `AuthProvider.tsx`'s `usersRepo.watch`, is the Firebase-only auth provider, aliased away for Tauri — `auth-tauri/AuthProvider.tsx` never touches `usersRepo` at all).

## 2. Scope

**In scope:** `create_user`/`update_user` Rust commands, real `usersRepo.save`/`createWithAuth` in `repositories-tauri/users.ts` (finally giving the dormant `refreshListeners` scaffold — sitting unused since the Reports phase, guarded by a `@ts-expect-error TS6133` — its first real caller).

**Out of scope:** any change to `UsersTab.tsx`, `UserFormDialog.tsx`, `SettingsPage.tsx` (real, unmodified, already reachable); `usersRepo.watch`/`.get` (no caller exists); password reset (no such flow exists in the real Firebase app either — nothing to port); server-side role/authorization enforcement (this codebase's established, consistent convention is UI-level-only authorization everywhere — `list_users` already has none, and inventing enforcement here would be a new, inconsistent precedent, not a gap to close); any new migration (the `users` table already exists in both Postgres, since `0001_init.sql`, and local SQLite, since the Reports phase's `0012_users.sql` mirror).

## 3. The core design decision: direct-to-Postgres, matching `login`, not the outbox pattern

Confirmed with the user: `create_user`/`update_user` write directly to Postgres — the same architectural family as `auth.rs`'s existing `login` (direct Postgres, no local SQLite involvement, no outbox) — rather than the local-write-then-outbox-then-sync pattern every other entity in this app uses.

**Why this, not the standard pattern:** the Reports phase deliberately excluded `password_hash`/`email` from the local SQLite `users` mirror as a security decision ("password_hash never belongs on a synced local SQLite file"). Routing user creation through the standard local-write+outbox pattern would force a choice between reversing that decision or inventing a new, nowhere-else-used shape (a local row and an outbox payload that don't match). Direct-to-Postgres avoids both: `password_hash` is computed in Rust (via the already-existing `hash_password()`, same Argon2 cost parameters as `login`) and never leaves Postgres.

**The tradeoff, accepted explicitly:** `create_user`/`update_user` require live Postgres connectivity — no offline user administration. This mirrors `login`'s own existing limitation (no offline login beyond the "remembered user" convenience, which resolves nothing further) rather than introducing a new one.

**Immediate local visibility, without local password storage:** after the Postgres write succeeds (authoritative, always first), the command also writes the non-sensitive fields (`id, name, role, active, updated_at`) directly into the local SQLite `users` mirror — no outbox entry, no transaction pairing the two writes (this is the one write path in this entire codebase with neither, precisely because there is no outbox entry for it by design). This is what makes a newly created or edited user show up immediately in `UsersTab`'s list via `refreshListeners()`'s subsequent `list_users` (local-only) read, instead of waiting for the next periodic `pull_users` sync tick. The two writes are sequential, not wrapped in any partial-failure-tolerance logic: if the local mirror write fails after Postgres already succeeded, the command surfaces that error like any other step, matching every other command's plain sequential-`?`-propagation style — no special-casing invented for this edge case. (In practice `pull_users` would still self-heal the local mirror on its next tick even if this happened, but the command's own error-handling code does not treat this case specially.)

**Why this composes cleanly with existing infrastructure:** `pull_users` (built in the Reports phase, unchanged by this phase) already does last-write-wins-by-`updated_at` from Postgres — so a user created/updated directly in Postgres by this phase's commands propagates to every *other* device's local mirror via the exact same, already-proven mechanism, with zero changes needed there. And because `login` is itself Postgres-direct, a newly created user can log in from any device immediately, before any device's local mirror has even caught up — a stronger consistency guarantee than every other entity in this app gets, which is appropriate for something as consistency-sensitive as "who can log in."

## 4. Rust commands

```rust
async fn do_create_user(remote: &PgPool, local: &SqlitePool, email: String, password: String, name: String, role: String, active: bool) -> Result<User, String>
async fn do_update_user(remote: &PgPool, local: &SqlitePool, id: String, name: String, role: String, active: bool) -> Result<User, String>
```

Both take `remote: State<'_, PgPool>` and `local: State<'_, SqlitePool>` together in their `#[tauri::command]` wrappers — an already-precedented pattern in this codebase (`sync.rs`'s `drain_and_push`/`pull_and_apply` commands already take both pool types simultaneously).

`do_create_user`: hash the password via `crate::auth::hash_password`, `INSERT INTO users (email, password_hash, name, role, active) VALUES (...) RETURNING id::text` against Postgres (letting the `email` column's existing `UNIQUE` constraint reject a duplicate email with a normal Postgres error, surfaced as-is — matching this codebase's established `.map_err(|e| e.to_string())` convention everywhere else, no special-cased duplicate-email message), then `INSERT ... ON CONFLICT(id) DO UPDATE` the same `id, name, role, active, updated_at` into the local SQLite mirror, then return the `User`.

`do_update_user`: preflight-check the user exists in Postgres (fail loudly on an unknown id — matching `update_supplier`'s established convention — before mutating anything), `UPDATE users SET name = ..., role = ..., active = ..., updated_at = now()` against Postgres, then the same local-mirror upsert, then return the updated `User`.

No new `User` struct needed — reuses the one already built in the Reports phase (`id, name, role, active`, no `email`/`password_hash`, matching `userSchema`'s TS shape exactly).

## 5. `usersRepo` (TypeScript)

`save(uid, data)` → `invoke("update_user", { id: uid, name: data.name, role: data.role, active: data.active })`, then `refreshListeners()`.

`createWithAuth(email, password, data)` → `invoke("create_user", { email, password, name: data.name, role: data.role, active: data.active })`, then `refreshListeners()`. (`data.active` is always `true` in current UI usage — `UserFormDialog.tsx` always passes `active: true` — but the parameter stays generic, matching the real Firestore repo's own generic `createWithAuth(email, password, data: UserDoc)` signature exactly.)

`refreshListeners` — already exists (dormant since the Reports phase, guarded by `// @ts-expect-error TS6133: unused until a future Users-admin save()/deactivate() calls it`) — this phase removes that guard, since it now has real callers. If `tsc -b --noEmit` reports the `@ts-expect-error` as now-unnecessary (`reportUnusedTsExpectErrorDirective`, already confirmed active in this project), that is the expected, self-cleaning signal this design predicted — remove the directive, not the function.

`watch`, `.get` remain unchanged, throwing stubs — no caller exists.

## 6. Testing

Rust: `create_user`/`update_user` tests need both a real Postgres pool and a local SQLite pool — unlike most command tests (local-SQLite-only), these mirror `sync.rs`'s dual-pool test shape, since the commands genuinely write to both. Cover: a created user is retrievable via Postgres AND immediately visible via the local `list_users`; a duplicate email is rejected without corrupting either store; updating an unknown id fails loudly before writing anything; a second `update_user` call genuinely changes `role`/`active` in both stores.

TypeScript: `usersRepo.save`/`createWithAuth` tests mirroring the established `categories.ts`/`settings.ts` pattern — genuine re-broadcast-after-mutation tests (a callback registered via `watchAll` receives fresh data after a `save`/`createWithAuth` call), not just a resolves-without-throwing check, since that is exactly the class of bug the whole-phase review caught in the Settings/Business+Invoicing phase.

Frontend: extend the existing `TauriApp.test.tsx` `/settings` coverage (or a new dedicated test) proving a full create-user flow works end-to-end through the real route tree — sign in as admin, navigate to Settings, open the New User dialog, submit, assert the new user appears in the list.

## 7. Deferred scope, explicitly

- Password reset — no such flow exists in the real Firebase app; nothing to port.
- Server-side authorization enforcement on any command — consistent with every other command in this codebase.
- Any change to the local `users` mirror's excluded fields (`email`, `password_hash`) — this phase's whole design exists specifically to avoid ever needing to add them.
