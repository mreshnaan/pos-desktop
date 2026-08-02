# Code quality refactor — design

## Context

The Rust command layer has grown several oversized files (`sync.rs` is
4460 lines), and the user asked for a wider code-quality pass covering
both the backend and frontend: split up oversized files, apply SOLID
more consistently, and check whether the frontend is doing work — data
merging/aggregation — that belongs server-side.

Investigation found:

- **Backend size**: `commands/sync.rs` (4460 lines, ~half of it a
  `#[cfg(test)] mod` at the bottom), `commands/sales.rs` (1157),
  `commands/products.rs` (1051), `commands/customers.rs` (721). All
  four already follow a clean per-entity or per-responsibility internal
  pattern — the split is mechanical, not a redesign.
- **Backend duplication**: `PageCursor` / `encode_cursor` /
  `decode_cursor` are byte-for-byte duplicated across `sales.rs`,
  `products.rs`, `customers.rs`, `purchases.rs`, `suppliers.rs`.
- **Frontend size**: no file exceeds ~200 lines outside tests; each
  `features/<x>/` folder already separates `Page.tsx`, `FormDialog.tsx`,
  `FiltersBar.tsx`, `*Columns.tsx`. Frontend work here is about
  responsibility-mixing and shared types/constants extraction, not
  splitting huge files.
- **Frontend doing backend work**: `features/reports/reportMath.ts`'s
  `mergeSummaries()` aggregates N days of summary rows (sums, groups by
  product, groups by cashier, sorts/limits top products) client-side.
  Used by both `ReportsPage.tsx` and `DashboardPage.tsx`. The
  `summaries` / `summary_by_cashier` / `summary_by_product` SQLite/PG
  tables are already normalized (not JSON blobs), so this aggregation
  can move into a single SQL query.
- **Stale reasoning**: `DashboardPage.tsx` (and likely other files)
  carry comments justifying query shapes by citing Firestore security
  rules, even though Firebase was fully removed from this repo
  (`2026-08-02-novapos-firebase-removal-design.md`). The *behavior* is
  still correct; the comments describe a system that no longer exists.

No cross-endpoint client-side joins were found elsewhere — repositories
are almost all 1:1 with a single Tauri command already.

## Goals

1. No Rust command file should mix more than one entity's push/pull (or
   query/mutation) responsibilities in one file once split.
2. Eliminate the 5x duplicated pagination cursor code.
3. Report aggregation (`mergeSummaries`) happens in SQL, not in the
   frontend; the frontend only renders what the backend returns.
4. No comments describing Firestore/Firebase concepts remain.
5. Frontend feature folders separate inline types/constants into
   `types.ts` / `constants.ts` where doing so removes real duplication
   or clarifies a component that's currently mixing fetch + transform +
   render.

## Non-goals

- No behavior changes to business logic (sale totals, stock math,
  ledger balances, etc.) — this is structure and placement only.
- No changes to the sync protocol, outbox mechanism, or DB schema.
- Not pre-emptively splitting frontend files that aren't actually
  mixing responsibilities — YAGNI applies here as much as anywhere.
- Not moving Rust tests to a top-level `tests/` integration directory —
  they stay next to their module, just in smaller sibling files.

## Sequencing

Backend-first, per user preference: **A → C → D → B**, one combined
plan, executed in that order so the highest-value/highest-risk changes
(backend structure, moving aggregation logic) land first and the
lower-risk polish (frontend types/constants) lands last.

## A. Backend restructuring

### A1. Shared pagination module

New `src-tauri/src/pagination.rs` (or `commands/pagination.rs`) holding
one copy of `PageCursor`, `encode_cursor`, `decode_cursor`. Remove the
duplicated copies from `sales.rs`, `products.rs`, `customers.rs`,
`purchases.rs`, `suppliers.rs`; import the shared version instead.

### A2. Split `commands/sync.rs`

Convert to a directory module `commands/sync/`:

- `mod.rs` — `enqueue_outbox_tx`, `OutboxEntryRow`, `epoch_utc`, and the
  two `#[tauri::command]` entry points (`drain_and_push`,
  `pull_and_apply`), which call into the per-entity submodules.
- One file per entity, each holding its `push_x`/`pull_x` function(s)
  and any pull-row structs:
  `categories.rs`, `products.rs` (product + stock_delta +
  stock_movement), `customers.rs`, `suppliers.rs`, `purchases.rs`,
  `settings.rs` (business + invoicing), `payments.rs` (payment +
  balance_delta + ledger), `sales.rs`, `summaries.rs`, `users.rs`.
  These live under `commands::sync::*`, so no name collision with the
  top-level `commands::products`, `commands::sales`, etc.
- Tests move to sibling `*_test.rs` files (e.g.
  `commands/sync/categories_test.rs`), wired via `#[path]`, matching
  the frontend's `Component.tsx` / `Component.test.tsx` convention.
  The existing shared-DB-lock test infrastructure (`OnceLock` /
  `AsyncMutex` in the current `sync_tests` module) moves to whichever
  submodule's tests actually use it, or a small `sync/test_support.rs`
  if more than one submodule needs it.

### A3. Re-measure before splitting further

After A1 (dedup) and moving tests to sibling files, re-check line
counts for `sales.rs`, `products.rs`, `customers.rs`. Only split a file
further (e.g. `products/queries.rs` vs `products/mutations.rs`) if it's
still oversized post-cleanup — don't split for its own sake.
`users.rs` (438 lines) is already fine and is not touched.

## C. Move report aggregation to the backend

Add a new Tauri command — `get_summary_range(from_key, to_key)` — most
naturally placed alongside the other summary logic (e.g.
`commands/reports.rs`, since it isn't a sync push/pull operation). It
runs three queries against `summaries`, `summary_by_cashier`, and
`summary_by_product` filtered by `date_key BETWEEN`, using `SUM` for
totals and `GROUP BY product_id` / `GROUP BY cashier_id` with
`ORDER BY revenue_cents DESC LIMIT` for the top-products list, and
returns the same shape `PeriodSummary` currently produces.

Frontend: delete `mergeSummaries` from `reportMath.ts` (keep
`stockValuation`, which is unrelated and fine as-is). `ReportsPage.tsx`
and `DashboardPage.tsx` call the new repo method
(`summariesRepo.getRange`-equivalent renamed/replaced) directly and
drop the `useMemo(() => mergeSummaries(...))` step entirely.

## D. Stale-reasoning sweep

Grep the repo for comments mentioning Firestore/Firebase-era concepts
(`Firestore`, `resource.data`, `allow read`, `security rules`,
collection-style reasoning) that no longer describe the current
Postgres/SQLite/Tauri system. Confirmed instance:
`DashboardPage.tsx:29-45`. Rewrite each to describe the actual current
reasoning (e.g. "admin reads a precomputed summary row; cashier reads
their own scoped total via a DB-side COUNT+SUM") or remove if no longer
relevant. No behavior changes — comment-only.

## B. Frontend SOLID + types/constants extraction

Since no frontend file is actually oversized, this is a targeted sweep,
not a mechanical split:

- Flag any `*Page.tsx` component that both fetches/transforms data and
  renders substantial markup in one place, and extract the
  transform into a hook or plain function (single-responsibility).
  `DashboardPage.tsx` is a likely candidate once C lands, since it'll
  simplify further.
- Sweep feature folders for inline types or magic strings/numbers
  that are either duplicated across files in the same feature or
  meaningfully clarify intent if named — move those into that
  feature's own `types.ts` / `constants.ts`. Keep this feature-scoped
  (matching the existing `features/<x>/` convention); do not create a
  single giant shared types/constants file across unrelated features.

## Follow-up (explicitly out of scope)

While investigating workstream D, found that several comments describing
Firestore security-rule enforcement (cashiers can only list their own
sales; only admins can list users) point at a real gap: nothing replaced
that enforcement server-side after the Firebase removal.
`do_list_sales` ([sales.rs:91-107](../../../src-tauri/src/commands/sales.rs))
filters by a caller-supplied `cashier_id` with no check against the
actual logged-in user, and `do_list_users` takes no caller identity at
all. Today the only thing enforcing either restriction is which
arguments the React code happens to pass in
(`InvoicesPage.tsx:44`, `InvoiceFiltersBar.tsx`) — a direct `invoke()`
call bypasses both. Decided to flag this rather than fix it here: real
server-side session/role enforcement across the Tauri command layer is
a bigger, riskier change than a code-quality pass and deserves its own
design. Workstream D rewrites the affected comments to accurately
describe today's (client-side-only) enforcement rather than the old
(server-side) Firestore-rule behavior, without changing that behavior.

**Update 2026-08-02: partially resolved.** See
`2026-08-02-server-side-auth-enforcement-design.md` — a session established
at login now backs real server-side checks on the originally-documented
`list_sales`/`search_sales_by_invoice_no`/`get_my_sales_total`/`list_users`,
plus `create_user`/`update_user` (a self-promotion bypass found during that
branch's own final review). Other admin-gated routes
(`get_summary_range`, `list_purchases`/`record_purchase`,
`save_business_settings`/`save_invoicing_settings`) still rely on
client-side `isAdmin` gating only and remain open follow-up work.

## Testing approach

- Backend: existing `cargo test` suite must continue to pass unchanged
  after A1/A2/A3 — this is a pure move/dedup, so no test behavior
  should change except tests now living in different files. New
  `get_summary_range` (workstream C) gets its own test(s) comparing
  its output against what `mergeSummaries` currently produces for the
  same fixture data, then `mergeSummaries` and its existing tests are
  deleted.
- Frontend: existing Vitest suite must continue to pass. Any hook/
  function extracted in workstream B keeps the same external
  behavior — no new test scenarios required unless extraction reveals
  an actual gap.
