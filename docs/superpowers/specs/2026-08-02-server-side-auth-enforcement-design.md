# Server-side auth enforcement — design

## Context

The code-quality refactor (merged earlier, see
`2026-08-02-code-quality-refactor-design.md`'s "Follow-up" section) documented
a real gap: after the Firebase migration, nothing replaced Firestore's
security-rule enforcement server-side. Two Tauri commands trust
caller-supplied identity with no verification:

- `do_list_sales` ([sales.rs](../../../src-tauri/src/commands/sales.rs)) filters
  by a caller-supplied `cashier_id` with no check that it matches the actual
  logged-in user.
- `do_list_users` ([users.rs](../../../src-tauri/src/commands/users.rs)) takes
  no caller identity at all and returns every user to any caller.

Today the only thing enforcing "a cashier sees only their own sales" and
"only admins can list users" is which arguments the React code happens to
pass in (`InvoicesPage.tsx:44`, `InvoiceFiltersBar.tsx`). A direct
`invoke()` call bypasses both entirely.

Investigation found the backend has **no session concept at all**. `login`
verifies credentials and returns a `CurrentUser` to the frontend, but nothing
is stored server-side. `get_remembered_user` (used for keyring-based
"remember me" convenience) is an explicit Phase-1 stub that never
auto-restores a session — `AuthProvider.tsx`'s `restoreSession()` always
treats the app as signed out until `signIn()` is called. So there is exactly
one place identity is ever established (`signIn()` → `invoke("login", ...)`)
and exactly one place it's torn down (`signOutUser()` →
`invoke("forget_user")`) — no token-refresh or session-restore edge cases.

Confirmed with the user: this app only ever has one active login per running
process (no multi-window/switch-user feature exists). That rules out needing
a session-token model — a single in-memory session is sufficient and
correctly scoped.

## Goals

1. `list_sales`, `search_sales_by_invoice_no`, `get_my_sales_total`, and
   `list_users` reject callers whose claimed identity doesn't match an
   actual authenticated session, instead of trusting caller-supplied values.
2. A cashier session can never see another cashier's sales or the user list,
   even via a direct `invoke()` call bypassing the UI.
3. Mismatches (wrong `cashier_id`, non-admin calling `list_users`) are
   rejected with a clear error — not silently corrected — consistent with
   this codebase's existing "fail loudly at trust boundaries" convention
   (seen throughout the sync/outbox code: malformed data self-heals, but a
   caller violating an invariant errors loudly).
4. No behavior change for admin sessions or for any already-correct
   non-admin call (the frontend already always sends the caller's own id
   today, so normal operation is unaffected).

## Non-goals

- No session-token, expiry, or multi-session support — ruled out by the
  confirmed single-login-per-process model. Would be premature complexity.
- No change to `do_login`, `do_list_sales`, `do_search_sales_by_invoice_no`,
  `do_get_my_sales_total`, or `do_list_users` — the tested business-logic
  functions keep their exact current signatures. All enforcement lives in
  the thin `#[tauri::command]` wrapper layer, which is untested-by-design
  throughout this codebase (wrappers are trusted plumbing; `do_*` functions
  carry the real test coverage). This keeps the diff minimal and avoids
  touching any already-passing test.
- No changes to `commit_sale`'s `cashier_id` (attribution of who made a
  sale, set at commit time) or to any other command not named in Goals —
  scope is strictly the 4 commands with a real, confirmed gap.

## Design

### Session state

New in `src-tauri/src/auth.rs`:

```rust
pub struct SessionState(pub Mutex<Option<CurrentUser>>);
```

Registered in `lib.rs`'s `.setup()` alongside `local_pool`/`remote_pool`:
`handle.manage(SessionState(Mutex::new(None)));`

`login`'s wrapper (not `do_login`) writes into it on success:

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

`forget_user` clears it:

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

### Enforcement helpers

Two pure, unit-testable functions in `auth.rs`, taking a plain
`Option<&CurrentUser>` (no `Mutex`/`State` in the signature — the wrapper
locks the mutex and passes a reference):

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

### Wrapper changes

Each of the 4 affected `#[tauri::command]` wrappers gains a
`session: State<'_, SessionState>` parameter, locks it once, calls the
relevant check, and only then delegates to its existing `do_*` function
unchanged:

- **`list_users`**: `require_admin(session.0.lock().unwrap().as_ref())?;`
  before calling `do_list_users(pool.inner())`.
- **`list_sales`**: `filters.cashier_id = scope_cashier_filter(session.0.lock().unwrap().as_ref(), filters.cashier_id.as_deref())?;`
  before calling `do_list_sales(pool.inner(), filters, after, page_size)`.
- **`search_sales_by_invoice_no`**: same `scope_cashier_filter` call applied
  to its own `cashier_id: Option<String>` parameter before delegating.
- **`get_my_sales_total`**: same `scope_cashier_filter` call; its
  `cashier_id` parameter is non-optional today, so `requested` is always
  `Some(cashier_id)` — the returned value replaces the parameter passed to
  `do_get_my_sales_total`.

### Frontend impact

None required for correctness — the frontend already always sends the
caller's own id in normal operation, so `scope_cashier_filter` is a no-op
in the success path. The only *visible* change is that a caller relying on
sending a wrong/absent id (a bug, or a direct bypass) now gets an explicit
error instead of quietly succeeding with someone else's data or no data.

### Comment follow-up (in scope for this plan)

Three comments were deliberately rewritten during the code-quality refactor
to honestly describe today's gap ("no server-side check... this is the
ONLY thing preventing..."). Once this ships, those comments become stale in
the opposite direction and must be corrected to describe the new real
enforcement:

- `src/features/dashboard/DashboardPage.tsx` (cashier query block)
- `src/features/invoices/InvoiceFiltersBar.tsx` (role gate block)
- `src/features/invoices/InvoicesPage.tsx` (sales scoping block)

The code-quality-refactor design doc's "Follow-up" section should also be
updated to note this gap is now resolved, cross-referencing this design.

## Performance

Negligible. The mutex is only ever contended within a single running app
process with exactly one session (no network, no concurrent writers —
logins happen one at a time), so lock acquisition is uncontended and takes
nanoseconds. It's held only long enough to clone `CurrentUser` (two
strings, a role string, a bool) — never across an `.await` or a database
call. The change touches exactly 4 command wrappers (`list_sales`,
`search_sales_by_invoice_no`, `get_my_sales_total`, `list_users`), not any
hot path like `commit_sale`/`adjust_stock`, and adds zero new database
queries — `require_admin`/`scope_cashier_filter` are pure in-memory checks,
cheaper by orders of magnitude than the SQL query each of those 4 commands
already runs.

## Testing approach

- New unit tests for `require_admin`/`scope_cashier_filter` covering: no
  session, admin session (any/no requested value passes through), matching
  cashier session, mismatched cashier session, cashier session with no
  requested value. All pure — no database, no Tauri test harness needed.
- No existing test changes required (every `do_*` function's signature and
  tests are untouched).
- Manual verification: sign in as a cashier, confirm the UI still works
  unchanged; then directly `invoke("list_users")` or
  `invoke("list_sales", { filters: { cashierId: "someone-else" } })` from
  devtools while signed in as a cashier and confirm both now error instead
  of succeeding.
