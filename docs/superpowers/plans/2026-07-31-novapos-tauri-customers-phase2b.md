# NovaPOS Tauri Desktop — Phase 2b (Customers) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Extend the proven Categories/Products architecture (Tauri + Rust + SQLite, direct-to-Postgres sync, no API server) to Customers — CRUD, a delta-mutated running balance, payment receipt, and a ledger audit trail read directly by the real `StatementTab.tsx`.

**Architecture:** See `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` (Phase 1), `docs/superpowers/specs/2026-07-30-novapos-tauri-products-design.md` (Phase 2a — the delta/audit-trail pattern this plan reuses), and `docs/superpowers/specs/2026-07-31-novapos-tauri-customers-design.md` (this phase) — read all three before starting any task. Summary: `src/features/customers/*.tsx` (existing, unmodified) calls `customersRepo`/`paymentsRepo`/`ledgerRepo` via `invoke()`; Rust owns both connection pools and talks to both databases directly.

**Tech Stack:** Same as Phase 1/2a (Tauri 2, Rust/sqlx/chrono/argon2/keyring, `@tauri-apps/api`, Vitest, `cargo test`) — no new dependencies.

## Global Constraints

- Everything from Phase 1/2a's plans still applies: no magic strings/numbers outside named constants; config read once via `config.rs`; every command function returns `Result<T, String>` and propagates errors, never panics; every local write is one `sqlx::Transaction` covering the table write, any audit-trail insert, and the outbox insert together; sync is direct-to-Postgres from Rust, no HTTP anywhere; no Docker anywhere; client-side TypeScript classes must not use constructor-parameter-property shorthand; the project's authoritative type-check is `npx tsc -b --noEmit`, never bare `npx tsc --noEmit`.
- **`balance_cents` is never part of a regular `"upsert"` outbox payload.** Only `receive_payment`'s dedicated `"balance_delta"` outbox op may change it — same hard rule Phase 2a established for `stock_qty`.
- **`applied_to_balance` (the idempotency marker on `payments`) ships from this phase's first commit** — unlike Phase 2a, which discovered the need for `applied_to_stock` during a final review and retrofitted it, this plan builds the marker in from Task 4 onward. There is no legacy-payload compatibility case to handle here (contrast Phase 2a's `push_stock_delta`'s `movementId`-missing fallback) — every `"balance_delta"` entry this codebase ever enqueues will carry `paymentId`.
- Every feature-facing client repository keeps the exact public method signatures the Firestore-based version already has — verify against `src/data/repositories/customers.ts`, `payments.ts`, `ledger.ts` field-for-field. `src/features/customers/*.tsx` must end this plan byte-for-byte unmodified — verify with `git diff` before every commit that touches anything under `src/data/`.
- Validation is Zod-first and shared. Reuse `src/data/schemas.ts`'s existing `customerSchema`/`paymentSchema`/`ledgerSchema` as the single source of truth; do not redefine these shapes.
- Money stays integer cents everywhere in this phase — `balance_cents`, `amount_cents` are never fractional, unlike Phase 2a's `stock_qty`.
- Branch: `experiment/postgres-outbox-sync`. Do not touch `dev` or `master`.

---

### Task 1: Database migrations — customers, payments, ledger

**Files:**
- Create: `src-tauri/migrations/sqlite/0006_customers.sql`, `src-tauri/migrations/postgres/0006_customers.sql`

**Interfaces:**
- Produces: `customers`, `payments`, and `ledger` tables in both databases, matching §3 of the Phase 2b design spec exactly.

- [ ] **Step 1: Write the failing migration-smoke test**

Add to `src-tauri/src/db.rs`'s `#[cfg(test)] mod tests` block:

```rust
#[tokio::test]
async fn local_migrations_include_customers_payments_and_ledger() {
    let pool = setup_test_db().await;
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx_%' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(
        names,
        vec!["categories", "customers", "ledger", "outbox", "payments", "products", "stock_movements", "sync_state"]
    );
}

#[tokio::test]
async fn remote_migrations_include_customers_payments_and_ledger() {
    let _ = dotenvy::dotenv();
    let database_url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
    );
    let pool = super::init_remote_pool(&database_url).await.expect("connect to dev postgres");
    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename != '_sqlx_migrations' ORDER BY tablename",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    assert_eq!(
        names,
        vec!["categories", "customers", "ledger", "payments", "products", "stock_movements", "users"]
    );
}
```

This will require updating the two pre-existing table-list assertions (`migrations_create_the_expected_tables`, `remote_pool_migrates_the_expected_tables`) to the new full lists too, exactly the same "extend the existing table-list assertions" instruction Task 1 of Phase 2a's plan already established — update both in this same step.

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test db::tests::local_migrations_include_customers_payments_and_ledger db::tests::remote_migrations_include_customers_payments_and_ledger`
Expected: FAIL — the migrations don't exist yet.

- [ ] **Step 3: Write the migrations**

`src-tauri/migrations/sqlite/0006_customers.sql`:

```sql
CREATE TABLE customers (
  id text PRIMARY KEY,
  name text NOT NULL,
  phone text NOT NULL,
  email text,
  address text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  balance_cents integer NOT NULL DEFAULT 0,
  notes text,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE payments (
  id text PRIMARY KEY,
  customer_id text NOT NULL,
  sale_id text,
  amount_cents integer NOT NULL,
  method text NOT NULL CHECK (method IN ('cash', 'card')),
  date text NOT NULL,
  received_by text NOT NULL
);

CREATE TABLE ledger (
  id text PRIMARY KEY,
  customer_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('sale', 'payment')),
  ref_id text NOT NULL,
  label text NOT NULL,
  amount_cents integer NOT NULL,
  date text NOT NULL
);
```

`src-tauri/migrations/postgres/0006_customers.sql`:

```sql
CREATE TABLE customers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  phone text NOT NULL,
  email text,
  address text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  balance_cents integer NOT NULL DEFAULT 0,
  notes text,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE payments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  customer_id uuid NOT NULL REFERENCES customers(id),
  sale_id uuid,
  amount_cents integer NOT NULL CHECK (amount_cents > 0),
  method text NOT NULL CHECK (method IN ('cash', 'card')),
  date timestamptz NOT NULL,
  received_by uuid NOT NULL REFERENCES users(id),
  applied_to_balance boolean NOT NULL DEFAULT false
);

CREATE TABLE ledger (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  customer_id uuid NOT NULL REFERENCES customers(id),
  kind text NOT NULL CHECK (kind IN ('sale', 'payment')),
  ref_id uuid NOT NULL,
  label text NOT NULL,
  amount_cents integer NOT NULL,
  date timestamptz NOT NULL
);
```

- [ ] **Step 4: Run to verify pass**

Run: `cd src-tauri && cargo test db::tests`
Expected: PASS — all db.rs tests, including the two new ones.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/migrations
git commit -m "feat(desktop): customers + payments + ledger schema (Phase 2b)"
```

---

### Task 2: Rust — Customer model + read commands (list, search, dues, ledger)

**Files:**
- Modify: `src-tauri/src/models.rs` (add `Customer`, `LedgerEntry`)
- Create: `src-tauri/src/commands/customers.rs` (read-side commands only in this task)
- Modify: `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `Customer { id, name, phone, email, address, r#type (serialized "type"), balance_cents, notes, active, updated_at }`; `LedgerEntry { id, customer_id, kind, ref_id, label, amount_cents, date }`; `do_list_customers`, `do_search_customers_by_name`, `do_list_customers_with_dues`, `do_get_total_dues`, `do_get_customer`, `do_list_ledger_for_customer` with matching `#[tauri::command]` wrappers.

- [ ] **Step 1: Add the `Customer` and `LedgerEntry` models**

`src-tauri/src/models.rs` — add alongside `Category`/`Product`:

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub email: Option<String>,
    pub address: Option<String>,
    #[serde(rename = "type")]
    pub customer_type: String,
    pub balance_cents: i64,
    pub notes: Option<String>,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LedgerEntry {
    pub id: String,
    pub customer_id: String,
    pub kind: String,
    pub ref_id: String,
    pub label: String,
    pub amount_cents: i64,
    pub date: String,
}
```

(`customer_type` is named to avoid the Rust keyword `type`; `#[serde(rename = "type")]` overrides the struct-level `rename_all = "camelCase"` for this one field so the JSON wire format still matches `CustomerDoc.type` exactly — `rename_all` alone would produce `customerType`.)

- [ ] **Step 2: Write the failing tests**

`src-tauri/src/commands/customers.rs`:

```rust
use crate::models::{Customer, LedgerEntry};
use serde::Deserialize;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerFilters {
    #[serde(rename = "type")]
    pub customer_type: Option<String>,
    pub dues_only: Option<bool>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct PageCursor {
    sort_value: String,
    id: String,
}

fn encode_cursor(sort_value: impl ToString, id: &str) -> String {
    serde_json::to_string(&PageCursor { sort_value: sort_value.to_string(), id: id.to_string() })
        .expect("PageCursor always serializes")
}

fn decode_cursor(after: &str) -> Result<PageCursor, String> {
    serde_json::from_str(after).map_err(|e| format!("invalid pagination cursor: {e}"))
}

pub(crate) async fn do_list_customers(
    pool: &SqlitePool,
    filters: CustomerFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Customer>, Option<String>), String> {
    const CUSTOMER_COLUMNS: &str =
        "id, name, phone, email, address, type, balance_cents, notes, active, updated_at";
    let fetch_size = page_size + 1;
    let type_clause = if filters.customer_type.is_some() { " AND type = ?" } else { "" };

    let rows: Vec<Customer> = if filters.dues_only.unwrap_or(false) {
        let sql = format!(
            "SELECT {CUSTOMER_COLUMNS} FROM customers WHERE active = 1 AND balance_cents > 0{type_clause}{cursor_clause} \
             ORDER BY balance_cents DESC, id DESC LIMIT ?",
            cursor_clause = if after.is_some() { " AND (balance_cents, id) < (?, ?)" } else { "" },
        );
        let mut query = sqlx::query_as::<_, Customer>(&sql);
        if let Some(t) = &filters.customer_type {
            query = query.bind(t);
        }
        if let Some(a) = &after {
            let cursor = decode_cursor(a)?;
            let sort_value: i64 = cursor.sort_value.parse().map_err(|_| "invalid cursor sort_value".to_string())?;
            query = query.bind(sort_value).bind(cursor.id);
        }
        query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
    } else {
        let sql = format!(
            "SELECT {CUSTOMER_COLUMNS} FROM customers WHERE active = 1{type_clause}{cursor_clause} \
             ORDER BY name COLLATE NOCASE, id LIMIT ?",
            cursor_clause = if after.is_some() { " AND (name COLLATE NOCASE, id) > (? COLLATE NOCASE, ?)" } else { "" },
        );
        let mut query = sqlx::query_as::<_, Customer>(&sql);
        if let Some(t) = &filters.customer_type {
            query = query.bind(t);
        }
        if let Some(a) = &after {
            let cursor = decode_cursor(a)?;
            query = query.bind(cursor.sort_value).bind(cursor.id);
        }
        query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
    };

    let has_more = (rows.len() as i64) > page_size;
    let mut rows = rows;
    rows.truncate(page_size as usize);

    let next_cursor = if !has_more {
        None
    } else {
        rows.last().map(|last| {
            if filters.dues_only.unwrap_or(false) {
                encode_cursor(last.balance_cents, &last.id)
            } else {
                encode_cursor(&last.name, &last.id)
            }
        })
    };

    Ok((rows, next_cursor))
}

pub(crate) async fn do_search_customers_by_name(pool: &SqlitePool, prefix: String, max: i64) -> Result<Vec<Customer>, String> {
    let like_pattern = format!("{prefix}%");
    sqlx::query_as(
        "SELECT id, name, phone, email, address, type, balance_cents, notes, active, updated_at
         FROM customers WHERE active = 1 AND name LIKE ? COLLATE NOCASE ORDER BY name COLLATE NOCASE LIMIT ?",
    )
    .bind(like_pattern)
    .bind(max)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_list_customers_with_dues(pool: &SqlitePool, max: i64) -> Result<Vec<Customer>, String> {
    sqlx::query_as(
        "SELECT id, name, phone, email, address, type, balance_cents, notes, active, updated_at
         FROM customers WHERE active = 1 AND balance_cents > 0 ORDER BY balance_cents DESC LIMIT ?",
    )
    .bind(max)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_get_total_dues(pool: &SqlitePool) -> Result<i64, String> {
    let (total,): (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(balance_cents), 0) FROM customers WHERE active = 1 AND balance_cents > 0",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(total)
}

pub(crate) async fn do_get_customer(pool: &SqlitePool, id: String) -> Result<Option<Customer>, String> {
    sqlx::query_as(
        "SELECT id, name, phone, email, address, type, balance_cents, notes, active, updated_at
         FROM customers WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

// Mirrors do_list_customers's keyset-pagination shape, ordered by date DESC
// (StatementTab shows newest activity first, matching the real
// ledgerRepo.listForCustomer's `orderBy("date", "desc")`) -- so the keyset
// comparison uses `<` (not `>`) to walk further back in time on each page.
pub(crate) async fn do_list_ledger_for_customer(
    pool: &SqlitePool,
    customer_id: String,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<LedgerEntry>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let rows: Vec<LedgerEntry> = match &after {
        Some(a) => {
            let cursor = decode_cursor(a)?;
            sqlx::query_as(
                "SELECT id, customer_id, kind, ref_id, label, amount_cents, date FROM ledger
                 WHERE customer_id = ? AND (date, id) < (?, ?)
                 ORDER BY date DESC, id DESC LIMIT ?",
            )
            .bind(&customer_id)
            .bind(&cursor.sort_value)
            .bind(&cursor.id)
            .bind(fetch_size)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?
        }
        None => sqlx::query_as(
            "SELECT id, customer_id, kind, ref_id, label, amount_cents, date FROM ledger
             WHERE customer_id = ? ORDER BY date DESC, id DESC LIMIT ?",
        )
        .bind(&customer_id)
        .bind(fetch_size)
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())?,
    };

    let has_more = (rows.len() as i64) > page_size;
    let mut rows = rows;
    rows.truncate(page_size as usize);

    let next_cursor =
        if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.date, &last.id)) };

    Ok((rows, next_cursor))
}

#[tauri::command]
pub async fn list_customers(
    pool: State<'_, SqlitePool>,
    filters: CustomerFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Customer>, Option<String>), String> {
    do_list_customers(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn search_customers_by_name(pool: State<'_, SqlitePool>, prefix: String, max: i64) -> Result<Vec<Customer>, String> {
    do_search_customers_by_name(pool.inner(), prefix, max).await
}

#[tauri::command]
pub async fn list_customers_with_dues(pool: State<'_, SqlitePool>, max: i64) -> Result<Vec<Customer>, String> {
    do_list_customers_with_dues(pool.inner(), max).await
}

#[tauri::command]
pub async fn get_total_dues(pool: State<'_, SqlitePool>) -> Result<i64, String> {
    do_get_total_dues(pool.inner()).await
}

#[tauri::command]
pub async fn get_customer(pool: State<'_, SqlitePool>, id: String) -> Result<Option<Customer>, String> {
    do_get_customer(pool.inner(), id).await
}

#[tauri::command]
pub async fn list_ledger_for_customer(
    pool: State<'_, SqlitePool>,
    customer_id: String,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<LedgerEntry>, Option<String>), String> {
    do_list_ledger_for_customer(pool.inner(), customer_id, after, page_size).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;
    use uuid::Uuid;

    const DEFAULT_TYPE: &str = "retail";

    async fn insert_test_customer(pool: &SqlitePool, name: &str, customer_type: &str, balance_cents: i64) -> String {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO customers (id, name, phone, type, balance_cents, active, updated_at)
             VALUES (?, ?, '0770000000', ?, ?, 1, ?)",
        )
        .bind(&id)
        .bind(name)
        .bind(customer_type)
        .bind(balance_cents)
        .bind(chrono::Utc::now().to_rfc3339())
        .execute(pool)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn lists_active_customers_ordered_by_name_with_pagination() {
        let pool = setup_test_db().await;
        insert_test_customer(&pool, "Zebra Traders", DEFAULT_TYPE, 0).await;
        insert_test_customer(&pool, "Apex Stores", DEFAULT_TYPE, 0).await;

        let filters = CustomerFilters { customer_type: None, dues_only: None };
        let (page1, cursor) = do_list_customers(&pool, filters, None, 1).await.unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].name, "Apex Stores");
        assert!(cursor.is_some());

        let filters2 = CustomerFilters { customer_type: None, dues_only: None };
        let (page2, cursor2) = do_list_customers(&pool, filters2, cursor, 1).await.unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].name, "Zebra Traders");
        assert!(cursor2.is_none());
    }

    #[tokio::test]
    async fn dues_only_filter_orders_by_balance_descending() {
        let pool = setup_test_db().await;
        insert_test_customer(&pool, "Small Debt", DEFAULT_TYPE, 500).await;
        insert_test_customer(&pool, "Big Debt", DEFAULT_TYPE, 5000).await;
        insert_test_customer(&pool, "No Debt", DEFAULT_TYPE, 0).await;

        let filters = CustomerFilters { customer_type: None, dues_only: Some(true) };
        let (page, _) = do_list_customers(&pool, filters, None, 10).await.unwrap();

        assert_eq!(page.len(), 2);
        assert_eq!(page[0].name, "Big Debt");
        assert_eq!(page[1].name, "Small Debt");
    }

    #[tokio::test]
    async fn search_by_name_matches_a_case_insensitive_prefix() {
        let pool = setup_test_db().await;
        insert_test_customer(&pool, "Blue Traders", DEFAULT_TYPE, 0).await;
        insert_test_customer(&pool, "Red Traders", DEFAULT_TYPE, 0).await;

        let results = do_search_customers_by_name(&pool, "blue".to_string(), 10).await.unwrap();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "Blue Traders");
    }

    #[tokio::test]
    async fn get_total_dues_sums_only_customers_with_a_positive_balance() {
        let pool = setup_test_db().await;
        insert_test_customer(&pool, "Owes 500", DEFAULT_TYPE, 500).await;
        insert_test_customer(&pool, "Owes 700", DEFAULT_TYPE, 700).await;
        insert_test_customer(&pool, "Owes Nothing", DEFAULT_TYPE, 0).await;

        let total = do_get_total_dues(&pool).await.unwrap();

        assert_eq!(total, 1200);
    }

    #[tokio::test]
    async fn list_ledger_for_customer_orders_newest_first_with_pagination() {
        let pool = setup_test_db().await;
        let customer_id = insert_test_customer(&pool, "Ledger Customer", DEFAULT_TYPE, 0).await;
        for (label, date) in [("Older", "2026-01-01T00:00:00Z"), ("Newer", "2026-02-01T00:00:00Z")] {
            sqlx::query(
                "INSERT INTO ledger (id, customer_id, kind, ref_id, label, amount_cents, date) VALUES (?, ?, 'payment', ?, ?, -100, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&customer_id)
            .bind(Uuid::new_v4().to_string())
            .bind(label)
            .bind(date)
            .execute(&pool)
            .await
            .unwrap();
        }

        let (page, cursor) = do_list_ledger_for_customer(&pool, customer_id.clone(), None, 1).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].label, "Newer");
        assert!(cursor.is_some());

        let (page2, cursor2) = do_list_ledger_for_customer(&pool, customer_id, cursor, 1).await.unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].label, "Older");
        assert!(cursor2.is_none());
    }
}
```

- [ ] **Step 3: Run to verify failure**

Run: `cd src-tauri && cargo test commands::customers`
Expected: FAIL — `mod customers;` not declared yet.

- [ ] **Step 4: Declare the module**

`src-tauri/src/commands/mod.rs`:
```rust
pub mod categories;
pub mod customers;
pub mod products;
pub mod sync;
```

- [ ] **Step 5: Run to verify pass**

Run: `cd src-tauri && cargo test commands::customers`
Expected: PASS (6 tests).

- [ ] **Step 6: Register the new read commands**

Update `src-tauri/src/lib.rs`'s `invoke_handler!` to add:
```rust
commands::customers::list_customers,
commands::customers::search_customers_by_name,
commands::customers::list_customers_with_dues,
commands::customers::get_total_dues,
commands::customers::get_customer,
commands::customers::list_ledger_for_customer,
```

- [ ] **Step 7: Commit**

```powershell
git add src-tauri/src/models.rs src-tauri/src/commands/customers.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): customer read commands (list, search, dues, ledger)"
```

---

### Task 3: Rust — Customer write commands (create, update, deactivate)

**Files:**
- Modify: `src-tauri/src/commands/customers.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `do_create_customer`, `do_update_customer`, `do_deactivate_customer` — each wraps its table write + outbox insert in one transaction. None of these ever write `balance_cents` (a brand-new customer starts at `balance_cents = 0`, matching `CustomerFormDialog.tsx`'s `EMPTY` default; there is no "opening balance" input anywhere in the real feature UI, unlike Products' opening-stock field, so no delta-on-create case exists here).

- [ ] **Step 1: Write the failing tests**

Add to `src-tauri/src/commands/customers.rs`:

```rust
use crate::commands::sync::enqueue_outbox_tx;
use serde_json::json;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn do_create_customer(
    pool: &SqlitePool,
    name: String,
    phone: String,
    email: Option<String>,
    address: Option<String>,
    customer_type: String,
    notes: Option<String>,
) -> Result<Customer, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO customers (id, name, phone, email, address, type, balance_cents, notes, active, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, 0, ?, 1, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(&phone)
    .bind(&email)
    .bind(&address)
    .bind(&customer_type)
    .bind(&notes)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": name, "phone": phone, "email": email, "address": address,
        "type": customer_type, "notes": notes, "active": true, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "customers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_customer(pool, id).await?.ok_or_else(|| "customer vanished immediately after insert".to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn do_update_customer(
    pool: &SqlitePool,
    id: String,
    name: String,
    phone: String,
    email: Option<String>,
    address: Option<String>,
    customer_type: String,
    notes: Option<String>,
    active: bool,
) -> Result<Customer, String> {
    do_get_customer(pool, id.clone()).await?.ok_or_else(|| format!("unknown customer {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "UPDATE customers SET name = ?, phone = ?, email = ?, address = ?, type = ?, notes = ?, active = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(&name)
    .bind(&phone)
    .bind(&email)
    .bind(&address)
    .bind(&customer_type)
    .bind(&notes)
    .bind(active)
    .bind(&updated_at)
    .bind(&id)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    // Never carries balance_cents -- only receive_payment's "balance_delta"
    // outbox op may ever change it. See the Phase 2b design spec §4.
    let payload = json!({
        "id": id, "name": name, "phone": phone, "email": email, "address": address,
        "type": customer_type, "notes": notes, "active": active, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "customers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_customer(pool, id).await?.ok_or_else(|| "customer vanished immediately after update".to_string())
}

pub(crate) async fn do_deactivate_customer(pool: &SqlitePool, id: String) -> Result<(), String> {
    let existing = do_get_customer(pool, id.clone()).await?.ok_or_else(|| format!("unknown customer {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE customers SET active = 0, updated_at = ? WHERE id = ?")
        .bind(&updated_at)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": existing.name, "phone": existing.phone, "email": existing.email,
        "address": existing.address, "type": existing.customer_type, "notes": existing.notes,
        "active": false, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "customers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn create_customer(
    pool: State<'_, SqlitePool>,
    name: String, phone: String, email: Option<String>, address: Option<String>,
    r#type: String, notes: Option<String>,
) -> Result<Customer, String> {
    do_create_customer(pool.inner(), name, phone, email, address, r#type, notes).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_customer(
    pool: State<'_, SqlitePool>,
    id: String, name: String, phone: String, email: Option<String>, address: Option<String>,
    r#type: String, notes: Option<String>, active: bool,
) -> Result<Customer, String> {
    do_update_customer(pool.inner(), id, name, phone, email, address, r#type, notes, active).await
}

#[tauri::command]
pub async fn deactivate_customer(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_customer(pool.inner(), id).await
}
```

Append to the existing `#[cfg(test)] mod tests` block:

```rust
#[tokio::test]
async fn creates_a_customer_with_zero_starting_balance() {
    let pool = setup_test_db().await;
    let customer = do_create_customer(
        &pool, "New Customer".to_string(), "0771234567".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();

    assert_eq!(customer.balance_cents, 0);
    assert_eq!(customer.name, "New Customer");
}

#[tokio::test]
async fn update_never_changes_balance_cents() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Original".to_string(), "0771234567".to_string(), None, None,
        "retail".to_string(), None,
    ).await.unwrap();
    sqlx::query("UPDATE customers SET balance_cents = 4200 WHERE id = ?").bind(&created.id).execute(&pool).await.unwrap();

    let updated = do_update_customer(
        &pool, created.id.clone(), "Renamed".to_string(), "0771234567".to_string(), None, None,
        "wholesale".to_string(), None, true,
    ).await.unwrap();

    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.balance_cents, 4200, "update_customer's own UPDATE statement never touches balance_cents");
}

#[tokio::test]
async fn deactivate_preserves_all_other_fields() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Keep My Fields".to_string(), "0771234567".to_string(),
        Some("keep@example.com".to_string()), None, "retail".to_string(), None,
    ).await.unwrap();

    do_deactivate_customer(&pool, created.id.clone()).await.unwrap();

    let after = do_get_customer(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.name, "Keep My Fields");
    assert_eq!(after.email, Some("keep@example.com".to_string()));
    assert!(!after.active);
}

#[tokio::test]
async fn update_rejects_an_unknown_id() {
    let pool = setup_test_db().await;
    let result = do_update_customer(
        &pool, uuid::Uuid::new_v4().to_string(), "Ghost".to_string(), "0770000000".to_string(),
        None, None, "retail".to_string(), None, true,
    ).await;
    assert!(result.is_err());
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test commands::customers::tests`
Expected: FAIL — the new functions don't exist yet.

- [ ] **Step 3: Run to verify pass**

Run: `cd src-tauri && cargo test commands::customers::tests`
Expected: PASS (10 tests total).

- [ ] **Step 4: Register the new write commands**

Update `src-tauri/src/lib.rs`'s `invoke_handler!`:
```rust
commands::customers::create_customer,
commands::customers::update_customer,
commands::customers::deactivate_customer,
```

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/commands/customers.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): customer write commands (create/update/deactivate), never touching balance_cents"
```

---

### Task 4: Rust — `receive_payment` (delta-based, with idempotency marker from day one)

**Files:**
- Modify: `src-tauri/src/commands/customers.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `pub(crate) async fn do_receive_payment(pool: &SqlitePool, customer_id: String, amount_cents: i64, method: String, received_by: String) -> Result<(), String>` — one transaction: `balance_cents` decrement, a `payments` insert, a `ledger` insert (`kind = 'payment'`), and a `"balance_delta"` outbox entry carrying `paymentId` (the idempotency marker, unconditionally — no legacy fallback needed since this ships with the marker from the start).

- [ ] **Step 1: Write the failing tests**

Add to `src-tauri/src/commands/customers.rs`:

```rust
pub(crate) async fn do_receive_payment(
    pool: &SqlitePool,
    customer_id: String,
    amount_cents: i64,
    method: String,
    received_by: String,
) -> Result<(), String> {
    do_get_customer(pool, customer_id.clone()).await?.ok_or_else(|| format!("unknown customer {customer_id}"))?;

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query("UPDATE customers SET balance_cents = balance_cents - ? WHERE id = ?")
        .bind(amount_cents)
        .bind(&customer_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payment_id = uuid::Uuid::new_v4().to_string();
    let date = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO payments (id, customer_id, amount_cents, method, date, received_by) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&payment_id)
    .bind(&customer_id)
    .bind(amount_cents)
    .bind(&method)
    .bind(&date)
    .bind(&received_by)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let ledger_id = uuid::Uuid::new_v4().to_string();
    let label = format!("Payment ({method})");
    sqlx::query(
        "INSERT INTO ledger (id, customer_id, kind, ref_id, label, amount_cents, date) VALUES (?, ?, 'payment', ?, ?, ?, ?)",
    )
    .bind(&ledger_id)
    .bind(&customer_id)
    .bind(&payment_id)
    .bind(&label)
    .bind(-amount_cents)
    .bind(&date)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let ledger_payload = json!({
        "id": ledger_id, "customerId": customer_id, "kind": "payment",
        "refId": payment_id, "label": label, "amountCents": -amount_cents, "date": date,
    });
    enqueue_outbox_tx(&mut tx, "ledger", "upsert", &ledger_id, &ledger_payload).await.map_err(|e| e.to_string())?;

    // Delta payload always carries paymentId (the idempotency marker on the
    // remote push side) -- unlike Phase 2a's push_stock_delta, there is no
    // legacy pre-idempotency-fix payload shape to be backward-compatible
    // with, since this marker ships from this command's first commit.
    let delta_payload = json!({ "customerId": customer_id, "delta": -amount_cents, "paymentId": payment_id });
    enqueue_outbox_tx(&mut tx, "customers", "balance_delta", &customer_id, &delta_payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn receive_payment(
    pool: State<'_, SqlitePool>,
    customer_id: String,
    amount_cents: i64,
    method: String,
    received_by: String,
) -> Result<(), String> {
    do_receive_payment(pool.inner(), customer_id, amount_cents, method, received_by).await
}
```

Append to `#[cfg(test)] mod tests`:

```rust
#[tokio::test]
async fn receive_payment_decrements_the_local_balance() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Debtor".to_string(), "0771234567".to_string(), None, None, "retail".to_string(), None,
    ).await.unwrap();
    sqlx::query("UPDATE customers SET balance_cents = 5000 WHERE id = ?").bind(&created.id).execute(&pool).await.unwrap();

    do_receive_payment(&pool, created.id.clone(), 2000, "cash".to_string(), "user-1".to_string()).await.unwrap();

    let after = do_get_customer(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.balance_cents, 3000);
}

#[tokio::test]
async fn receive_payment_records_ledger_and_enqueues_two_outbox_entries() {
    let pool = setup_test_db().await;
    let created = do_create_customer(
        &pool, "Tracked".to_string(), "0771234567".to_string(), None, None, "retail".to_string(), None,
    ).await.unwrap();

    do_receive_payment(&pool, created.id.clone(), 1500, "card".to_string(), "user-1".to_string()).await.unwrap();

    let (kind, amount, label): (String, i64, String) =
        sqlx::query_as("SELECT kind, amount_cents, label FROM ledger WHERE customer_id = ?")
            .bind(&created.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kind, "payment");
    assert_eq!(amount, -1500);
    assert_eq!(label, "Payment (card)");

    // create_customer's own "upsert" entry, plus receive_payment's two
    // entries (ledger upsert + balance_delta).
    let (total_outbox,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&pool).await.unwrap();
    assert_eq!(total_outbox, 3);
    let (delta_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'customers' AND op = 'balance_delta'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(delta_count, 1);
}

#[tokio::test]
async fn receive_payment_rejects_an_unknown_customer() {
    let pool = setup_test_db().await;
    let result = do_receive_payment(
        &pool, uuid::Uuid::new_v4().to_string(), 1000, "cash".to_string(), "user-1".to_string(),
    ).await;
    assert!(result.is_err());
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test commands::customers::tests::receive_payment`
Expected: FAIL — `do_receive_payment` doesn't exist yet.

- [ ] **Step 3: Run to verify pass**

Run: `cd src-tauri && cargo test commands::customers::tests`
Expected: PASS (13 tests total).

- [ ] **Step 4: Register the command**

Update `src-tauri/src/lib.rs`'s `invoke_handler!`: `commands::customers::receive_payment,`

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/commands/customers.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): receive_payment — delta-based balance change + ledger entry, idempotency marker from day one"
```

---

### Task 5: Rust — extend sync for customers, ledger, and balance_delta

**Files:**
- Modify: `src-tauri/src/commands/sync.rs`

**Interfaces:**
- Modifies: `do_drain_and_push` gains branches for `("customers", "upsert")`, `("customers", "balance_delta")`, `("ledger", "upsert")`; `do_pull_and_apply` gains `pull_customers` and `pull_ledger`, reusing the exact self-healing malformed-timestamp handling and two-CTE idempotency pattern already proven for products/stock_delta.

- [ ] **Step 1: Write the failing two-device concurrent-payment test first**

Add to `src-tauri/src/commands/sync.rs`'s `#[cfg(test)] mod sync_tests`:

```rust
async fn cleanup_customers(pool: &PgPool) {
    sqlx::query("DELETE FROM ledger").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM payments").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM customers").execute(pool).await.unwrap();
}

// Direct proof that balance_delta sync is safe under concurrency, mirroring
// two_devices_pushing_stock_deltas_for_the_same_product_both_land exactly --
// two independent local outboxes (simulating two devices), each pushing its
// own payment for the SAME remote customer, both land regardless of order.
#[tokio::test]
async fn two_devices_receiving_payments_for_the_same_customer_both_land() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_customers(&remote).await;

    let customer_id: (String,) = sqlx::query_as(
        "INSERT INTO customers (name, phone, type, balance_cents, active) VALUES ('Shared Customer', '0770000000', 'retail', 10000, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();
    let customer_id = customer_id.0;

    let user_id = insert_test_user(&remote, "customer-sync-test@example.com").await;

    let payment_a: (String,) = sqlx::query_as(
        "INSERT INTO payments (customer_id, amount_cents, method, date, received_by) VALUES ($1::uuid, 3000, 'cash', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&customer_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let payment_b: (String,) = sqlx::query_as(
        "INSERT INTO payments (customer_id, amount_cents, method, date, received_by) VALUES ($1::uuid, 5000, 'cash', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&customer_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let device_a = crate::db::test_helpers::setup_test_db().await;
    let mut tx_a = device_a.begin().await.unwrap();
    enqueue_outbox_tx(
        &mut tx_a, "customers", "balance_delta", &customer_id,
        &serde_json::json!({ "customerId": customer_id, "delta": -3000, "paymentId": payment_a.0 }),
    ).await.unwrap();
    tx_a.commit().await.unwrap();

    let device_b = crate::db::test_helpers::setup_test_db().await;
    let mut tx_b = device_b.begin().await.unwrap();
    enqueue_outbox_tx(
        &mut tx_b, "customers", "balance_delta", &customer_id,
        &serde_json::json!({ "customerId": customer_id, "delta": -5000, "paymentId": payment_b.0 }),
    ).await.unwrap();
    tx_b.commit().await.unwrap();

    // Push B first, then A -- order must not matter.
    do_drain_and_push(&device_b, &remote).await.unwrap();
    do_drain_and_push(&device_a, &remote).await.unwrap();

    let (final_balance,): (i64,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
        .bind(&customer_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_balance, 2000, "10000 - 3000 - 5000 = 2000, regardless of which device's push landed first");

    cleanup_customers(&remote).await;
    sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
}

// Direct idempotency proof, shipped alongside the mechanism from day one
// (see the Phase 2b design spec §7) rather than added after a review finds
// the gap -- mirrors push_stock_delta_is_idempotent_under_outbox_redelivery.
#[tokio::test]
async fn push_balance_delta_is_idempotent_under_outbox_redelivery() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_customers(&remote).await;

    let customer_id: (String,) = sqlx::query_as(
        "INSERT INTO customers (name, phone, type, balance_cents, active) VALUES ('Idempotency Customer', '0770000000', 'retail', 10000, true) RETURNING id::text",
    )
    .fetch_one(&remote)
    .await
    .unwrap();
    let customer_id = customer_id.0;

    let user_id = insert_test_user(&remote, "customer-idempotency-test@example.com").await;

    let payment_id: (String,) = sqlx::query_as(
        "INSERT INTO payments (customer_id, amount_cents, method, date, received_by) VALUES ($1::uuid, 2500, 'cash', now(), $2::uuid) RETURNING id::text",
    )
    .bind(&customer_id)
    .bind(&user_id)
    .fetch_one(&remote)
    .await
    .unwrap();

    let payload = serde_json::json!({ "customerId": customer_id, "delta": -2500, "paymentId": payment_id.0 });

    push_balance_delta(&remote, &payload).await.unwrap();
    push_balance_delta(&remote, &payload).await.unwrap();

    let (final_balance,): (i64,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
        .bind(&customer_id)
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(final_balance, 7500, "10000 - 2500 applied exactly ONCE despite the delta being pushed twice");

    cleanup_customers(&remote).await;
    sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd src-tauri && cargo test commands::sync::sync_tests::two_devices_receiving_payments commands::sync::sync_tests::push_balance_delta_is_idempotent`
Expected: FAIL — `push_balance_delta` and the `("customers", "balance_delta")` dispatch arm don't exist yet.

- [ ] **Step 3: Extend `do_drain_and_push`**

Add three arms to the existing `match (entry.table_name.as_str(), entry.op.as_str())` in `do_drain_and_push`:
```rust
("customers", "upsert") => push_customer_upsert(remote, &entry.entity_id, &payload).await,
("customers", "balance_delta") => push_balance_delta(remote, &payload).await,
("ledger", "upsert") => push_ledger_upsert(remote, &payload).await,
```

Add the three handler functions, placed near `push_product_upsert`/`push_stock_delta`/`push_stock_movement_upsert`:

```rust
// A regular field edit's outbox payload NEVER carries balance_cents -- this
// INSERT's column list and ON CONFLICT clause deliberately exclude it so a
// regular edit can never clobber the authoritative running balance. Only
// push_balance_delta may ever change balance_cents in Postgres.
async fn push_customer_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let phone = payload["phone"].as_str().ok_or_else(|| "outbox payload missing phone".to_string())?;
    let email = payload["email"].as_str();
    let address = payload["address"].as_str();
    let customer_type = payload["type"].as_str().ok_or_else(|| "outbox payload missing type".to_string())?;
    let notes = payload["notes"].as_str();
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO customers (id, name, phone, email, address, type, notes, active, updated_at)
         VALUES ($1::uuid, $2, $3, $4, $5, $6, $7, $8, $9::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, phone = excluded.phone,
           email = excluded.email, address = excluded.address, type = excluded.type,
           notes = excluded.notes, active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(name)
    .bind(phone)
    .bind(email)
    .bind(address)
    .bind(customer_type)
    .bind(notes)
    .bind(active)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

// Reuses Phase 2a's push_stock_delta idempotency mechanism directly (see
// that function's comments for the full reasoning): a two-CTE query that
// marks the payment's applied_to_balance flag exactly once and only
// increments customers.balance_cents when that mark genuinely happened this
// call, so a crash-then-retry re-delivery of this same outbox entry is a
// correct, safe no-op instead of a silent double-application. Unlike
// push_stock_delta, there is no legacy-payload fallback here -- paymentId
// has always been required since this command's first commit.
async fn push_balance_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let customer_id = payload["customerId"].as_str().ok_or_else(|| "balance_delta payload missing customerId".to_string())?;
    let delta = payload["delta"].as_i64().ok_or_else(|| "balance_delta payload missing delta".to_string())?;
    let payment_id = payload["paymentId"].as_str().ok_or_else(|| "balance_delta payload missing paymentId".to_string())?;

    let (marked_count, updated_count): (i64, i64) = sqlx::query_as(
        "WITH marked AS (
           UPDATE payments SET applied_to_balance = true
           WHERE id = $1::uuid AND applied_to_balance = false
           RETURNING 1
         ), updated AS (
           UPDATE customers SET balance_cents = balance_cents + $2, updated_at = now()
           WHERE id = $3::uuid AND EXISTS (SELECT 1 FROM marked)
           RETURNING 1
         )
         SELECT (SELECT COUNT(*) FROM marked)::bigint, (SELECT COUNT(*) FROM updated)::bigint",
    )
    .bind(payment_id)
    .bind(delta as i32)
    .bind(customer_id)
    .fetch_one(remote)
    .await
    .map_err(|e| e.to_string())?;

    if marked_count == 1 && updated_count == 0 {
        return Err(format!(
            "push_balance_delta: payment {payment_id} was marked applied but customer {customer_id} was not \
             found/updated -- delta may be lost, investigate before this payment's marker suppresses any retry"
        ));
    }
    Ok(())
}

// ledger rows are append-only, exactly like stock_movements -- hence
// ON CONFLICT (id) DO NOTHING rather than a full DO UPDATE.
async fn push_ledger_upsert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let id = payload["id"].as_str().ok_or_else(|| "ledger payload missing id".to_string())?;
    let customer_id = payload["customerId"].as_str().ok_or_else(|| "ledger payload missing customerId".to_string())?;
    let kind = payload["kind"].as_str().ok_or_else(|| "ledger payload missing kind".to_string())?;
    let ref_id = payload["refId"].as_str().ok_or_else(|| "ledger payload missing refId".to_string())?;
    let label = payload["label"].as_str().ok_or_else(|| "ledger payload missing label".to_string())?;
    let amount_cents = payload["amountCents"].as_i64().ok_or_else(|| "ledger payload missing amountCents".to_string())?;
    let date = payload["date"].as_str().ok_or_else(|| "ledger payload missing date".to_string())?;

    sqlx::query(
        "INSERT INTO ledger (id, customer_id, kind, ref_id, label, amount_cents, date)
         VALUES ($1::uuid, $2::uuid, $3, $4::uuid, $5, $6, $7::timestamptz)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(customer_id)
    .bind(kind)
    .bind(ref_id)
    .bind(label)
    .bind(amount_cents as i32)
    .bind(date)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

- [ ] **Step 4: Run to verify pass**

Run: `cd src-tauri && cargo test commands::sync::sync_tests::two_devices_receiving_payments commands::sync::sync_tests::push_balance_delta_is_idempotent`
Expected: PASS.

Run: `cd src-tauri && cargo test commands::sync::sync_tests`
Expected: ALL existing sync tests still pass — the new branches must not change categories/products behavior at all.

- [ ] **Step 5: Extend `do_pull_and_apply` for customers and ledger**

Add two new cursor constants near `PRODUCTS_CURSOR_KEY`:
```rust
const CUSTOMERS_CURSOR_KEY: &str = "customers_last_pulled_at";
const LEDGER_CURSOR_KEY: &str = "ledger_last_pulled_at";
```

Update the dispatcher:
```rust
pub(crate) async fn do_pull_and_apply(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let mut total_applied = 0usize;
    total_applied += pull_categories(local, remote).await?;
    total_applied += pull_products(local, remote).await?;
    total_applied += pull_stock_movements(local, remote).await?;
    total_applied += pull_customers(local, remote).await?;
    total_applied += pull_ledger(local, remote).await?;
    Ok(total_applied)
}
```

Add `pull_customers` (mirrors `pull_products`'s exact structure: cursor self-heal, last-write-wins per row with local-row self-heal, `balance_cents` included in the pulled row):

```rust
#[derive(Debug, sqlx::FromRow)]
struct CustomerPullRow {
    id: String,
    name: String,
    phone: String,
    email: Option<String>,
    address: Option<String>,
    #[sqlx(rename = "type")]
    customer_type: String,
    balance_cents: i32,
    notes: Option<String>,
    active: bool,
    updated_at: DateTime<Utc>,
}

async fn pull_customers(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(CUSTOMERS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_customers: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<CustomerPullRow> = sqlx::query_as(
        "SELECT id::text, name, phone, email, address, type, balance_cents, notes, active, updated_at
         FROM customers WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.updated_at > latest {
            latest = row.updated_at;
        }

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM customers WHERE id = ?")
            .bind(&row.id)
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_customers: local row {} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal",
                        row.id
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO customers (id, name, phone, email, address, type, balance_cents, notes, active, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, phone = excluded.phone,
               email = excluded.email, address = excluded.address, type = excluded.type,
               balance_cents = excluded.balance_cents, notes = excluded.notes,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.name)
        .bind(&row.phone)
        .bind(&row.email)
        .bind(&row.address)
        .bind(&row.customer_type)
        .bind(row.balance_cents as i64)
        .bind(&row.notes)
        .bind(row.active)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(CUSTOMERS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[derive(Debug, sqlx::FromRow)]
struct LedgerPullRow {
    id: String,
    customer_id: String,
    kind: String,
    ref_id: String,
    label: String,
    amount_cents: i32,
    date: DateTime<Utc>,
}

// ledger rows are append-only and immutable once written (nothing ever
// updates an existing entry -- mirrors pull_stock_movements exactly),
// so this is insert-if-absent, no last-write-wins, `date` as the cursor
// field.
async fn pull_ledger(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(LEDGER_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_ledger: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<LedgerPullRow> = sqlx::query_as(
        "SELECT id::text, customer_id::text, kind, ref_id::text, label, amount_cents, date
         FROM ledger WHERE date > $1 ORDER BY date",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.date > latest {
            latest = row.date;
        }

        let result = sqlx::query(
            "INSERT INTO ledger (id, customer_id, kind, ref_id, label, amount_cents, date)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&row.id)
        .bind(&row.customer_id)
        .bind(&row.kind)
        .bind(&row.ref_id)
        .bind(&row.label)
        .bind(row.amount_cents as i64)
        .bind(row.date.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        if result.rows_affected() > 0 {
            applied += 1;
        }
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(LEDGER_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
```

- [ ] **Step 6: Write the failing pull test, then confirm it passes**

Add to `sync_tests`:

```rust
#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_customer_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = crate::db::test_helpers::setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_customers(&remote).await;

    sqlx::query(
        "INSERT INTO customers (name, phone, type, balance_cents, active) VALUES ('Remote Only Customer', '0770000000', 'retail', 0, true)",
    )
    .execute(&remote)
    .await
    .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM customers WHERE name = 'Remote Only Customer'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Remote Only Customer");

    cleanup_customers(&remote).await;
}
```

Run: `cd src-tauri && cargo test commands::sync::sync_tests::pull_and_apply_brings_a_remote_only_customer`
Expected: PASS (the implementation from Step 5 is already in place, so this should pass on the first run — TDD-style, it's still worth confirming it fails against a stubbed-out `pull_customers` if you want the red state, but the plan does not require a separate todo!()-based red step here since Step 5 already gave complete, non-placeholder code, unlike Task 6 of the Products plan).

- [ ] **Step 7: Run the full Rust suite**

Run: `cd src-tauri && cargo test`
Expected: every test across `db`, `auth`, `commands::categories`, `commands::products`, `commands::customers`, `commands::sync` passes — no regressions.

- [ ] **Step 8: Commit**

```powershell
git add src-tauri/src/commands/sync.rs
git commit -m "feat(desktop): sync customers/ledger — full-row upsert + delta-based balance_delta with idempotency from day one"
```

---

### Task 6: TypeScript — Tauri-backed customersRepo, paymentsRepo, ledgerRepo

**Files:**
- Create: `src/data/repositories-tauri/customers.ts`, `src/data/repositories-tauri/customers.test.ts`, `src/data/repositories-tauri/payments.ts`, `src/data/repositories-tauri/payments.test.ts`, `src/data/repositories-tauri/ledger.ts`, `src/data/repositories-tauri/ledger.test.ts`

**Interfaces:**
- Produces: `customersRepo` matching `src/data/repositories/customers.ts`'s exact public shape — `listPage`, `searchByName`, `listWithDues`, `getTotalDues`, `save`, `deactivate`. `paymentsRepo.receive(input)` matching `src/data/repositories/payments.ts`. `ledgerRepo.listForCustomer(customerId, after, pageSize)` matching `src/data/repositories/ledger.ts`.

- [ ] **Step 1: Write the failing tests**

`src/data/repositories-tauri/customers.test.ts`:

```ts
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { customersRepo } from "./customers";

const rustRow = (overrides: Partial<Record<string, unknown>> = {}) => ({
  id: "c1", name: "Apex Stores", phone: "0771234567", email: null, address: null,
  type: "retail", balanceCents: 0, notes: null, active: true,
  updatedAt: "2026-01-01T00:00:00Z",
  ...overrides,
});

describe("customersRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("listPage calls list_customers with filters/after/pageSize and maps the response", async () => {
    invokeMock.mockResolvedValue([[rustRow()], "next-cursor-token"]);

    const page = await customersRepo.listPage({ type: "retail" }, undefined, 25);

    expect(invokeMock).toHaveBeenCalledWith("list_customers", {
      filters: { type: "retail", duesOnly: undefined },
      after: undefined,
      pageSize: 25,
    });
    expect(page.rows).toEqual([
      { id: "c1", name: "Apex Stores", nameLower: "apex stores", phone: "0771234567", email: undefined,
        address: undefined, type: "retail", balanceCents: 0, notes: undefined, active: true },
    ]);
    expect(page.cursor).toBe("next-cursor-token");
  });

  it("searchByName calls search_customers_by_name", async () => {
    invokeMock.mockResolvedValue([rustRow({ name: "Blue Traders" })]);

    const results = await customersRepo.searchByName("blue", 10);

    expect(invokeMock).toHaveBeenCalledWith("search_customers_by_name", { prefix: "blue", max: 10 });
    expect(results[0].name).toBe("Blue Traders");
  });

  it("listWithDues calls list_customers_with_dues", async () => {
    invokeMock.mockResolvedValue([rustRow({ balanceCents: 5000 })]);

    const results = await customersRepo.listWithDues(50);

    expect(invokeMock).toHaveBeenCalledWith("list_customers_with_dues", { max: 50 });
    expect(results[0].balanceCents).toBe(5000);
  });

  it("getTotalDues calls get_total_dues and returns the numeric total", async () => {
    invokeMock.mockResolvedValue(4200);
    const total = await customersRepo.getTotalDues();
    expect(total).toBe(4200);
  });

  it("save() with id=null calls create_customer and never sends balanceCents", async () => {
    invokeMock.mockResolvedValue(rustRow());

    await customersRepo.save(null, {
      name: "Apex Stores", phone: "0771234567", type: "retail", balanceCents: 999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("create_customer", {
      name: "Apex Stores", phone: "0771234567", email: undefined, address: undefined,
      type: "retail", notes: undefined,
    });
  });

  it("save() with an id calls update_customer, never sending balanceCents", async () => {
    invokeMock.mockResolvedValue(rustRow());

    await customersRepo.save("c1", {
      name: "Renamed", phone: "0771234567", type: "wholesale", balanceCents: 999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("update_customer", {
      id: "c1", name: "Renamed", phone: "0771234567", email: undefined, address: undefined,
      type: "wholesale", notes: undefined, active: true,
    });
  });

  it("deactivate() calls deactivate_customer", async () => {
    invokeMock.mockResolvedValue(undefined);
    await customersRepo.deactivate("c1");
    expect(invokeMock).toHaveBeenCalledWith("deactivate_customer", { id: "c1" });
  });
});
```

`src/data/repositories-tauri/payments.test.ts`:

```ts
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { paymentsRepo } from "./payments";

describe("paymentsRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("receive() calls receive_payment with the same fields the feature UI passes", async () => {
    invokeMock.mockResolvedValue(undefined);

    await paymentsRepo.receive({ customerId: "c1", amountCents: 1500, method: "card", by: "user-1" });

    expect(invokeMock).toHaveBeenCalledWith("receive_payment", {
      customerId: "c1", amountCents: 1500, method: "card", receivedBy: "user-1",
    });
  });
});
```

`src/data/repositories-tauri/ledger.test.ts`:

```ts
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { ledgerRepo } from "./ledger";

describe("ledgerRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("listForCustomer calls list_ledger_for_customer and maps the response", async () => {
    invokeMock.mockResolvedValue([
      [{ id: "l1", customerId: "c1", kind: "payment", refId: "p1", label: "Payment (cash)", amountCents: -1500, date: "2026-01-01T00:00:00Z" }],
      "next-cursor",
    ]);

    const page = await ledgerRepo.listForCustomer("c1", undefined, 25);

    expect(invokeMock).toHaveBeenCalledWith("list_ledger_for_customer", {
      customerId: "c1", after: undefined, pageSize: 25,
    });
    expect(page.rows[0].label).toBe("Payment (cash)");
    expect(page.cursor).toBe("next-cursor");
  });
});
```

- [ ] **Step 1b: Run to verify failure**

Run: `npx vitest run src/data/repositories-tauri/customers.test.ts src/data/repositories-tauri/payments.test.ts src/data/repositories-tauri/ledger.test.ts`
Expected: FAIL — none of the three modules exist.

- [ ] **Step 2: Implement**

`src/data/repositories-tauri/customers.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";
import { customerSchema, type CustomerDoc } from "@/data/schemas";
import type { Page, WithId } from "@/data/repositories/helpers";

export interface CustomerFilters {
  type?: "retail" | "wholesale";
  duesOnly?: boolean;
}

interface CustomerRustRow {
  id: string;
  name: string;
  phone: string;
  email: string | null;
  address: string | null;
  type: "retail" | "wholesale";
  balanceCents: number;
  notes: string | null;
  active: boolean;
  updatedAt: string;
}

function toDoc(row: CustomerRustRow): WithId<CustomerDoc> {
  return {
    id: row.id,
    name: row.name,
    nameLower: row.name.toLowerCase(),
    phone: row.phone,
    email: row.email ?? undefined,
    address: row.address ?? undefined,
    type: row.type,
    balanceCents: row.balanceCents,
    notes: row.notes ?? undefined,
    active: row.active,
  } as WithId<CustomerDoc>;
}

export const customersRepo = {
  async listPage(filters: CustomerFilters = {}, after?: unknown, pageSize = 25): Promise<Page<CustomerDoc>> {
    const [rows, cursor] = await invoke<[CustomerRustRow[], unknown]>("list_customers", {
      filters: { type: filters.type, duesOnly: filters.duesOnly },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByName(prefix: string, max = 10): Promise<WithId<CustomerDoc>[]> {
    const rows = await invoke<CustomerRustRow[]>("search_customers_by_name", { prefix, max });
    return rows.map(toDoc);
  },

  async listWithDues(max = 100): Promise<WithId<CustomerDoc>[]> {
    const rows = await invoke<CustomerRustRow[]>("list_customers_with_dues", { max });
    return rows.map(toDoc);
  },

  async getTotalDues(): Promise<number> {
    return invoke<number>("get_total_dues");
  },

  async save(id: string | null, data: CustomerDoc): Promise<string> {
    const clean = customerSchema.parse({ ...data, nameLower: data.name.toLowerCase() });
    if (id) {
      const row = await invoke<CustomerRustRow>("update_customer", {
        id,
        name: clean.name,
        phone: clean.phone,
        email: clean.email,
        address: clean.address,
        type: clean.type,
        notes: clean.notes,
        active: clean.active,
      });
      return row.id;
    }
    const row = await invoke<CustomerRustRow>("create_customer", {
      name: clean.name,
      phone: clean.phone,
      email: clean.email,
      address: clean.address,
      type: clean.type,
      notes: clean.notes,
    });
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_customer", { id });
  },
};
```

`src/data/repositories-tauri/payments.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";

export const paymentsRepo = {
  async receive(input: {
    customerId: string;
    amountCents: number;
    method: "cash" | "card";
    by: string;
    saleId?: string;
  }): Promise<void> {
    await invoke<void>("receive_payment", {
      customerId: input.customerId,
      amountCents: input.amountCents,
      method: input.method,
      receivedBy: input.by,
    });
  },
};
```

(`input.saleId` is accepted, matching the real `paymentsRepo.receive`'s signature exactly, but not yet forwarded to `receive_payment` — the Rust command has no `sale_id` parameter in this phase, since nothing calls `receive` with a `saleId` until Sales/POS exists. Forwarding an unused field would require a Rust parameter with no current caller; omitting it keeps the signature honest about what this phase actually implements while still accepting the same TypeScript input shape the real feature code may eventually pass.)

`src/data/repositories-tauri/ledger.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";
import type { LedgerDoc } from "@/data/schemas";
import type { Page } from "@/data/repositories/helpers";

interface LedgerRustRow {
  id: string;
  customerId: string;
  kind: "sale" | "payment";
  refId: string;
  label: string;
  amountCents: number;
  date: string;
}

export const ledgerRepo = {
  async listForCustomer(customerId: string, after?: unknown, pageSize = 25): Promise<Page<LedgerDoc>> {
    const [rows, cursor] = await invoke<[LedgerRustRow[], unknown]>("list_ledger_for_customer", {
      customerId,
      after,
      pageSize,
    });
    return {
      rows: rows.map((row) => ({
        id: row.id,
        customerId: row.customerId,
        kind: row.kind,
        refId: row.refId,
        label: row.label,
        amountCents: row.amountCents,
        date: row.date,
      })) as never,
      cursor,
    };
  },
};
```

- [ ] **Step 3: Run everything**

Run: `cd src-tauri && cargo test` — all pass.
Run: `npx vitest run src/data/repositories-tauri/customers.test.ts src/data/repositories-tauri/payments.test.ts src/data/repositories-tauri/ledger.test.ts` — all pass.
Run: `npx tsc -b --noEmit` — clean.
Run: `npm test` — no regressions.

- [ ] **Step 4: Commit**

```powershell
git add src-tauri/src/commands/customers.rs src-tauri/src/lib.rs src/data/repositories-tauri/customers.ts src/data/repositories-tauri/customers.test.ts src/data/repositories-tauri/payments.ts src/data/repositories-tauri/payments.test.ts src/data/repositories-tauri/ledger.ts src/data/repositories-tauri/ledger.test.ts
git commit -m "feat(client): Tauri-backed customersRepo/paymentsRepo/ledgerRepo, same public interfaces as the Firestore versions"
```

---

### Task 7: Wire together + seed + end-to-end manual verification

**Files:**
- Modify: `src/app-tauri/TauriApp.tsx` (extend the Categories/Products tab toggle with a Customers tab), `vite.config.ts` (extend the `NOVAPOS_TARGET=tauri` alias array with `@/data/repositories/customers`, `@/data/repositories/payments`, `@/data/repositories/ledger`)
- Modify: `src-tauri/src/bin/seed.rs` (seed at least one customer for manual testing)

**Interfaces:**
- Produces: a running desktop app that exercises the full Customers stack — list/search/dues filtering, create/edit/deactivate, and receive-payment with the two-device delta-safety property — through the real, unmodified `src/features/customers/*.tsx`.

- [ ] **Step 1: Extend the Vite alias array**

`vite.config.ts`'s `isTauriTarget`-gated alias array gains three more entries, before the generic `@` entry:

```ts
{
  find: "@/data/repositories/customers",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/customers.ts"),
},
{
  find: "@/data/repositories/payments",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/payments.ts"),
},
{
  find: "@/data/repositories/ledger",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/ledger.ts"),
},
```

- [ ] **Step 2: Extend `TauriApp.tsx`'s tab toggle**

Before writing this step, read the current exact content of `src/app-tauri/TauriApp.tsx` (it was extended once already in Phase 2a with a `QueryClientProvider` and a `Tab = "categories" | "products"` toggle — do not assume its Phase-2a-era content is still current without checking). Add a `"customers"` value to the `Tab` union, a third `<button>` in `Nav`, and render `<CustomersPage />` (imported from `@/features/customers/CustomersPage`) for that tab — following the exact same pattern the Products tab already established. If `CustomersPage.tsx` or `ReceivePaymentDialog.tsx`/`StatementTab.tsx` import anything from `@/auth/AuthProvider` (the Firebase-backed module, like `ProductsPage.tsx` did in Phase 2a) that isn't already aliased, extend the alias the same way Phase 2a's Task 8 did — check first rather than assuming it's already covered.

- [ ] **Step 3: Seed a customer**

Extend `src-tauri/src/bin/seed.rs` to also insert one customer (idempotent, matching the existing `ON CONFLICT DO NOTHING`/`WHERE NOT EXISTS` patterns already used for the category/product seed rows — `customers` has no unique column suitable for `ON CONFLICT`, so use the same `WHERE NOT EXISTS (SELECT 1 FROM customers WHERE name = $1)` pattern the category seed already uses).

- [ ] **Step 4: Real manual verification**

```powershell
npm run desktop:dev
```

Sign in, navigate to the Customers tab, confirm the seeded customer appears, search for it by name, create a new customer, edit it (confirm name/phone changes sync to Postgres via `psql`, confirm `balance_cents` is untouched by the edit), open its detail view and use "Receive payment" (confirm the local UI updates immediately, confirm Postgres's `balance_cents` reflects the change after the next sync tick, confirm a `ledger` row appears in the Statement tab), and deactivate a customer.

Watch the console for at least 20 seconds past a sync tick, matching the verification discipline established in Phase 2a — confirm no recurring errors.

If no UI-automation tool is available in the execution environment (this was the case for Phase 2a's own Task 8), be explicit and honest about which of the above steps were actually clicked through versus verified only via compilation/`psql`/direct SQLite inspection — do not claim an interactive walkthrough happened if it didn't. Phase 2a's final whole-branch review found two Critical, UI-breaking bugs that only manifested when the component tree actually rendered and were invisible to every automated test — treat any un-clicked-through path in this phase with the same suspicion.

- [ ] **Step 5: Final full verification sweep**

Run: `cd src-tauri && cargo test` — all pass.
Run: `npx tsc -b --noEmit` — clean.
Run: `npm test` — no regressions.

- [ ] **Step 6: Commit**

```powershell
git add -A
git commit -m "feat: wire Customers into the Tauri app, seed data, end-to-end verification"
```

---

## Self-Review Notes

- **Spec coverage:** §3 (data model, incl. `applied_to_balance` from day one) → Task 1. §4 (sync model, upsert/balance_delta split, idempotency) → Tasks 3-5. §5 (Rust module layout) → Tasks 2-5. §6 (TS layer) → Task 6. §7 (testing strategy, incl. the two-device payment test and the idempotency test shipped alongside the mechanism, not after) → Task 5.
- **Placeholder scan:** no TBDs; Task 5's pull functions are given complete, non-placeholder code up front (unlike Phase 2a's Task 6, which deliberately used `todo!()` scaffolding for two functions) since this phase's pull logic is a direct, already-proven mechanical port of `pull_products`/`pull_stock_movements` with no open design questions to resolve mid-task.
- **Type consistency:** `customersRepo`/`paymentsRepo`/`ledgerRepo`'s method names/signatures (Task 6) match the real Firestore-based repos exactly (checked against `src/data/repositories/customers.ts`, `payments.ts`, `ledger.ts` directly before writing this plan, not assumed). The Rust `Customer`/`LedgerEntry` struct field names (Task 2) match what Task 6's TypeScript layer expects from every `invoke()` call, checked consistently across Tasks 2-6. `customer_type`'s `#[serde(rename = "type")]` is applied consistently everywhere the field crosses an IPC or JSON boundary (the model, `CustomerFilters`, every outbox payload).
- **Global Constraints applied:** every customer/payment-mutating Rust function uses the `do_xxx`/`#[tauri::command]` split; every local write is one transaction covering the table write + any audit insert + the outbox insert; `balance_cents` never appears in a regular `"upsert"` payload (enforced in Tasks 3 and 5's `push_customer_upsert`, verified by Task 3's `update_never_changes_balance_cents` test); `applied_to_balance`/`paymentId` ship from Task 4's first commit, with no legacy-fallback code path to maintain (unlike Phase 2a's retrofitted `push_stock_delta`); no Docker anywhere; no magic strings/numbers outside named constants (`CUSTOMERS_CURSOR_KEY`/`LEDGER_CURSOR_KEY` in Task 5).
