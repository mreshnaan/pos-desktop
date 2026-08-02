# Code Quality Refactor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Split oversized Rust command files into focused per-entity modules, eliminate duplicated pagination code, move report aggregation from the frontend into the backend, remove stale Firestore-era comments, and tighten a small number of concrete frontend SOLID/DRY issues — with zero business-logic behavior changes.

**Architecture:** Backend-first, four sequenced phases (A → C → D → B) per the approved design. Phase A converts `commands/sync.rs` (4460 lines) into a `commands/sync/` directory module split by entity, and extracts a shared pagination helper used by five other command files. Phase C adds one new SQL-aggregating Tauri command (`get_summary_range`) that replaces the frontend's manual `mergeSummaries()` reduce. Phase D corrects comments that describe Firestore/Firebase mechanisms no longer present in the codebase. Phase B extracts one genuinely duplicated frontend constant and verifies (rather than invents) further SOLID cleanup.

**Tech Stack:** Rust (Tauri, sqlx, SQLite local / Postgres remote), React + TypeScript, Vitest, `cargo test`.

## Global Constraints

- No behavior changes to business logic (sale totals, stock math, ledger balances, sync semantics) — this plan is structure/placement only, per the design's Non-goals.
- Every relocated block of Rust/TypeScript must be moved **verbatim** (including its existing comments) — do not reword, shorten, or "clean up" comments during a move. Comment content changes only happen in the Phase D tasks, and only for the specific stale Firestore-era comments identified there.
- After every task, run the affected test suite and confirm it passes before committing. For Rust tasks: `cd src-tauri && cargo test`. For frontend tasks: `npm test` (Vitest) from the repo root.
- Do not touch `src-tauri/src/commands/sync.rs`'s or any other file's *business logic* — only move code between files, add new files, or edit comments, as each task specifies.
- The known authorization gap found during planning (Tauri commands like `list_sales`/`list_users` have no server-side caller-identity check) is explicitly **out of scope** — Phase D tasks touching related comments must describe today's real (client-side-only) enforcement accurately, not silently imply a server-side check that doesn't exist, and must not attempt to fix the gap itself.

---

## Phase A — Backend restructuring

### Task A1: Extract shared pagination module

**Files:**
- Create: `src-tauri/src/pagination.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod pagination;`)
- Modify: `src-tauri/src/commands/sales.rs`, `src-tauri/src/commands/products.rs`, `src-tauri/src/commands/customers.rs`, `src-tauri/src/commands/purchases.rs`, `src-tauri/src/commands/suppliers.rs`

**Interfaces:**
- Produces: `pub struct PageCursor { pub sort_value: String, pub id: String }`, `pub fn encode_cursor(sort_value: impl ToString, id: &str) -> String`, `pub fn decode_cursor(after: &str) -> Result<PageCursor, String>` at `crate::pagination`.

- [ ] **Step 1: Create the shared pagination module**

```rust
// src-tauri/src/pagination.rs
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct PageCursor {
    pub sort_value: String,
    pub id: String,
}

pub fn encode_cursor(sort_value: impl ToString, id: &str) -> String {
    serde_json::to_string(&PageCursor { sort_value: sort_value.to_string(), id: id.to_string() })
        .expect("PageCursor always serializes")
}

pub fn decode_cursor(after: &str) -> Result<PageCursor, String> {
    serde_json::from_str(after).map_err(|e| format!("invalid pagination cursor: {e}"))
}
```

- [ ] **Step 2: Register the module in `lib.rs`**

In `src-tauri/src/lib.rs`, add `mod pagination;` alongside the existing `mod commands;`, `mod config;`, `mod db;`, `mod models;` lines (keep alphabetical order):

```rust
pub mod auth;
mod commands;
mod config;
mod db;
mod models;
mod pagination;
```

- [ ] **Step 3: Remove the duplicated block from each of the 5 files and import the shared one**

In each of `src-tauri/src/commands/sales.rs`, `products.rs`, `customers.rs`, `purchases.rs`, `suppliers.rs`: delete that file's own `#[derive(Debug, serde::Serialize, serde::Deserialize)] struct PageCursor { ... }`, `fn encode_cursor(...) { ... }`, and `fn decode_cursor(...) { ... }` (all three are present verbatim near the top of each file, right after the file's own filter struct). Add this import near the top of the file instead (with the file's other `use` statements):

```rust
use crate::pagination::{decode_cursor, encode_cursor};
```

Do not import `PageCursor` itself in these 5 files — none of them reference the type by name, only through `encode_cursor`/`decode_cursor`'s return/argument types and `cursor.sort_value`/`cursor.id` field access on the `Result` returned by `decode_cursor`, which resolves through inference.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo build && cargo test`
Expected: builds clean, all existing tests pass unchanged (this is a pure dedup — no test should need editing).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/pagination.rs src-tauri/src/lib.rs src-tauri/src/commands/sales.rs src-tauri/src/commands/products.rs src-tauri/src/commands/customers.rs src-tauri/src/commands/purchases.rs src-tauri/src/commands/suppliers.rs
git commit -m "refactor(backend): extract shared pagination cursor module"
```

---

### Task A2: Convert `commands/sync.rs` into a directory module (no content change)

**Files:**
- Create: `src-tauri/src/commands/sync/mod.rs` (verbatim copy of current `sync.rs`)
- Delete: `src-tauri/src/commands/sync.rs`

**Interfaces:**
- Produces: identical public surface as before (`commands::sync::drain_and_push`, `commands::sync::pull_and_apply`, `commands::sync::enqueue_outbox_tx`) — Rust resolves `mod sync;` in `commands/mod.rs` to a `sync/mod.rs` directory module exactly like it resolved to `sync.rs`, so no other file needs to change.

- [ ] **Step 1: Move the file**

```bash
mkdir -p src-tauri/src/commands/sync
git mv src-tauri/src/commands/sync.rs src-tauri/src/commands/sync/mod.rs
```

- [ ] **Step 2: Build and test**

Run: `cd src-tauri && cargo build && cargo test`
Expected: builds clean, all tests pass — this step changes zero lines of code, only the file's location.

- [ ] **Step 3: Commit**

```bash
git add -A
git commit -m "refactor(backend): convert commands/sync.rs into a directory module"
```

---

### Task A3: Extract shared sync test helpers into `test_support.rs`

The `#[cfg(test)] mod sync_tests` block at the bottom of `commands/sync/mod.rs` opens with a set of helpers shared across many entities' tests: `categories_test_lock()`, `test_remote_pool()`, and one `cleanup_x()` function per entity (`cleanup_categories`, `cleanup_summaries`, `cleanup_products`, `cleanup_customers`, `cleanup_sales`, `cleanup_suppliers`, `cleanup_purchases`, `cleanup_user`, `cleanup_business_settings`, `cleanup_invoicing_settings`), plus `insert_test_user()`. These must be extracted before any entity's tests can be split out in Tasks A4–A13, since several entities' tests call more than one `cleanup_x` (e.g. the sale/summary interaction tests call both `cleanup_sales` and `cleanup_summaries`).

**Files:**
- Create: `src-tauri/src/commands/sync/test_support.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Produces: `pub(crate) async fn test_remote_pool() -> PgPool`, `pub(crate) fn categories_test_lock() -> &'static AsyncMutex<()>`, `pub(crate) async fn cleanup_categories(pool: &PgPool)` (and one `cleanup_x` per entity, same signature shape), `pub(crate) async fn insert_test_user(pool: &PgPool, username: &str) -> String`, `pub(crate) async fn cleanup_user(pool: &PgPool, id: &str)` — all under `crate::commands::sync::test_support`.

- [ ] **Step 1: Cut the helper block out of `mod.rs`**

In `src-tauri/src/commands/sync/mod.rs`, inside the `#[cfg(test)] mod sync_tests { ... }` block, find the section starting at `use super::*;` (the first line inside the module) and ending right before the first `#[tokio::test]`-annotated test function (the block containing `categories_test_lock`, `test_remote_pool`, all `cleanup_x` functions, and `insert_test_user`). Cut that whole block — including its `use` lines — verbatim.

- [ ] **Step 2: Paste it into the new file, adjusting visibility and imports**

Create `src-tauri/src/commands/sync/test_support.rs` with the cut content, changing every helper's visibility from private/`fn` to `pub(crate) fn`/`pub(crate) async fn` (they now need to be visible to sibling test files, not just within one `mod` block), and keeping the original `use` lines the block depended on (`use sqlx::postgres::PgPoolOptions;`, `use std::sync::OnceLock;`, `use tokio::sync::Mutex as AsyncMutex;`, plus whatever `PgPool`/`SqlitePool` imports it used via `use super::*` — replace `use super::*` with explicit imports: `use sqlx::PgPool;` and `use crate::db::test_helpers::setup_test_db;` if `test_remote_pool` or any cleanup helper calls `setup_test_db`). Gate the whole file with `#[cfg(test)]` at the top instead of relying on an enclosing `#[cfg(test)] mod`:

```rust
#![cfg(test)]

// (moved helper functions go here, each now `pub(crate)`)
```

- [ ] **Step 3: Register the new module and update the remaining test block**

In `src-tauri/src/commands/sync/mod.rs`, inside `#[cfg(test)] mod sync_tests { ... }`, add `use super::test_support::*;` at the top (in place of the helpers you just removed), and add `mod test_support;` at the top of the file (outside the `sync_tests` block, alongside where Task A2's future `mod categories;` etc. declarations will go — for now it's the only `mod` declaration besides the test block).

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: all existing sync tests still pass — every test that called e.g. `cleanup_categories(&pool)` now resolves it via the `use super::test_support::*;` import instead of local scope.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): extract shared sync test helpers into test_support.rs"
```

---

### Task A4: Split categories push/pull into `commands/sync/categories.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/categories.rs`
- Create: `src-tauri/src/commands/sync/categories_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*` (Task A3), `crate::commands::sync::epoch_utc` (stays in `mod.rs`, see Step 3).
- Produces: `pub(super) async fn push_category_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String>`, `pub(super) async fn pull_categories(local: &SqlitePool, remote: &PgPool) -> Result<usize, String>` — called from `mod.rs`'s `do_drain_and_push`/`do_pull_and_apply` as `categories::push_category_upsert(...)` / `categories::pull_categories(...)`.

- [ ] **Step 1: Move the two functions and their constant**

In `src-tauri/src/commands/sync/mod.rs`, find `async fn push_category_upsert` and cut it (including the doc comment directly above it, "CRITICAL FIX 1..."), through its closing brace. Find `async fn pull_categories` and cut it (including its doc comment, "Pulls categories changed since..." and "CRITICAL FIX 2..."), through its closing brace. Also cut the `const SYNC_CURSOR_KEY: &str = "categories_last_pulled_at";` line from the top of `mod.rs`.

Paste all three (constant first, then both functions in their original order) into a new `src-tauri/src/commands/sync/categories.rs`, changing `async fn push_category_upsert` → `pub(super) async fn push_category_upsert`, `async fn pull_categories` → `pub(super) async fn pull_categories`, and `const SYNC_CURSOR_KEY` → `const SYNC_CURSOR_KEY` (stays private to this file — nothing outside it uses this constant). Add these imports at the top of the new file:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the categories tests**

In `src-tauri/src/commands/sync/mod.rs`'s `#[cfg(test)] mod sync_tests` block, find these 6 test functions and cut them verbatim: `drain_and_push_sends_a_pending_category_to_postgres_and_clears_the_outbox`, `pull_and_apply_brings_a_remote_only_category_into_local_sqlite`, `deactivate_then_drain_preserves_name_and_sort_order_in_postgres`, `pull_and_apply_lets_a_genuinely_newer_remote_update_win`, `pull_and_apply_recovers_from_a_malformed_stored_cursor_instead_of_failing_forever`, `pull_and_apply_recovers_from_a_malformed_local_row_timestamp_instead_of_failing_forever` (each is `#[tokio::test] async fn name() { ... }`; they appear consecutively in the file, in this order, immediately after the helpers Task A3 already removed).

Create `src-tauri/src/commands/sync/categories_test.rs`:

```rust
#![cfg(test)]

use super::categories::*;
use super::test_support::*;
use crate::commands::categories::do_create_category;
use crate::db::test_helpers::setup_test_db;

// (paste the 6 cut test functions here verbatim)
```

- [ ] **Step 3: Wire the new modules into `mod.rs`**

In `src-tauri/src/commands/sync/mod.rs`, add near the top (with the other `mod` declarations from Task A3):

```rust
mod categories;
#[cfg(test)]
#[path = "categories_test.rs"]
mod categories_test;
```

Leave `epoch_utc`'s visibility as plain (private) `fn` — Rust lets a child module access its parent module's private items by default, so `categories.rs` (a child of `commands::sync`) can already call `super::epoch_utc()` with no visibility change needed; the same applies to every other entity submodule created in Tasks A5–A13. In `do_drain_and_push`'s match arm, change `("categories", "upsert") => push_category_upsert(remote, &entry.entity_id, &payload).await,` to `("categories", "upsert") => categories::push_category_upsert(remote, &entry.entity_id, &payload).await,`. In `do_pull_and_apply`, change `total_applied += pull_categories(local, remote).await?;` to `total_applied += categories::pull_categories(local, remote).await?;`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass including the 6 moved categories tests (now running from `categories_test.rs`).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split categories sync logic into commands/sync/categories.rs"
```

---

### Task A5: Split products + stock push/pull into `commands/sync/products.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/products.rs`
- Create: `src-tauri/src/commands/sync/products_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn push_product_upsert`, `pub(super) async fn push_stock_delta`, `pub(super) async fn push_stock_movement_upsert`, `pub(super) async fn pull_products`, `pub(super) async fn pull_stock_movements` — same call-site pattern as Task A4.

- [ ] **Step 1: Move the functions, structs, and constants**

Follow the same cut/paste pattern as Task A4, Step 1, for: `const PRODUCTS_CURSOR_KEY`, `const STOCK_MOVEMENTS_CURSOR_KEY`, `async fn push_product_upsert` (with its "A regular field edit's outbox payload NEVER carries stock_qty..." comment), `async fn push_stock_delta` (with its long "The commutative half of the delta design..." / "Re-review fix I1/I2" comment block), `async fn push_stock_movement_upsert` (with its "stock_movements rows are append-only..." comment), the `struct ProductPullRow` definition (with its "A row shape wide enough..." comment), `async fn pull_products` (with its "Mirrors pull_categories's exact structure..." comment), the `struct StockMovementPullRow` definition, and `async fn pull_stock_movements`. Mark each moved function `pub(super)`. Imports needed at the top of `src-tauri/src/commands/sync/products.rs`:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the products/stock tests**

Cut these 7 tests from `mod.rs`'s test module: `two_devices_pushing_stock_deltas_for_the_same_product_both_land`, `push_stock_delta_is_idempotent_under_outbox_redelivery`, `push_stock_delta_falls_back_for_a_legacy_payload_missing_movement_id`, `push_stock_delta_errors_loudly_when_the_product_row_is_not_found`, `pull_and_apply_brings_a_remote_only_product_into_local_sqlite`, `push_stock_delta_and_pull_products_round_trip_a_fractional_quantity_exactly`, `postgres_stock_value_cents_rounds_half_away_from_zero_like_sqlite`. Create `src-tauri/src/commands/sync/products_test.rs`:

```rust
#![cfg(test)]

use super::products::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 7 cut test functions here verbatim)
```

If any of these tests reference a helper from `crate::commands::products` (e.g. to create a test product), add that specific import too — check each test body for calls like `crate::commands::products::do_create_product` before finalizing imports.

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod products;` and the matching `#[cfg(test)] #[path = "products_test.rs"] mod products_test;` declarations. Update `do_drain_and_push`'s three relevant match arms (`("products", "upsert")`, `("products", "stock_delta")`, `("stock_movements", "upsert")`) to call `products::push_product_upsert(...)`, `products::push_stock_delta(...)`, `products::push_stock_movement_upsert(...)`. Update `do_pull_and_apply`'s two relevant lines to call `products::pull_products(...)` and `products::pull_stock_movements(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split products/stock sync logic into commands/sync/products.rs"
```

---

### Task A6: Split customers push/pull into `commands/sync/customers.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/customers.rs`
- Create: `src-tauri/src/commands/sync/customers_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn push_customer_upsert`, `pub(super) async fn pull_customers`.

- [ ] **Step 1: Move the functions, struct, and constant**

Cut `const CUSTOMERS_CURSOR_KEY`, `async fn push_customer_upsert` (with its "A regular field edit's outbox payload NEVER carries balance_cents..." comment), the `struct CustomerPullRow` definition, and `async fn pull_customers`, from `mod.rs` into a new `src-tauri/src/commands/sync/customers.rs`, marking both functions `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the customers test**

Cut `pull_and_apply_brings_a_remote_only_customer_into_local_sqlite` (this is the only test that exercises `push_customer_upsert`/`pull_customers` directly — the other nearby tests in the original file test payments/balance_delta and move in Task A9 instead). Create `src-tauri/src/commands/sync/customers_test.rs`:

```rust
#![cfg(test)]

use super::customers::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 1 cut test function here verbatim)
```

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod customers;` and its `#[cfg(test)] #[path = "customers_test.rs"] mod customers_test;`. Update the `("customers", "upsert")` match arm in `do_drain_and_push` to call `customers::push_customer_upsert(...)`. Update `do_pull_and_apply`'s `pull_customers(...)` call to `customers::pull_customers(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split customers sync logic into commands/sync/customers.rs"
```

---

### Task A7: Split payments (payment + balance_delta + ledger) into `commands/sync/payments.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/payments.rs`
- Create: `src-tauri/src/commands/sync/payments_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`.
- Produces: `pub(super) async fn push_payment_upsert`, `pub(super) async fn push_balance_delta`, `pub(super) async fn push_ledger_upsert`, `pub(super) async fn pull_ledger`.

- [ ] **Step 1: Move the functions, struct, and constant**

Cut `const LEDGER_CURSOR_KEY`, `async fn push_payment_upsert` (with its long "payments rows are append-only..." comment), `async fn push_balance_delta` (with its "Reuses push_stock_delta's CURRENT..." / "Task 5" comment block), `async fn push_ledger_upsert` (with its short "ledger rows are append-only..." comment), the `struct LedgerPullRow` definition, and `async fn pull_ledger`, into a new `src-tauri/src/commands/sync/payments.rs`, marking all four functions `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the payments tests**

Cut these 4 tests: `two_devices_receiving_payments_for_the_same_customer_both_land`, `push_balance_delta_is_idempotent_under_outbox_redelivery`, `push_balance_delta_rejects_a_payload_with_both_payment_id_and_sale_id`, `receive_payment_end_to_end_drain_actually_updates_the_remote_balance`. Create `src-tauri/src/commands/sync/payments_test.rs`:

```rust
#![cfg(test)]

use super::payments::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 4 cut test functions here verbatim)
```

Check each test body for any call into `crate::commands::customers` (e.g. to create a test customer/receive a payment) and add that import if present.

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod payments;` and its test-module declaration. Update `do_drain_and_push`'s three relevant match arms (`("customers", "balance_delta")`, `("payments", "upsert")`, `("ledger", "upsert")`) to call `payments::push_balance_delta(...)`, `payments::push_payment_upsert(...)`, `payments::push_ledger_upsert(...)`. Update `do_pull_and_apply`'s `pull_ledger(...)` call to `payments::pull_ledger(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split payments/balance/ledger sync logic into commands/sync/payments.rs"
```

---

### Task A8: Split sales push/pull into `commands/sync/sales.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/sales.rs`
- Create: `src-tauri/src/commands/sync/sales_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn push_sale_upsert`, `pub(super) async fn pull_sales`.
- Note the naming: this module is `crate::commands::sync::sales`, distinct from the top-level `crate::commands::sales` (the CRUD command file) — no collision since they're different module paths.

- [ ] **Step 1: Move the functions, structs, and constant**

Cut `const SALES_CURSOR_KEY`, `async fn push_sale_upsert` (with its "sale_lines travel nested inside this SAME payload..." / "Review Fix (Task 5 Important finding)" comment block), the `struct SaleLinePullRow` and `struct SalePullRow` definitions, and `async fn pull_sales`, into a new `src-tauri/src/commands/sync/sales.rs`, marking both functions `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the sales tests**

Cut these 4 tests: `push_sale_upsert_pushes_the_sale_and_all_its_lines_together`, `commit_sale_end_to_end_drain_actually_updates_the_remote_balance`, `two_devices_committing_sales_for_the_same_customer_both_land`, `pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite`. Create `src-tauri/src/commands/sync/sales_test.rs`:

```rust
#![cfg(test)]

use super::sales::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 4 cut test functions here verbatim)
```

Check each test body for calls into `crate::commands::sales` (e.g. `do_commit_sale`, `CommitSaleInput`) and add that import if present — several of these tests likely drive a real sale through `do_commit_sale` before asserting on the pushed/pulled sync row.

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod sales;` and its test-module declaration. Update the `("sales", "upsert")` match arm in `do_drain_and_push` to call `sales::push_sale_upsert(...)`. Update `do_pull_and_apply`'s `pull_sales(...)` call to `sales::pull_sales(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split sales sync logic into commands/sync/sales.rs"
```

---

### Task A9: Split summaries push/pull into `commands/sync/summaries.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/summaries.rs`
- Create: `src-tauri/src/commands/sync/summaries_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn push_summary_delta`, `pub(super) async fn pull_summaries`.

- [ ] **Step 1: Move the function, struct, and constant**

Cut `const SUMMARIES_CURSOR_KEY`, `async fn push_summary_delta` (with its "Idempotency marker: sales.applied_to_summary..." comment block), and `async fn pull_summaries` (with its own comment about the "small, sparse space" cursor and the "matches the real Firestore summaries/{YYMMDD}-doc-per-day design" comment — **keep this comment as-is**, it is a legitimate historical-parity note like the ones described in the design doc's Phase D scope, not a stale-reasoning issue), into a new `src-tauri/src/commands/sync/summaries.rs`, marking both functions `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the summaries tests**

Cut these 4 tests: `commit_sale_end_to_end_drain_actually_updates_the_remote_summary`, `push_summary_delta_rolls_back_the_marker_when_an_increment_fails`, `two_devices_committing_sales_the_same_day_both_land_in_the_shared_summary`, `pull_and_apply_brings_a_remote_only_summary_and_its_breakdowns_into_local_sqlite`. Create `src-tauri/src/commands/sync/summaries_test.rs`:

```rust
#![cfg(test)]

use super::summaries::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 4 cut test functions here verbatim)
```

These tests drive real sales through `do_commit_sale` to produce summary rows — check each test body and add `use crate::commands::sales::{do_commit_sale, CommitSaleInput};` (and any local `line(...)`/`setup_customer_and_product(...)`-style helper the test calls — if such a helper is itself only defined inside `sales.rs`'s own test module rather than `test_support.rs`, either duplicate the small helper locally in this file or, preferably, check whether it's simple enough to inline into the test directly; do not invent new shared infrastructure beyond what Task A3 already extracted).

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod summaries;` and its test-module declaration. Update the `("summaries", "summary_delta")` match arm in `do_drain_and_push` to call `summaries::push_summary_delta(...)`. Update `do_pull_and_apply`'s `pull_summaries(...)` call to `summaries::pull_summaries(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split summaries sync logic into commands/sync/summaries.rs"
```

---

### Task A10: Split suppliers push/pull into `commands/sync/suppliers.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/suppliers.rs`
- Create: `src-tauri/src/commands/sync/suppliers_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn push_supplier_upsert`, `pub(super) async fn pull_suppliers`.

- [ ] **Step 1: Move the functions, struct, and constant**

Cut `const SUPPLIERS_CURSOR_KEY`, `async fn push_supplier_upsert` (with its "Structurally identical to push_customer_upsert minus balance_cents..." comment), the `struct SupplierPullRow` definition, and `async fn pull_suppliers`, into a new `src-tauri/src/commands/sync/suppliers.rs`, marking both functions `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the suppliers tests**

Cut these 2 tests: `drain_and_push_sends_a_pending_supplier_to_postgres_and_clears_the_outbox`, `pull_and_apply_brings_a_remote_only_supplier_into_local_sqlite`. Create `src-tauri/src/commands/sync/suppliers_test.rs`:

```rust
#![cfg(test)]

use super::suppliers::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 2 cut test functions here verbatim)
```

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod suppliers;` and its test-module declaration. Update the `("suppliers", "upsert")` match arm in `do_drain_and_push` to call `suppliers::push_supplier_upsert(...)`. Update `do_pull_and_apply`'s `pull_suppliers(...)` call to `suppliers::pull_suppliers(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split suppliers sync logic into commands/sync/suppliers.rs"
```

---

### Task A11: Split purchases push/pull into `commands/sync/purchases.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/purchases.rs`
- Create: `src-tauri/src/commands/sync/purchases_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn push_purchase_upsert`, `pub(super) async fn pull_purchases`.

- [ ] **Step 1: Move the functions, structs, and constant**

Cut `const PURCHASES_CURSOR_KEY`, `async fn push_purchase_upsert` (with its "purchase_lines travel nested inside this SAME payload..." comment), the `struct PurchaseLinePullRow` and `struct PurchasePullRow` definitions, and `async fn pull_purchases`, into a new `src-tauri/src/commands/sync/purchases.rs`, marking both functions `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the purchases tests**

Cut these 5 tests: `push_purchase_upsert_pushes_the_purchase_and_all_its_lines_together`, `pull_and_apply_brings_a_remote_only_purchase_and_its_lines_into_local_sqlite`, `commit_purchase_end_to_end_drain_actually_updates_remote_stock_and_cost`, `two_devices_recording_purchases_for_the_same_product_both_land`, `pull_and_apply_brings_a_remote_only_purchase_and_supplier_into_local_sqlite`. Create `src-tauri/src/commands/sync/purchases_test.rs`:

```rust
#![cfg(test)]

use super::purchases::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 5 cut test functions here verbatim)
```

Check each test body for calls into `crate::commands::purchases` (e.g. `do_record_purchase`) and add that import if present.

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod purchases;` and its test-module declaration. Update the `("purchases", "upsert")` match arm in `do_drain_and_push` to call `purchases::push_purchase_upsert(...)`. Update `do_pull_and_apply`'s `pull_purchases(...)` call to `purchases::pull_purchases(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split purchases sync logic into commands/sync/purchases.rs"
```

---

### Task A12: Split settings (business + invoicing) push/pull into `commands/sync/settings.rs`

**Files:**
- Create: `src-tauri/src/commands/sync/settings.rs`
- Create: `src-tauri/src/commands/sync/settings_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn push_business_settings_upsert`, `pub(super) async fn push_invoicing_settings_upsert`, `pub(super) async fn pull_business_settings`, `pub(super) async fn pull_invoicing_settings`.
- Note the naming: this module is `crate::commands::sync::settings`, distinct from the top-level `crate::commands::settings` (the CRUD command file).

- [ ] **Step 1: Move the functions, structs, and constants**

Cut `const BUSINESS_SETTINGS_CURSOR_KEY`, `const INVOICING_SETTINGS_CURSOR_KEY`, `async fn push_business_settings_upsert`, `async fn push_invoicing_settings_upsert`, the `struct BusinessSettingsPullRow` definition, `async fn pull_business_settings`, the `struct InvoicingSettingsPullRow` definition, and `async fn pull_invoicing_settings`, into a new `src-tauri/src/commands/sync/settings.rs`, marking all four functions `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the settings tests**

Cut these 4 tests: `drain_and_push_sends_pending_business_settings_to_postgres_and_clears_the_outbox`, `pull_and_apply_brings_a_remote_only_business_settings_row_into_local_sqlite`, `drain_and_push_sends_pending_invoicing_settings_to_postgres_and_clears_the_outbox`, `pull_and_apply_brings_a_remote_only_invoicing_settings_row_into_local_sqlite`. Create `src-tauri/src/commands/sync/settings_test.rs`:

```rust
#![cfg(test)]

use super::settings::*;
use super::test_support::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 4 cut test functions here verbatim)
```

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod settings;` and its test-module declaration. Update `do_drain_and_push`'s two relevant match arms (`("business_settings", "upsert")`, `("invoicing_settings", "upsert")`) to call `settings::push_business_settings_upsert(...)`, `settings::push_invoicing_settings_upsert(...)`. Update `do_pull_and_apply`'s two relevant lines to call `settings::pull_business_settings(...)` and `settings::pull_invoicing_settings(...)`.

- [ ] **Step 4: Build and test**

Run: `cd src-tauri && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split settings sync logic into commands/sync/settings.rs"
```

---

### Task A13: Split users pull into `commands/sync/users.rs`, remove the now-empty test wrapper, final verification

**Files:**
- Create: `src-tauri/src/commands/sync/users.rs`
- Create: `src-tauri/src/commands/sync/users_test.rs`
- Modify: `src-tauri/src/commands/sync/mod.rs`

**Interfaces:**
- Consumes: `crate::commands::sync::test_support::*`, `crate::commands::sync::epoch_utc`.
- Produces: `pub(super) async fn pull_users`. (There is no `push_user_upsert` — user creation/updates are not synced through the outbox in this codebase; only `pull_users` exists.)

- [ ] **Step 1: Move the function, struct, and constant**

Cut `const USERS_CURSOR_KEY`, the `struct UserPullRow` definition, and `async fn pull_users`, into a new `src-tauri/src/commands/sync/users.rs`, marking the function `pub(super)`. Imports:

```rust
use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};
```

- [ ] **Step 2: Move the users test**

Cut `pull_and_apply_brings_a_remote_only_user_into_local_sqlite`. Create `src-tauri/src/commands/sync/users_test.rs`:

```rust
#![cfg(test)]

use super::test_support::*;
use super::users::*;
use crate::db::test_helpers::setup_test_db;

// (paste the 1 cut test function here verbatim)
```

- [ ] **Step 3: Wire into `mod.rs`**

Add `mod users;` and its test-module declaration. Update `do_pull_and_apply`'s `pull_users(...)` call to `users::pull_users(...)`.

- [ ] **Step 4: Remove the now-empty `sync_tests` wrapper**

At this point every test originally in `#[cfg(test)] mod sync_tests { ... }` has moved to a sibling `*_test.rs` file, and every shared helper moved to `test_support.rs` in Task A3. Open `src-tauri/src/commands/sync/mod.rs` and confirm the `#[cfg(test)] mod sync_tests { ... }` block is now empty (only `use` lines with no functions left, or entirely empty). Delete the whole block. `mod.rs` should now contain only: the `mod` declarations for the 10 entity submodules + `test_support`, `enqueue_outbox_tx`, `OutboxEntryRow`, `do_drain_and_push`, `epoch_utc`, `do_pull_and_apply`, and the two `#[tauri::command]` entry points (`drain_and_push`, `pull_and_apply`).

- [ ] **Step 5: Full build, full test, and line-count check**

Run: `cd src-tauri && cargo build && cargo test`
Expected: builds clean, all tests pass — this is the first point where the *entire* sync module has been exercised post-split, so also run `cargo test -p novapos commands::sync::` (adjust package name if `cargo test` output shows a different one) to confirm every entity's tests are discovered and green individually, not just as part of a blanket `cargo test`.

Then check the split actually solved the size problem:

```bash
wc -l src-tauri/src/commands/sync/*.rs
```

Expected: `mod.rs` and every entity file are each well under 1000 lines (most should be under 300).

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sync/
git commit -m "refactor(backend): split users sync logic into commands/sync/users.rs, remove empty test wrapper"
```

---

### Task A14: Re-measure and conditionally split `sales.rs`, `products.rs`, `customers.rs`

**Files:**
- Modify (conditionally): `src-tauri/src/commands/sales.rs`, `src-tauri/src/commands/products.rs`, `src-tauri/src/commands/customers.rs`

**Interfaces:** None — this task only measures and, if warranted, further splits files that are unrelated to `commands/sync/`.

- [ ] **Step 1: Measure**

Run: `wc -l src-tauri/src/commands/sales.rs src-tauri/src/commands/products.rs src-tauri/src/commands/customers.rs`

These started at 1157/1051/721 lines including their `#[cfg(test)] mod tests` blocks; Task A1 already removed ~15-20 lines of duplicated pagination code from each. Roughly half of each file's original length is its test module (verified during planning: `sales.rs`'s tests start at line 582 of 1157; `products.rs`'s at line 558 of 1051; `customers.rs`'s at line 461 of 721) — these test modules stay where they are (only `commands/sync.rs` had a test-file-separation decision made for it; these three files were not part of that decision and keeping Rust's normal same-file `#[cfg(test)] mod tests` convention here is consistent with every other command file in the codebase, e.g. `users.rs`, `suppliers.rs`, `categories.rs`).

- [ ] **Step 2: Decide per file**

For each of the 3 files: if it is now under ~700 lines, take no further action — leave it as is (YAGNI; a single-entity command file mixing its queries and mutations in one file under 700 lines is normal and matches every other command file in this codebase). If a file is still over ~700 lines, split it into `<entity>/queries.rs` (list/search/get functions) and `<entity>/mutations.rs` (create/update/deactivate/adjust functions), following the exact same directory-module + `pub(super)` + sibling-test-file pattern used in Tasks A4–A13, and commit that as its own follow-up change with a message like `refactor(backend): split products.rs into queries/mutations`.

In practice, given the sizes measured during planning (1157/1051/721 including tests, minus ~15-20 lines each from Task A1), all three are expected to land under 700 lines once you exclude the test module from consideration as "logic that needs splitting" — but confirm with the actual `wc -l` output in Step 1 rather than assuming.

- [ ] **Step 3: If no split was needed, record that and stop**

If Step 2 concluded no further split is warranted for any of the 3 files, there is nothing to commit for this task — move on to Phase C. Do not force a split to make this task "do something."

---

## Phase C — Move report aggregation to the backend

### Task C1: Add `get_summary_range` backend command

**Files:**
- Create: `src-tauri/src/commands/reports.rs`
- Modify: `src-tauri/src/commands/mod.rs` (add `pub mod reports;`)
- Modify: `src-tauri/src/models.rs` (add `PeriodSummary` struct)
- Modify: `src-tauri/src/lib.rs` (register the new command)

**Interfaces:**
- Consumes: `crate::models::{CashierSummary, ProductSummary}` (existing structs, reused as-is — no changes to them).
- Produces: `pub(crate) async fn do_get_summary_range(pool: &SqlitePool, from_key: String, to_key: String, max_products: i64) -> Result<PeriodSummary, String>` and `#[tauri::command] pub async fn get_summary_range(pool: State<'_, SqlitePool>, from_key: String, to_key: String, max_products: i64) -> Result<PeriodSummary, String>`.

- [ ] **Step 1: Add the `PeriodSummary` struct to `models.rs`**

In `src-tauri/src/models.rs`, immediately after the existing `DailySummary` struct definition, add:

```rust
// The backend-computed equivalent of the frontend's old mergeSummaries()
// reduce over N days of DailySummary rows -- SUM/GROUP BY does the same
// work in SQL instead of the frontend re-deriving it from raw per-day rows.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PeriodSummary {
    pub sales_count: i64,
    pub revenue_cents: i64,
    pub net_cents: i64,
    pub cost_cents: i64,
    pub profit_cents: i64,
    pub discount_cents: i64,
    pub tax_cents: i64,
    pub top_products: Vec<ProductSummary>,
    pub by_cashier: Vec<CashierSummary>,
}
```

- [ ] **Step 2: Write the failing test**

Create `src-tauri/src/commands/reports.rs` with the command scaffold and its test module (test first, per TDD):

```rust
use crate::models::{CashierSummary, PeriodSummary, ProductSummary};
use sqlx::SqlitePool;
use tauri::State;

pub(crate) async fn do_get_summary_range(
    pool: &SqlitePool,
    from_key: String,
    to_key: String,
    max_products: i64,
) -> Result<PeriodSummary, String> {
    todo!()
}

#[tauri::command]
pub async fn get_summary_range(
    pool: State<'_, SqlitePool>,
    from_key: String,
    to_key: String,
    max_products: i64,
) -> Result<PeriodSummary, String> {
    do_get_summary_range(pool.inner(), from_key, to_key, max_products).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    async fn insert_summary_row(
        pool: &SqlitePool,
        date_key: &str,
        sales_count: i64,
        revenue_cents: i64,
    ) {
        sqlx::query(
            "INSERT INTO summaries (date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents)
             VALUES (?, ?, ?, 0, 0, 0, 0, 0)",
        )
        .bind(date_key)
        .bind(sales_count)
        .bind(revenue_cents)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn insert_cashier_row(pool: &SqlitePool, date_key: &str, cashier_id: &str, count: i64, revenue_cents: i64) {
        sqlx::query("INSERT INTO summary_by_cashier (date_key, cashier_id, count, revenue_cents) VALUES (?, ?, ?, ?)")
            .bind(date_key).bind(cashier_id).bind(count).bind(revenue_cents)
            .execute(pool).await.unwrap();
    }

    async fn insert_product_row(pool: &SqlitePool, date_key: &str, product_id: &str, name: &str, qty: f64, revenue_cents: i64) {
        sqlx::query("INSERT INTO summary_by_product (date_key, product_id, name, qty, revenue_cents) VALUES (?, ?, ?, ?, ?)")
            .bind(date_key).bind(product_id).bind(name).bind(qty).bind(revenue_cents)
            .execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn sums_totals_across_multiple_days() {
        let pool = setup_test_db().await;
        insert_summary_row(&pool, "260801", 2, 1000).await;
        insert_summary_row(&pool, "260802", 3, 1500).await;

        let out = do_get_summary_range(&pool, "260801".to_string(), "260802".to_string(), 10).await.unwrap();

        assert_eq!(out.sales_count, 5);
        assert_eq!(out.revenue_cents, 2500);
    }

    #[tokio::test]
    async fn groups_and_sums_by_cashier_across_days() {
        let pool = setup_test_db().await;
        insert_summary_row(&pool, "260801", 1, 1000).await;
        insert_summary_row(&pool, "260802", 1, 1500).await;
        insert_cashier_row(&pool, "260801", "u1", 1, 1000).await;
        insert_cashier_row(&pool, "260802", "u1", 1, 1500).await;
        insert_cashier_row(&pool, "260802", "u2", 1, 500).await;

        let out = do_get_summary_range(&pool, "260801".to_string(), "260802".to_string(), 10).await.unwrap();

        assert_eq!(out.by_cashier.len(), 2);
        let u1 = out.by_cashier.iter().find(|c| c.cashier_id == "u1").unwrap();
        assert_eq!(u1.count, 2);
        assert_eq!(u1.revenue_cents, 2500);
    }

    #[tokio::test]
    async fn groups_products_across_days_sorted_by_revenue_desc_and_limited() {
        let pool = setup_test_db().await;
        insert_summary_row(&pool, "260801", 1, 3000).await;
        insert_summary_row(&pool, "260802", 1, 3000).await;
        insert_product_row(&pool, "260801", "p1", "Rice", 2.0, 2000).await;
        insert_product_row(&pool, "260802", "p1", "Rice", 1.0, 1000).await;
        insert_product_row(&pool, "260802", "p2", "Cola", 5.0, 1250).await;

        let out = do_get_summary_range(&pool, "260801".to_string(), "260802".to_string(), 1).await.unwrap();

        assert_eq!(out.top_products.len(), 1);
        assert_eq!(out.top_products[0].product_id, "p1");
        assert_eq!(out.top_products[0].name, "Rice");
        assert_eq!(out.top_products[0].qty, 3.0);
        assert_eq!(out.top_products[0].revenue_cents, 3000);
    }

    #[tokio::test]
    async fn returns_zeroed_totals_and_empty_breakdowns_for_a_range_with_no_data() {
        let pool = setup_test_db().await;

        let out = do_get_summary_range(&pool, "990101".to_string(), "990101".to_string(), 10).await.unwrap();

        assert_eq!(out.sales_count, 0);
        assert_eq!(out.revenue_cents, 0);
        assert!(out.by_cashier.is_empty());
        assert!(out.top_products.is_empty());
    }
}
```

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cd src-tauri && cargo test do_get_summary_range 2>&1 | head -30`
Expected: compile error or panic from the `todo!()` — confirms the tests are wired up and exercising real code, not passing vacuously.

- [ ] **Step 4: Implement `do_get_summary_range`**

Replace the `todo!()` body:

```rust
pub(crate) async fn do_get_summary_range(
    pool: &SqlitePool,
    from_key: String,
    to_key: String,
    max_products: i64,
) -> Result<PeriodSummary, String> {
    #[derive(sqlx::FromRow)]
    struct TotalsRow {
        sales_count: i64,
        revenue_cents: i64,
        net_cents: i64,
        cost_cents: i64,
        profit_cents: i64,
        discount_cents: i64,
        tax_cents: i64,
    }
    let totals: TotalsRow = sqlx::query_as(
        "SELECT COALESCE(SUM(sales_count),0), COALESCE(SUM(revenue_cents),0), COALESCE(SUM(net_cents),0),
                COALESCE(SUM(cost_cents),0), COALESCE(SUM(profit_cents),0), COALESCE(SUM(discount_cents),0),
                COALESCE(SUM(tax_cents),0)
         FROM summaries WHERE date_key >= ? AND date_key <= ?",
    )
    .bind(&from_key)
    .bind(&to_key)
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())?;

    let by_cashier: Vec<CashierSummary> = sqlx::query_as::<_, (String, i64, i64)>(
        "SELECT cashier_id, SUM(count), SUM(revenue_cents) FROM summary_by_cashier
         WHERE date_key >= ? AND date_key <= ? GROUP BY cashier_id",
    )
    .bind(&from_key)
    .bind(&to_key)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?
    .into_iter()
    .map(|(cashier_id, count, revenue_cents)| CashierSummary { cashier_id, count, revenue_cents })
    .collect();

    // FIRST_VALUE(name) ordered by date_key picks the earliest-seen name for a
    // product across the range, matching the old frontend mergeSummaries()'s
    // behavior of keeping the first-seen name when merging a Map across days.
    let top_products: Vec<ProductSummary> = sqlx::query_as::<_, (String, String, f64, i64)>(
        "SELECT product_id, name, qty, revenue_cents FROM (
           SELECT product_id,
                  FIRST_VALUE(name) OVER (PARTITION BY product_id ORDER BY date_key ASC) AS name,
                  SUM(qty) OVER (PARTITION BY product_id) AS qty,
                  SUM(revenue_cents) OVER (PARTITION BY product_id) AS revenue_cents,
                  ROW_NUMBER() OVER (PARTITION BY product_id ORDER BY date_key ASC) AS rn
           FROM summary_by_product WHERE date_key >= ? AND date_key <= ?
         ) WHERE rn = 1
         ORDER BY revenue_cents DESC LIMIT ?",
    )
    .bind(&from_key)
    .bind(&to_key)
    .bind(max_products)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?
    .into_iter()
    .map(|(product_id, name, qty, revenue_cents)| ProductSummary { product_id, name, qty, revenue_cents })
    .collect();

    Ok(PeriodSummary {
        sales_count: totals.sales_count,
        revenue_cents: totals.revenue_cents,
        net_cents: totals.net_cents,
        cost_cents: totals.cost_cents,
        profit_cents: totals.profit_cents,
        discount_cents: totals.discount_cents,
        tax_cents: totals.tax_cents,
        top_products,
        by_cashier,
    })
}
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test do_get_summary_range`
Expected: all 4 new tests PASS. If the window-function query fails on the SQLite version bundled with this project (`FIRST_VALUE`/`ROW_NUMBER` require SQLite ≥ 3.25), fix by checking `sqlx` output — this codebase's other migrations don't use window functions yet, so confirm the bundled SQLite supports them before assuming the query itself is wrong.

- [ ] **Step 6: Register the module and command**

In `src-tauri/src/commands/mod.rs`, add `pub mod reports;` (alphabetically, between `pub mod purchases;` and `pub mod sales;`). In `src-tauri/src/lib.rs`, add `commands::reports::get_summary_range,` to the `tauri::generate_handler![...]` list (near `commands::sales::get_daily_summaries` for now — Task C3 removes that line).

- [ ] **Step 7: Full build and test**

Run: `cd src-tauri && cargo build && cargo test`
Expected: builds clean, all tests pass.

- [ ] **Step 8: Commit**

```bash
git add src-tauri/src/commands/reports.rs src-tauri/src/commands/mod.rs src-tauri/src/models.rs src-tauri/src/lib.rs
git commit -m "feat(backend): add get_summary_range command doing report aggregation in SQL"
```

---

### Task C2: Wire the frontend to `get_summary_range`, delete `mergeSummaries`

**Files:**
- Modify: `src/data/repositories/summaries.ts`
- Modify: `src/features/reports/reportMath.ts`
- Modify: `src/features/reports/reportMath.test.ts`
- Modify: `src/features/reports/ReportsPage.tsx`
- Modify: `src/features/dashboard/DashboardPage.tsx`
- Modify: `src/data/schemas.ts`

**Interfaces:**
- Consumes: backend `get_summary_range` command (Task C1).
- Produces: `summariesRepo.getSummaryRange(fromKey: string, toKey: string, maxProducts?: number): Promise<PeriodSummary>` and `EMPTY_PERIOD_SUMMARY: PeriodSummary`, both exported from `src/data/repositories/summaries.ts`.

- [ ] **Step 1: Rewrite the summaries repository**

Replace the full contents of `src/data/repositories/summaries.ts`:

```typescript
import { invoke } from "@tauri-apps/api/core";

export interface PeriodSummary {
  salesCount: number;
  revenueCents: number;
  netCents: number;
  costCents: number;
  profitCents: number;
  discountCents: number;
  taxCents: number;
  topProducts: { productId: string; name: string; qty: number; revenueCents: number }[];
  byCashier: { cashierUid: string; count: number; revenueCents: number }[];
}

export const EMPTY_PERIOD_SUMMARY: PeriodSummary = {
  salesCount: 0,
  revenueCents: 0,
  netCents: 0,
  costCents: 0,
  profitCents: 0,
  discountCents: 0,
  taxCents: 0,
  topProducts: [],
  byCashier: [],
};

interface CashierSummaryRow {
  cashierId: string;
  count: number;
  revenueCents: number;
}
interface ProductSummaryRow {
  productId: string;
  name: string;
  qty: number;
  revenueCents: number;
}
interface PeriodSummaryRustRow {
  salesCount: number;
  revenueCents: number;
  netCents: number;
  costCents: number;
  profitCents: number;
  discountCents: number;
  taxCents: number;
  topProducts: ProductSummaryRow[];
  byCashier: CashierSummaryRow[];
}

function toPeriodSummary(row: PeriodSummaryRustRow): PeriodSummary {
  return {
    salesCount: row.salesCount,
    revenueCents: row.revenueCents,
    netCents: row.netCents,
    costCents: row.costCents,
    profitCents: row.profitCents,
    discountCents: row.discountCents,
    taxCents: row.taxCents,
    topProducts: row.topProducts.map((p) => ({
      productId: p.productId,
      name: p.name,
      qty: p.qty,
      revenueCents: p.revenueCents,
    })),
    byCashier: row.byCashier.map((c) => ({
      cashierUid: c.cashierId,
      count: c.count,
      revenueCents: c.revenueCents,
    })),
  };
}

export const summariesRepo = {
  // SUM/GROUP BY already happens in SQL (see get_summary_range in
  // src-tauri/src/commands/reports.rs) -- this just reshapes the Rust
  // response's field names, it does not merge/aggregate anything itself.
  async getSummaryRange(fromKey: string, toKey: string, maxProducts = 10): Promise<PeriodSummary> {
    const row = await invoke<PeriodSummaryRustRow>("get_summary_range", {
      fromKey,
      toKey,
      maxProducts,
    });
    return toPeriodSummary(row);
  },
};
```

- [ ] **Step 2: Remove `mergeSummaries` and its type from `reportMath.ts`**

In `src/features/reports/reportMath.ts`, delete the `PeriodSummary` interface and the `mergeSummaries` function entirely (lines 1-56 of the current file). Keep `stockValuation` (the last function, unrelated to this change) and its `import type { ... ProductDoc } from "@/data/schemas"` — the file should end up containing only:

```typescript
import type { ProductDoc } from "@/data/schemas";

export function stockValuation(products: ProductDoc[]): number {
  return products.reduce((a, p) => a + Math.max(0, p.stockQty) * p.costPriceCents, 0);
}
```

- [ ] **Step 3: Trim `reportMath.test.ts`**

Replace the full contents of `src/features/reports/reportMath.test.ts`:

```typescript
import { describe, expect, it } from "vitest";
import { stockValuation } from "./reportMath";

describe("reportMath", () => {
  it("stockValuation clamps negative stock", () => {
    expect(
      stockValuation([
        { stockQty: 10, costPriceCents: 100 } as never,
        { stockQty: -5, costPriceCents: 100 } as never,
      ]),
    ).toBe(1000);
  });
});
```

- [ ] **Step 4: Update `ReportsPage.tsx`**

In `src/features/reports/ReportsPage.tsx`:
- Change `import { mergeSummaries } from "./reportMath";` to nothing (delete the line) — `summariesRepo` is already imported.
- Add `EMPTY_PERIOD_SUMMARY` to the existing summaries import: `import { summariesRepo, EMPTY_PERIOD_SUMMARY } from "@/data/repositories/summaries";` (replacing the current `import { summariesRepo } from "@/data/repositories/summaries";`).
- Replace:

```typescript
  const reportsQuery = useQuery({
    queryKey: ["reports", fromKey, toKey],
    queryFn: () => summariesRepo.getRange(fromKey, toKey),
  });
  const merged = useMemo(() => mergeSummaries(reportsQuery.data ?? []), [reportsQuery.data]);
```

with:

```typescript
  const reportsQuery = useQuery({
    queryKey: ["reports", fromKey, toKey],
    queryFn: () => summariesRepo.getSummaryRange(fromKey, toKey),
  });
  const merged = reportsQuery.data ?? EMPTY_PERIOD_SUMMARY;
```

- [ ] **Step 5: Update `DashboardPage.tsx`**

In `src/features/dashboard/DashboardPage.tsx`:
- Change `import { mergeSummaries } from "@/features/reports/reportMath";` to `import { EMPTY_PERIOD_SUMMARY } from "@/data/repositories/summaries";` (the existing `import { summariesRepo } from "@/data/repositories/summaries";` line already covers the repo import — merge these two into one import line).
- Replace the admin block (lines 29-36 of the current file):

```typescript
  // Admin: today's stats come from one small summary doc (contains cost/profit — admin-only by
  // Firestore rules), never a raw scan of sales.
  const adminTodayQuery = useQuery({
    queryKey: ["dashboard", "today"],
    queryFn: () => summariesRepo.getRange(todayKey, todayKey),
    enabled: !loading && isAdmin,
  });
  const merged = useMemo(() => mergeSummaries(adminTodayQuery.data ?? []), [adminTodayQuery.data]);
```

with:

```typescript
  // Admin: today's stats come from the DB-side aggregate over the
  // precomputed summaries tables (see get_summary_range in
  // src-tauri/src/commands/reports.rs) -- cost/profit are only meaningful
  // for the admin view, so this query only runs when isAdmin is true.
  const adminTodayQuery = useQuery({
    queryKey: ["dashboard", "today"],
    queryFn: () => summariesRepo.getSummaryRange(todayKey, todayKey),
    enabled: !loading && isAdmin,
  });
  const merged = adminTodayQuery.data ?? EMPTY_PERIOD_SUMMARY;
```

(Note: `useMemo`'s import in this file may now be unused if nothing else in the component needs it — check the rest of the file; `todayKey`/`todayBoundsIso` still use `useMemo`, so the import stays.)

- [ ] **Step 6: Remove the now-unused `DailySummaryDoc` type**

In `src/data/schemas.ts`, delete the `DailySummaryDoc` interface (currently at lines 173-183). Before deleting, run `grep -rn "DailySummaryDoc" src/` to confirm zero remaining references (Steps 1-5 above should have removed all of them).

- [ ] **Step 7: Run the frontend build and tests**

Run: `npm run build` (or `npx tsc --noEmit` if a faster type-check-only command exists in `package.json`) and `npm test`
Expected: no TypeScript errors, all Vitest tests pass.

- [ ] **Step 8: Commit**

```bash
git add src/data/repositories/summaries.ts src/features/reports/reportMath.ts src/features/reports/reportMath.test.ts src/features/reports/ReportsPage.tsx src/features/dashboard/DashboardPage.tsx src/data/schemas.ts
git commit -m "refactor(frontend): move report aggregation to backend, delete mergeSummaries"
```

---

### Task C3: Remove the now-dead `get_daily_summaries` backend command

**Files:**
- Modify: `src-tauri/src/commands/sales.rs`
- Modify: `src-tauri/src/models.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:** None — pure deletion of dead code following Task C2's frontend migration.

- [ ] **Step 1: Confirm nothing else calls it**

Run: `grep -rn "get_daily_summaries\|do_get_daily_summaries\|DailySummary\b" src/ src-tauri/src`
Expected: after Task C2, the only remaining hits should be inside `src-tauri/src/commands/sales.rs` and `src-tauri/src/models.rs` themselves (the definitions), and the `lib.rs` registration line. If anything else still references it, stop and investigate before deleting.

- [ ] **Step 2: Delete the dead code**

In `src-tauri/src/commands/sales.rs`, delete `do_get_daily_summaries` (the whole function, including its nested `SummaryRow` struct) and the `get_daily_summaries` `#[tauri::command]` function. Also delete its two tests: `get_daily_summaries_assembles_cashier_and_product_breakdowns` and `get_daily_summaries_returns_empty_for_a_day_with_no_sales`.

In `src-tauri/src/models.rs`, delete the `DailySummary` struct (its `CashierSummary`/`ProductSummary` neighbors stay — `PeriodSummary` from Task C1 reuses them).

In `src-tauri/src/lib.rs`, delete the `commands::sales::get_daily_summaries,` line from `tauri::generate_handler![...]`.

- [ ] **Step 3: Build and test**

Run: `cd src-tauri && cargo build && cargo test`
Expected: builds clean (no leftover references), all remaining tests pass.

- [ ] **Step 4: Commit**

```bash
git add src-tauri/src/commands/sales.rs src-tauri/src/models.rs src-tauri/src/lib.rs
git commit -m "refactor(backend): remove get_daily_summaries, superseded by get_summary_range"
```

---

## Phase D — Stale Firestore-era comment sweep

### Task D1: Rewrite comments describing Firestore mechanisms that no longer exist

Backend comments that say things like "matches the real (Firestore-backed) salesRepo.commitSale" (in `sync.rs`'s various submodules, `sales.rs`, `products.rs`, `devices.rs`, `models.rs`) are legitimate historical-parity notes explaining why the Rust port behaves a certain way, and were confirmed during planning to still be accurate — **do not touch those**. This task only covers frontend comments that describe Firestore as if it is still the *active* enforcement/runtime mechanism, which is no longer true.

**Files:**
- Modify: `src/features/dashboard/DashboardPage.tsx`
- Modify: `src/features/invoices/InvoiceFiltersBar.tsx`
- Modify: `src/features/invoices/InvoicesPage.tsx`
- Modify: `src/features/reports/StockValuationTable.tsx`
- Modify: `src/features/pos/PosPage.tsx`

**Interfaces:** None — comment text only, zero behavior change.

- [ ] **Step 1: `DashboardPage.tsx` — cashier query comment**

Task C2 already rewrote the admin-block comment. The cashier block (currently just below it) still says:

```typescript
  // Cashier: summaries are admin-only (profit inside), so cashiers read their own sales for today
  // instead. This MUST stay scoped with cashierUid — an unscoped salesRepo.listRange() query has
  // no cashierUid filter, and Firestore rejects the whole query outright (not just the
  // unauthorized rows) for a cashier session under `allow read: if isAdmin() ||
  // (isActive() && resource.data.cashierUid == request.auth.uid)`. getMySalesTotal's
  // cashierUid+date filters keep this rule-safe, and it's a single DB-side aggregate read
  // (COUNT + SUM) — unlike a capped page + client-side reduce, it never undercounts a cashier
  // with more than one page of sales in a day.
```

Replace with (accurately describes today's enforcement — client-side only, no backend check, per this plan's Global Constraints):

```typescript
  // Cashier: summaries are admin-only (profit inside), so cashiers read their own sales for today
  // instead, via getMySalesTotal's cashier_id+date filters. This MUST stay scoped with the
  // caller's own uid — get_my_sales_total's cashier_id filter is trusted as given by the Tauri
  // command (there is no server-side check that the caller IS that cashier), so scoping happens
  // here in the frontend. It's a single DB-side aggregate read (COUNT + SUM), so unlike a capped
  // page + client-side reduce, it never undercounts a cashier with more than one page of sales
  // in a day.
```

- [ ] **Step 2: `InvoiceFiltersBar.tsx` — role gate comment**

Current (lines 33-35):

```typescript
  // Role gate lives here (rather than an `isAdmin` prop from InvoicesPage) because it directly
  // controls whether usersRepo.watchAll fires: Firestore rules only allow listing /users for
  // admins, so a cashier calling it would just get a denied-query error for no benefit.
```

Replace with:

```typescript
  // Role gate lives here (rather than an `isAdmin` prop from InvoicesPage) because it directly
  // controls whether usersRepo.watchAll fires: list_users has no server-side admin check (it
  // returns every user to any caller), so this `isAdmin` gate is the only thing preventing a
  // cashier session from firing that call — purely to avoid a pointless fetch, not a security
  // boundary. See the code-quality-refactor design doc's "Follow-up" section for the
  // known gap this reflects.
```

- [ ] **Step 3: `InvoicesPage.tsx` — sales scoping comment**

Current (lines 39-43):

```typescript
  // The `sales` read rule only allows a collection query when it's provably scoped to the
  // caller's own docs (an equality filter on cashierUid == self) — it cannot allow an unscoped
  // query for a non-admin, since Firestore has to validate the rule from the query shape alone,
  // not per-document. So regardless of what the (admin-only-visible) Cashier filter dropdown
  // produces, force cashierUid to the caller's own uid for non-admins.
```

Replace with:

```typescript
  // do_list_sales has no server-side check that a caller-supplied cashier_id filter actually
  // matches the caller's own identity — it filters by whatever it's given (see
  // src-tauri/src/commands/sales.rs). So this frontend-side scoping is the ONLY thing preventing
  // a non-admin from viewing another cashier's sales: regardless of what the (admin-only-visible)
  // Cashier filter dropdown produces, force cashierUid to the caller's own uid for non-admins.
  // See the code-quality-refactor design doc's "Follow-up" section for the known gap this reflects.
```

- [ ] **Step 4: `StockValuationTable.tsx` — stock value comment**

Current (line 11 of the file's doc comment):

```typescript
 * The grand total, though, comes from a cheap Firestore aggregate query (`totalValueCents`) that
```

Replace with:

```typescript
 * The grand total, though, comes from a cheap SQL SUM over a generated column (`totalValueCents`,
 * via get_total_stock_value) that
```

- [ ] **Step 5: `PosPage.tsx` — receipt print comment**

Current (lines 90-94):

```typescript
                  // Lazy fetch: don't block the success toast on a round-trip, and don't
                  // reconstruct the SaleDoc client-side (commitSale's assembly — totals,
                  // invoice numbering — mutates local device-sequence state and would drift
                  // out of sync if duplicated here). The write just succeeded, so this reads
                  // back from Firestore's persistent local cache and resolves fast/offline-safely.
```

Replace with:

```typescript
                  // Lazy fetch: don't block the success toast on a round-trip, and don't
                  // reconstruct the SaleDoc client-side (commitSale's assembly — totals,
                  // invoice numbering — mutates local device-sequence state and would drift
                  // out of sync if duplicated here). The write just succeeded, so this reads
                  // back from the local SQLite pool directly (no network round-trip either way),
                  // which resolves fast regardless of connectivity.
```

- [ ] **Step 6: Verify no remaining stale references**

Run: `grep -rn "Firestore\|Firebase\|resource\.data\|allow read\|allow write" src/`
Expected: zero remaining hits (the backend `Firestore`-mentioning comments are in `src-tauri/`, not `src/`, and are out of scope per this task's intro — confirm none leaked in).

- [ ] **Step 7: Run the frontend build and tests**

Run: `npm run build` (or `npx tsc --noEmit`) and `npm test`
Expected: no errors — this task is comment-only, so nothing should change functionally.

- [ ] **Step 8: Commit**

```bash
git add src/features/dashboard/DashboardPage.tsx src/features/invoices/InvoiceFiltersBar.tsx src/features/invoices/InvoicesPage.tsx src/features/reports/StockValuationTable.tsx src/features/pos/PosPage.tsx
git commit -m "docs(frontend): correct comments describing retired Firestore-era enforcement"
```

---

## Phase B — Frontend SOLID + constant extraction

### Task B1: Extract shared `SEARCH_RESULT_LIMIT` constant

`CustomersPage.tsx`, `ProductsPage.tsx`, and `SuppliersPage.tsx` each hardcode the literal `25` as their search-result cap; this is genuine duplication (the same tuning value, copy-pasted 3 times) rather than 3 independently-chosen numbers, so it's worth naming once.

**Files:**
- Create: `src/data/repositories/constants.ts` (already exists but is currently empty — confirm with `cat src/data/repositories/constants.ts` before writing; if it truly is empty, add to it rather than creating a duplicate file)
- Modify: `src/features/customers/CustomersPage.tsx`
- Modify: `src/features/products/ProductsPage.tsx`
- Modify: `src/features/suppliers/SuppliersPage.tsx`

**Interfaces:**
- Produces: `export const SEARCH_RESULT_LIMIT = 25;` from `src/data/repositories/constants.ts`.

- [ ] **Step 1: Check the existing `constants.ts` file**

Run: `cat src/data/repositories/constants.ts`
If it's empty (0 bytes), proceed to Step 2. If it already has content, add the new constant alongside the existing content rather than overwriting it.

- [ ] **Step 2: Add the constant**

Add to `src/data/repositories/constants.ts`:

```typescript
// The search-box result cap used consistently across name-search dropdowns
// (customers, products, suppliers) -- one tuning knob, not three.
export const SEARCH_RESULT_LIMIT = 25;
```

- [ ] **Step 3: Use it in the three pages**

In `src/features/customers/CustomersPage.tsx`: add `import { SEARCH_RESULT_LIMIT } from "@/data/repositories/constants";` and change `customersRepo.searchByName(search, 25)` to `customersRepo.searchByName(search, SEARCH_RESULT_LIMIT)`.

In `src/features/products/ProductsPage.tsx`: add the same import and change `productsRepo.searchByName(search, 25)` to `productsRepo.searchByName(search, SEARCH_RESULT_LIMIT)`.

In `src/features/suppliers/SuppliersPage.tsx`: add the same import and change `suppliersRepo.searchByName(search, 25)` to `suppliersRepo.searchByName(search, SEARCH_RESULT_LIMIT)`.

Do not touch `DashboardPage.tsx`'s `maxStock: 10` or its page size `20` — those are a different concern (low-stock threshold and dashboard list length, not a "search box result cap"), not a duplicate of this constant.

- [ ] **Step 4: Run the frontend build and tests**

Run: `npx tsc --noEmit` and `npm test`
Expected: no errors, no test changes needed (this is a value-preserving rename, `25` stays `25`).

- [ ] **Step 5: Commit**

```bash
git add src/data/repositories/constants.ts src/features/customers/CustomersPage.tsx src/features/products/ProductsPage.tsx src/features/suppliers/SuppliersPage.tsx
git commit -m "refactor(frontend): extract shared SEARCH_RESULT_LIMIT constant"
```

---

### Task B2: Verify no further frontend responsibility-mixing needs extraction

This task is intentionally a verification step, not a guaranteed code change — Phase C already simplified `DashboardPage.tsx` and `ReportsPage.tsx` by removing their `mergeSummaries` call, and the codebase survey done during planning found no other file mixing fetch+transform+render badly enough to warrant a forced split (see the design doc's Non-goals: "Not pre-emptively splitting frontend files that aren't actually mixing responsibilities").

**Files:** None guaranteed — conditionally, whichever file Step 1 flags.

- [ ] **Step 1: Re-check `DashboardPage.tsx` and `ReportsPage.tsx` post-Phase-C**

Read both files in full. For each, check: does it do more than (a) call 1-4 `useQuery`/`useState` hooks, (b) a couple of small `useMemo` derivations, and (c) render JSX? If yes — if there's a nontrivial data transform (loops, grouping, sorting business logic) living inline in the component body — extract it into a plain function in a sibling file (e.g. `DashboardPage.helpers.ts`) with its own test. If no — these are ordinary page components at a reasonable size (~90-160 lines) doing one job each — leave them alone.

- [ ] **Step 2: Spot-check 2-3 other `*Page.tsx` files for the same pattern**

Read `src/features/products/ProductsPage.tsx` and `src/features/purchases/PurchasesPage.tsx` (two of the larger remaining page files per the original size survey). Apply the same test as Step 1. Extract only if you find a real inline transform, not a hypothetical one.

- [ ] **Step 3: Record the outcome**

If Steps 1-2 found nothing to extract, there is no commit for this task — the codebase quality goal (SOLID responsibility separation) is already met for these files without forcing a change. If they did find something, follow the extraction pattern (plain function + its own test), run `npx tsc --noEmit && npm test`, and commit with a message describing exactly what moved and why, e.g. `refactor(frontend): extract <specific transform> out of <Page>.tsx`.

---

## Final verification

- [ ] Run the full backend suite: `cd src-tauri && cargo build && cargo test`
- [ ] Run the full frontend suite: `npx tsc --noEmit && npm test && npm run build`
- [ ] Confirm no file under `src-tauri/src/commands/` (including `commands/sync/*`) exceeds ~700 lines: `find src-tauri/src/commands -name "*.rs" | xargs wc -l | sort -rn | head -20`
- [ ] Confirm `grep -rn "mergeSummaries\|DailySummaryDoc\|get_daily_summaries" src/ src-tauri/src` returns nothing
- [ ] Confirm `grep -rn "Firestore\|Firebase" src/` returns nothing
