# Username + PIN Authentication — Design

## 1. Goal

Replace email+password login and user creation with username+4-digit-PIN, throughout the Tauri desktop app. This is a field swap on top of the existing architecture — direct-to-Postgres auth, argon2 hashing, the Rust command layer — not a rearchitecture. Modeled loosely on `C:\Users\mresh\Desktop\pool-managemnt\apps\desktop`'s username+PIN pattern (its `PinInput` component and Zod PIN schema), though that project's actual login network flow (JWT via a separate Express API) doesn't apply here — novapos has no API server.

## 2. Decisions made

- **PIN: 4 digits, no strength validation.** Matches the reference app; a local desktop POS doesn't need to reject "1234"/"0000".
- **`email` column is dropped entirely** from the `users` table, replaced by `username`. Not kept as a vestigial optional field.
- **Clean breaking migration.** Only test/seed data exists in Postgres today; the migration deletes all `users` rows rather than backfilling usernames from emails. Re-seed via `cargo run --bin seed` (updated) or the Settings → Users page afterward.
- **Username format: non-empty, trimmed, case-insensitive unique.** No character restrictions — mirrors exactly how `email` is validated today (trim + lowercase + unique).
- **PIN input UI: the reference app's `PinInput` component (hidden numeric field + 4 dot indicators) ported to both the login page and the admin's create-user dialog.**

## 3. Explicitly out of scope

- **`Customer.email`** (`src/data/schemas.ts`'s `customerSchema`, `src/data/repositories/customers.ts`, `src-tauri/src/commands/customers.rs`, `src-tauri/src/models.rs`'s `Customer.email`) — an unrelated business-contact field on the Customer entity. Not touched.
- **PIN reset for an existing user.** No such capability exists today for passwords either — `UsersTab.tsx` only toggles active/inactive, and `update_user` only ever touched name/role/active. This plan preserves that: `update_user` stays untouched.
- **Live session revocation, Tauri e2e coverage, the missing error boundary** — pre-existing accepted gaps from the Firebase-removal cleanup, unrelated to this change.

## 4. Data layer

New migration `src-tauri/migrations/postgres/0011_username_pin_auth.sql`:

```sql
DELETE FROM users; -- test/seed data only; re-seed after this migration runs
ALTER TABLE users DROP COLUMN email;
ALTER TABLE users ADD COLUMN username text NOT NULL;
ALTER TABLE users ADD CONSTRAINT users_username_key UNIQUE (username);
ALTER TABLE users RENAME COLUMN password_hash TO pin_hash;
```

No SQLite migration needed — the local mirror table (`src-tauri/migrations/sqlite/0012_users.sql`) only ever stored `id, name, role, active, updated_at`; it never mirrored email/password_hash and won't mirror username/pin_hash either (`upsert_local_user_mirror` in `commands/users.rs` stays as-is).

## 5. Rust backend

**`src-tauri/src/auth.rs`:**
- `hash_password`/`verify_password` → `hash_pin`/`verify_pin`. Same argon2id implementation and cost params — only the name changes, since these now hash a 4-digit PIN, not a password.
- `do_login`/`login` command: params `email, password` → `username, pin`. Query becomes `SELECT id::text, pin_hash, name, role, active FROM users WHERE lower(username) = lower($1)`. Error message: `"Invalid email or password"` → `"Invalid username or PIN"`.
- Tests: rewrite the 4 existing `do_login` tests' literals (`admin@example.com` → `"admin"`, `"s3cret-pass"` → `"1234"`, etc.) and the two `hash_password`/`verify_password`-named unit tests to call the renamed functions.

**`src-tauri/src/commands/users.rs`:**
- `do_create_user`/`create_user`: params `email, password` → `username, pin`. Validation: `password.len() < 6` → 4-digit-numeric check, e.g. `if pin.len() != 4 || !pin.chars().all(|c| c.is_ascii_digit()) { return Err("PIN must be 4 digits".to_string()); }`. `username.trim().to_lowercase()` replaces the email normalization. Insert becomes `INSERT INTO users (username, pin_hash, name, role, active) ...`.
- `do_update_user`/`update_user`: **unchanged** (never touched email/password).
- Tests: rewrite all `do_create_user`/`create_user` test literals and the duplicate-email/short-password tests to their username/PIN equivalents (`create_user_rejects_a_duplicate_username...`, `create_user_rejects_a_pin_that_isnt_4_digits...`, `create_user_normalizes_username_to_lowercase...`). `cleanup_test_user` helper's `DELETE FROM users WHERE email = $1` → `WHERE username = $1`.

**`src-tauri/src/bin/seed.rs`:** seed admin insert becomes `username: "admin"`, `pin: hash_pin("1234")` (via the renamed function) instead of `email: "admin@novapos.test"`, `password: "admin123"`.

**`src-tauri/src/commands/sync.rs`:** `insert_test_user`'s internal query (line ~2268-2286) changes column names (`email`→`username`, `password_hash`→`pin_hash`, keeping the same hardcoded `'x'` placeholder hash) and its cleanup query (`DELETE FROM users WHERE email = $1`→`WHERE username = $1`). The 22 call sites are untouched — they just pass an arbitrary unique string, which serves equally well as a username as it did an email.

## 6. Frontend

**New `src/components/ui/pin-input.tsx`:** port of the reference app's `PinInput` — a visually-hidden `<input type="password" inputMode="numeric" maxLength={4}>` capturing keystrokes, plus 4 dot `<span>` indicators that fill in as digits are typed. Takes the same `id`/`value`/`onChange`/`autoFocus`/`aria-invalid` props so it stays keyboard- and label-accessible (`screen.getByLabelText("PIN")` must keep working in tests). Uses this project's existing `@/lib/utils` `cn` helper (already present, same as the reference project's).

**`src/auth/LoginPage.tsx`:** `email`/`password` state and `Input` fields → `username`/`pin` state, a `username` text `Input` plus `PinInput` (labelled "PIN").

**`src/auth/AuthProvider.tsx`:** `signIn(email, password)` → `signIn(username, pin)`; `invoke("login", { email, password })` → `invoke("login", { username, pin })`.

**`src/features/settings/UserFormDialog.tsx`:** `newUserSchema` — `email: z.email()` → `username: z.string().min(1, "Required")`, `password: z.string().min(6, ...)` → `pin: z.string().regex(/^\d{4}$/, "PIN must be 4 digits")`. Form fields: email `Input` → username `Input`, password `Input` → `PinInput`. `usersRepo.createWithAuth(data.email, data.password, ...)` → `usersRepo.createWithAuth(data.username, data.pin, ...)`.

**`src/data/repositories/users.ts`:** `createWithAuth(email: string, password: string, data: UserDoc)` → `createWithAuth(username: string, pin: string, data: UserDoc)`; `invoke("create_user", { email, password, ... })` → `invoke("create_user", { username, pin, ... })`.

**`src/data/schemas.ts`, `UserDoc`/`userSchema`:** untouched — email/password were always account-creation-only params passed alongside the doc, never part of the persisted doc shape (still just `name`/`role`/`active`).

## 7. Tests to update (frontend)

- **`src/auth/AuthProvider.test.tsx`:** the `signIn` test's call (`ctx!.signIn("admin@example.com", "s3cret-pass")`) and its `expect(invokeMock).toHaveBeenCalledWith("login", { email, password })` assertion become username/pin.
- **`src/data/repositories/users.test.ts`:** both `createWithAuth` tests' literal args and the `create_user` invoke-assertion become username/pin.
- **`src/app/App.test.tsx`:** the largest test-surface change. No shared login helper exists — each of the ~9 test cases that log in repeats `screen.getByLabelText("Email")`/`"Password"` inline (lines ~69, 88-89, 116-117, 150-151, 182-183, 207-208, 236-237, 272-273, 300-301, 343-344, 355-356). All become `getByLabelText("Username")`/`getByLabelText("PIN")` with `"admin"`/`"1234"` (or `"cashier"`/matching PIN for the cashier-login tests) in place of the email/password literals. The one test creating a user via the Settings page (`"creates a new user via the Settings page..."`, ~line 310-356) also has a mocked `create_user` call asserting `{ email: "cashier2@novapos.test", password: "cashier123", ... }` (line ~330-331) that becomes `{ username: "cashier2", pin: "5678", ... }` (or similar), plus whatever UI interaction fills in the new user's username/PIN fields in that same test.

## 8. Verification strategy

Same as every prior phase: `npx tsc -b --noEmit`, `npm test`, `npm run lint`, `cd src-tauri && cargo test --lib -- --test-threads=1`, and a manual `npm run desktop:dev` boot check exercising a real login with the new seeded username/PIN.
