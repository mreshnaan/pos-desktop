# Server-Side Auth Enforcement Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close the authorization gap where `list_sales`, `search_sales_by_invoice_no`, `get_my_sales_total`, and `list_users` trust caller-supplied identity with no server-side check, by adding a single in-memory session established at login and enforced at those 4 command wrappers.

**Architecture:** A `SessionState(Mutex<Option<CurrentUser>>)` is registered as Tauri-managed state, written by `login` on success and cleared by `forget_user`. Two pure, unit-testable helper functions (`require_admin`, `scope_cashier_filter`) encode the actual authorization decisions. The 4 affected `#[tauri::command]` wrappers call these helpers before delegating to their existing, unchanged `do_*` business-logic functions.

**Tech Stack:** Rust (Tauri, `std::sync::Mutex`), existing `cargo test` suite.

## Global Constraints

- No behavior change for admin sessions, or for any already-correct non-admin call — the frontend already always sends the caller's own id today.
- Mismatches are rejected with an explicit `Err(String)`, never silently corrected — consistent with this codebase's established "fail loudly at trust boundaries" convention.
- `do_login`, `do_list_sales`, `do_search_sales_by_invoice_no`, `do_get_my_sales_total`, and `do_list_users` keep their exact current signatures — zero changes to already-tested business logic. All enforcement lives in the thin `#[tauri::command]` wrapper layer.
- After every task, run `cd src-tauri && cargo build --tests && cargo test` and confirm both are clean before committing.

---

### Task 1: Add `SessionState`, wire it into `login` and `forget_user`

**Files:**
- Modify: `src-tauri/src/auth.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `pub struct SessionState(pub Mutex<Option<CurrentUser>>)` at `crate::auth::SessionState`, registered as Tauri-managed state.

- [ ] **Step 1: Add the session state type**

In `src-tauri/src/auth.rs`, add near the top (after the existing `use` statements, before `KEYRING_SERVICE`):

```rust
use std::sync::Mutex;
```

Add after the `CurrentUser` struct definition:

```rust
pub struct SessionState(pub Mutex<Option<CurrentUser>>);
```

- [ ] **Step 2: Write `login` into the session on success**

Replace the existing `login` command:

```rust
#[tauri::command]
pub async fn login(pool: State<'_, PgPool>, username: String, pin: String) -> Result<CurrentUser, String> {
    do_login(pool.inner(), &username, &pin).await
}
```

with:

```rust
#[tauri::command]
pub async fn login(
    pool: State<'_, PgPool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
) -> Result<CurrentUser, String> {
    let user = do_login(pool.inner(), &username, &pin).await?;
    *session.0.lock().unwrap() = Some(user.clone());
    Ok(user)
}
```

- [ ] **Step 3: Clear the session on `forget_user`**

Replace:

```rust
#[tauri::command]
pub fn forget_user() -> Result<(), String> {
    match keyring_entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
```

with:

```rust
#[tauri::command]
pub fn forget_user(session: State<'_, SessionState>) -> Result<(), String> {
    *session.0.lock().unwrap() = None;
    match keyring_entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
```

- [ ] **Step 4: Register the state in `lib.rs`**

In `src-tauri/src/lib.rs`, inside the `.setup(|app| { ... })` closure, after the existing `handle.manage(remote_pool);` line, add:

```rust
handle.manage(auth::SessionState(std::sync::Mutex::new(None)));
```

(Check the top of `lib.rs` — `pub mod auth;` is already declared, so `auth::SessionState` resolves without a new import.)

- [ ] **Step 5: Build and test**

Run: `cd src-tauri && cargo build --tests && cargo test`
Expected: builds clean, all existing tests pass unchanged. `do_login`'s tests are untouched (they call `do_login` directly, not the `login` wrapper) — this step adds zero new automated tests, per this plan's Global Constraints (the wrapper layer is untested-by-design in this codebase). Manual verification of the session write/clear happens in Task 6.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/auth.rs src-tauri/src/lib.rs
git commit -m "feat(backend): add in-memory session set on login, cleared on logout"
```

---

### Task 2: Add `require_admin`/`scope_cashier_filter` with tests (TDD)

**Files:**
- Modify: `src-tauri/src/auth.rs`

**Interfaces:**
- Produces: `pub(crate) fn require_admin(session: Option<&CurrentUser>) -> Result<(), String>`, `pub(crate) fn scope_cashier_filter(session: Option<&CurrentUser>, requested: Option<&str>) -> Result<Option<String>, String>`.

- [ ] **Step 1: Write the failing tests**

Add to `src-tauri/src/auth.rs`'s existing `#[cfg(test)] mod tests { ... }` block (after the existing tests, before the closing brace):

```rust
    fn admin() -> CurrentUser {
        CurrentUser { id: "admin-1".to_string(), name: "Admin".to_string(), role: "admin".to_string(), active: true }
    }

    fn cashier() -> CurrentUser {
        CurrentUser { id: "cashier-1".to_string(), name: "Cashier".to_string(), role: "cashier".to_string(), active: true }
    }

    #[test]
    fn require_admin_rejects_no_session() {
        assert!(require_admin(None).is_err());
    }

    #[test]
    fn require_admin_rejects_a_cashier_session() {
        let u = cashier();
        assert!(require_admin(Some(&u)).is_err());
    }

    #[test]
    fn require_admin_accepts_an_admin_session() {
        let u = admin();
        assert!(require_admin(Some(&u)).is_ok());
    }

    #[test]
    fn scope_cashier_filter_rejects_no_session() {
        assert!(scope_cashier_filter(None, Some("cashier-1")).is_err());
    }

    #[test]
    fn scope_cashier_filter_lets_an_admin_session_pass_any_requested_value_through() {
        let u = admin();
        assert_eq!(scope_cashier_filter(Some(&u), Some("someone-else")).unwrap(), Some("someone-else".to_string()));
        assert_eq!(scope_cashier_filter(Some(&u), None).unwrap(), None);
    }

    #[test]
    fn scope_cashier_filter_accepts_a_cashier_session_requesting_its_own_id() {
        let u = cashier();
        assert_eq!(scope_cashier_filter(Some(&u), Some("cashier-1")).unwrap(), Some("cashier-1".to_string()));
    }

    #[test]
    fn scope_cashier_filter_rejects_a_cashier_session_requesting_a_different_id() {
        let u = cashier();
        assert!(scope_cashier_filter(Some(&u), Some("someone-else")).is_err());
    }

    #[test]
    fn scope_cashier_filter_rejects_a_cashier_session_requesting_no_id() {
        let u = cashier();
        assert!(scope_cashier_filter(Some(&u), None).is_err());
    }
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd src-tauri && cargo test require_admin scope_cashier_filter`
Expected: compile error (`require_admin`/`scope_cashier_filter` not found) — confirms the tests are wired up before the functions exist.

- [ ] **Step 3: Implement the two functions**

Add to `src-tauri/src/auth.rs`, after `pub struct SessionState(...)`:

```rust
pub(crate) fn require_admin(session: Option<&CurrentUser>) -> Result<(), String> {
    match session {
        Some(u) if u.role == "admin" => Ok(()),
        Some(_) => Err("admin access required".to_string()),
        None => Err("not authenticated".to_string()),
    }
}

pub(crate) fn scope_cashier_filter(
    session: Option<&CurrentUser>,
    requested: Option<&str>,
) -> Result<Option<String>, String> {
    match session {
        None => Err("not authenticated".to_string()),
        Some(u) if u.role == "admin" => Ok(requested.map(|s| s.to_string())),
        Some(u) => match requested {
            Some(r) if r == u.id => Ok(Some(u.id.clone())),
            _ => Err("cashier_id does not match the authenticated session".to_string()),
        },
    }
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test require_admin scope_cashier_filter`
Expected: all 8 new tests PASS.

- [ ] **Step 5: Full build and test**

Run: `cd src-tauri && cargo build --tests && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/auth.rs
git commit -m "feat(backend): add require_admin/scope_cashier_filter authorization checks"
```

---

### Task 3: Enforce `list_users`

**Files:**
- Modify: `src-tauri/src/commands/users.rs`

**Interfaces:**
- Consumes: `crate::auth::{require_admin, SessionState}` (Tasks 1-2).

- [ ] **Step 1: Add the import**

In `src-tauri/src/commands/users.rs`, add to the top `use` block:

```rust
use crate::auth::{require_admin, SessionState};
```

- [ ] **Step 2: Update the wrapper**

Replace:

```rust
#[tauri::command]
pub async fn list_users(pool: State<'_, SqlitePool>) -> Result<Vec<User>, String> {
    do_list_users(pool.inner()).await
}
```

with:

```rust
#[tauri::command]
pub async fn list_users(pool: State<'_, SqlitePool>, session: State<'_, SessionState>) -> Result<Vec<User>, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_list_users(pool.inner()).await
}
```

- [ ] **Step 3: Build and test**

Run: `cd src-tauri && cargo build --tests && cargo test`
Expected: builds clean. `do_list_users`'s existing tests are untouched (they call `do_list_users` directly). No new automated test for the wrapper itself, per this plan's Global Constraints — covered by Task 6's manual verification.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/commands/users.rs
git commit -m "feat(backend): require an admin session for list_users"
```

---

### Task 4: Enforce `list_sales`, `search_sales_by_invoice_no`, `get_my_sales_total`

**Files:**
- Modify: `src-tauri/src/commands/sales.rs`

**Interfaces:**
- Consumes: `crate::auth::{scope_cashier_filter, SessionState}` (Tasks 1-2).

- [ ] **Step 1: Add the import**

In `src-tauri/src/commands/sales.rs`, add to the top `use` block:

```rust
use crate::auth::{scope_cashier_filter, SessionState};
```

- [ ] **Step 2: Update `list_sales`**

Replace:

```rust
#[tauri::command]
pub async fn list_sales(
    pool: State<'_, SqlitePool>,
    filters: SaleFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<SaleWithLines>, Option<String>), String> {
    do_list_sales(pool.inner(), filters, after, page_size).await
}
```

with:

```rust
#[tauri::command]
pub async fn list_sales(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    mut filters: SaleFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<SaleWithLines>, Option<String>), String> {
    filters.cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), filters.cashier_id.as_deref())?;
    do_list_sales(pool.inner(), filters, after, page_size).await
}
```

- [ ] **Step 3: Update `search_sales_by_invoice_no`**

Replace:

```rust
#[tauri::command]
pub async fn search_sales_by_invoice_no(
    pool: State<'_, SqlitePool>,
    prefix: String,
    max: i64,
    cashier_id: Option<String>,
) -> Result<Vec<SaleWithLines>, String> {
    do_search_sales_by_invoice_no(pool.inner(), prefix, max, cashier_id).await
}
```

with:

```rust
#[tauri::command]
pub async fn search_sales_by_invoice_no(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    prefix: String,
    max: i64,
    cashier_id: Option<String>,
) -> Result<Vec<SaleWithLines>, String> {
    let cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), cashier_id.as_deref())?;
    do_search_sales_by_invoice_no(pool.inner(), prefix, max, cashier_id).await
}
```

- [ ] **Step 4: Update `get_my_sales_total`**

Find the wrapper (near `do_get_my_sales_total`):

```rust
#[tauri::command]
pub async fn get_my_sales_total(
    pool: State<'_, SqlitePool>,
    cashier_id: String,
    date_from: String,
    date_to: String,
) -> Result<(i64, i64), String> {
    do_get_my_sales_total(pool.inner(), cashier_id, date_from, date_to).await
}
```

Replace with:

```rust
#[tauri::command]
pub async fn get_my_sales_total(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    cashier_id: String,
    date_from: String,
    date_to: String,
) -> Result<(i64, i64), String> {
    let cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), Some(cashier_id.as_str()))?
        .expect("scope_cashier_filter always returns Some when requested is Some");
    do_get_my_sales_total(pool.inner(), cashier_id, date_from, date_to).await
}
```

(`scope_cashier_filter` only ever returns `Ok(None)` when `requested` is `None`; since this wrapper always passes `Some(&cashier_id)`, the `.expect()` never panics in practice — it documents that invariant rather than silently unwrapping.)

- [ ] **Step 5: Build and test**

Run: `cd src-tauri && cargo build --tests && cargo test`
Expected: builds clean, all tests pass. `do_list_sales`/`do_search_sales_by_invoice_no`/`do_get_my_sales_total`'s existing tests are untouched.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sales.rs
git commit -m "feat(backend): enforce cashier_id scoping in list_sales, search_sales_by_invoice_no, get_my_sales_total"
```

---

### Task 5: Update comments describing the now-resolved gap

**Files:**
- Modify: `src/features/dashboard/DashboardPage.tsx`
- Modify: `src/features/invoices/InvoiceFiltersBar.tsx`
- Modify: `src/features/invoices/InvoicesPage.tsx`
- Modify: `docs/superpowers/specs/2026-08-02-code-quality-refactor-design.md`

**Interfaces:** None — comment/documentation-only, zero behavior change.

- [ ] **Step 1: `DashboardPage.tsx`**

Find the cashier-query comment block (currently reads, after the code-quality-refactor branch's correction):

```typescript
  // Cashier: summaries are admin-only (profit inside), so cashiers read their own sales for today
  // instead, via getMySalesTotal's cashier_id+date filters. This MUST stay scoped with the
  // caller's own uid — get_my_sales_total's cashier_id filter is trusted as given by the Tauri
  // command (there is no server-side check that the caller IS that cashier), so scoping happens
  // here in the frontend. It's a single DB-side aggregate read (COUNT + SUM), so unlike a capped
  // page + client-side reduce, it never undercounts a cashier with more than one page of sales
  // in a day.
```

Replace with:

```typescript
  // Cashier: summaries are admin-only (profit inside), so cashiers read their own sales for today
  // instead, via getMySalesTotal's cashier_id+date filters. get_my_sales_total now enforces this
  // server-side too (scope_cashier_filter in auth.rs rejects a cashier session requesting anyone
  // else's id) — this frontend scoping is defense in depth, not the only boundary anymore. It's a
  // single DB-side aggregate read (COUNT + SUM), so unlike a capped page + client-side reduce, it
  // never undercounts a cashier with more than one page of sales in a day.
```

- [ ] **Step 2: `InvoiceFiltersBar.tsx`**

Find:

```typescript
  // Role gate lives here (rather than an `isAdmin` prop from InvoicesPage) because it directly
  // controls whether usersRepo.watchAll fires: list_users has no server-side admin check (it
  // returns every user to any caller), so this `isAdmin` gate is the only thing preventing a
  // cashier session from firing that call — purely to avoid a pointless fetch, not a security
  // boundary. See the code-quality-refactor design doc's "Follow-up" section for the
  // known gap this reflects.
```

Replace with:

```typescript
  // Role gate lives here (rather than an `isAdmin` prop from InvoicesPage) because it directly
  // controls whether usersRepo.watchAll fires: list_users now requires an admin session
  // server-side too (require_admin in auth.rs), so this `isAdmin` gate is purely to avoid a
  // pointless fetch/round-trip for a cashier, not the only thing preventing the call from
  // succeeding. See the server-side-auth-enforcement design doc.
```

- [ ] **Step 3: `InvoicesPage.tsx`**

Find:

```typescript
  // do_list_sales has no server-side check that a caller-supplied cashier_id filter actually
  // matches the caller's own identity — it filters by whatever it's given (see
  // src-tauri/src/commands/sales.rs). So this frontend-side scoping is the ONLY thing preventing
  // a non-admin from viewing another cashier's sales: regardless of what the (admin-only-visible)
  // Cashier filter dropdown produces, force cashierUid to the caller's own uid for non-admins.
  // See the code-quality-refactor design doc's "Follow-up" section for the known gap this reflects.
```

Replace with:

```typescript
  // do_list_sales's cashier_id filter is now also enforced server-side (scope_cashier_filter in
  // auth.rs rejects a cashier session requesting anyone else's id), so this frontend-side scoping
  // is defense in depth, not the only boundary. Still force cashierUid to the caller's own uid for
  // non-admins regardless of what the (admin-only-visible) Cashier filter dropdown produces, so a
  // non-admin never even sends a mismatched request. See the server-side-auth-enforcement design doc.
```

- [ ] **Step 4: Update the code-quality-refactor design doc's Follow-up section**

In `docs/superpowers/specs/2026-08-02-code-quality-refactor-design.md`, find the `## Follow-up (explicitly out of scope)` section and add one sentence at the end of its final paragraph (after "...without changing that behavior."):

```markdown
**Update 2026-08-02: resolved.** See
`2026-08-02-server-side-auth-enforcement-design.md` — a session established
at login now backs real server-side checks on all 4 affected commands.
```

- [ ] **Step 5: Run the frontend build and tests**

Run: `npx tsc --noEmit` (or `npm run build`) and `npm test` from the repo root
Expected: no errors — this task is comment/doc-only, nothing should change functionally.

- [ ] **Step 6: Commit**

```bash
git add src/features/dashboard/DashboardPage.tsx src/features/invoices/InvoiceFiltersBar.tsx src/features/invoices/InvoicesPage.tsx docs/superpowers/specs/2026-08-02-code-quality-refactor-design.md
git commit -m "docs: update comments and follow-up note now that server-side auth enforcement is resolved"
```

---

### Task 6: Fix critical gap found in final review — `create_user`/`update_user` have no admin check

The final whole-branch review found that Tasks 1-5, while each individually correct, left the fix bypassable as a whole: `create_user` and `update_user` in `users.rs` have zero authorization check, so any caller can `invoke("update_user", { id: <own-id>, role: "admin", ... })` to self-promote, sign out/in to refresh their session's role, and then legitimately pass every check this branch added. This task closes that gap and fixes a related, lower-severity issue the same review flagged: `get_my_sales_total`'s `.expect(...)` runs while the `MutexGuard` from `session.0.lock().unwrap()` is still alive (the temporary lives to the end of the `let` statement) — a panic there would poison the mutex and brick `login`/`forget_user`/every enforced command for the rest of the process. The invariant holds today (unreachable in practice), but removing the panic path removes the risk entirely for one line of code. Also softens the code-quality-refactor design doc's "resolved" claim, which overstated what this branch actually covers (4 commands, not every admin-gated route in the app).

**Files:**
- Modify: `src-tauri/src/commands/users.rs`
- Modify: `src-tauri/src/commands/sales.rs`
- Modify: `docs/superpowers/specs/2026-08-02-code-quality-refactor-design.md`

**Interfaces:**
- Consumes: `crate::auth::{require_admin, SessionState}` (already imported in `users.rs` from Task 3), `crate::auth::scope_cashier_filter` (already imported in `sales.rs` from Task 4).

- [ ] **Step 1: Add admin enforcement to `create_user`**

In `src-tauri/src/commands/users.rs`, replace:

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

with:

```rust
#[tauri::command]
pub async fn create_user(
    remote: State<'_, PgPool>,
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    username: String,
    pin: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_create_user(remote.inner(), local.inner(), username, pin, name, role, active).await
}
```

- [ ] **Step 2: Add admin enforcement to `update_user`**

Replace:

```rust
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
```

with:

```rust
#[tauri::command]
pub async fn update_user(
    remote: State<'_, PgPool>,
    local: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    id: String,
    name: String,
    role: String,
    active: bool,
) -> Result<User, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_update_user(remote.inner(), local.inner(), id, name, role, active).await
}
```

`do_create_user`/`do_update_user` themselves are unchanged — same signatures, same bodies, same existing tests.

- [ ] **Step 3: Remove the panic path in `get_my_sales_total`**

In `src-tauri/src/commands/sales.rs`, replace:

```rust
    let cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), Some(cashier_id.as_str()))?
        .expect("scope_cashier_filter always returns Some when requested is Some");
```

with:

```rust
    let cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), Some(cashier_id.as_str()))?
        .ok_or_else(|| "scope_cashier_filter returned None for a Some request".to_string())?;
```

This keeps the exact same invariant-documentation intent (the message explains this shouldn't happen) but replaces a `panic!`-on-violation with a normal `Result` error — no path exists anymore where a bug here could poison the mutex.

- [ ] **Step 4: Soften the design doc's "resolved" claim**

In `docs/superpowers/specs/2026-08-02-code-quality-refactor-design.md`'s `## Follow-up (explicitly out of scope)` section, find the note Task 5 added:

```markdown
**Update 2026-08-02: resolved.** See
`2026-08-02-server-side-auth-enforcement-design.md` — a session established
at login now backs real server-side checks on all 4 affected commands.
```

Replace with:

```markdown
**Update 2026-08-02: partially resolved.** See
`2026-08-02-server-side-auth-enforcement-design.md` — a session established
at login now backs real server-side checks on the originally-documented
`list_sales`/`search_sales_by_invoice_no`/`get_my_sales_total`/`list_users`,
plus `create_user`/`update_user` (a self-promotion bypass found during that
branch's own final review). Other admin-gated routes
(`get_summary_range`, `list_purchases`/`record_purchase`,
`save_business_settings`/`save_invoicing_settings`) still rely on
client-side `isAdmin` gating only and remain open follow-up work.
```

- [ ] **Step 5: Build and test**

Run: `cd src-tauri && cargo build --tests && cargo test`
Expected: builds clean, all tests pass (no test changes needed — `do_create_user`/`do_update_user`/`do_get_my_sales_total` are all unchanged and their existing tests call them directly, not through the wrapper).

Run: `npx tsc --noEmit` and `npm test` from the repo root (the design doc edit is markdown-only, but run this to confirm nothing else was accidentally touched).

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/users.rs src-tauri/src/commands/sales.rs docs/superpowers/specs/2026-08-02-code-quality-refactor-design.md
git commit -m "fix(backend): require admin for create_user/update_user, remove expect-under-lock in get_my_sales_total"
```

---

## Final verification

- [ ] Run the full backend suite: `cd src-tauri && cargo build --tests && cargo test` — confirm all tests pass, including the 8 new `require_admin`/`scope_cashier_filter` tests.
- [ ] Run the full frontend suite: `npx tsc --noEmit && npm test`
- [ ] **Manual verification** (per the design doc's Testing approach, since the wrapper layer itself is untested-by-design):
  1. Launch the app, sign in as the seeded admin user (`admin`/`1234`). Confirm invoices/reports/users pages still load exactly as before.
  2. Sign out, sign in as a cashier user. Confirm the invoices page still shows only that cashier's own sales, and the dashboard's "my sales today" card still works.
  3. While signed in as that cashier, open devtools and run:
     `await window.__TAURI__.core.invoke("list_users")`
     Expect it to reject with an error (previously would have returned the full user list).
  4. Still as that cashier, run:
     `await window.__TAURI__.core.invoke("list_sales", { filters: { cashierId: "some-other-users-id" }, after: null, pageSize: 10 })`
     Expect it to reject with an error (previously would have returned that other cashier's sales).
  5. Sign in as admin again and repeat step 4 with a real other user's id — expect it to succeed (admin sessions are unaffected).
