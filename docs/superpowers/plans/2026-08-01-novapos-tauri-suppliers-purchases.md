# Suppliers + Purchases Phase Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port Suppliers CRUD and the Purchases stock-in flow to the Tauri desktop app, reusing the real `src/features/suppliers/*` and `src/features/purchases/*` feature code unmodified, and fix a long-standing gap in the shared (non-Tauri) code where Purchases showed a raw supplier UUID instead of a name.

**Architecture:** Suppliers CRUD mirrors the established Customers-minus-balance pattern. `do_record_purchase` is one atomic local transaction (insert purchase + lines, per-line stock increment via the proven commutative `stock_delta` path, weighted-average cost update via an ordinary full-row product upsert — matching the real app's own accepted client-computed-cost race, not a more rigorous server-side recomputation).

**Tech Stack:** Tauri 2, Rust, sqlx (SQLite local + Postgres remote), React, react-router-dom, Vitest/RTL, TanStack Query.

## Global Constraints

- Task 1 is a deliberate, scoped exception to "zero changes to feature files" — it touches shared (non-Tauri-specific) code (`src/data/schemas.ts`, `src/data/repositories/purchases.ts`, `src/features/purchases/PurchaseFormDialog.tsx`, `src/features/purchases/purchaseColumns.tsx`) and must be verified against the real Firebase/Firestore path before any Tauri work begins. Every task after Task 1 follows the normal "zero changes to feature files" rule.
- Weighted-average cost sync matches the real app's already-accepted client-computed-then-overwrite race — no server-side recomputation, no new outbox op types for cost. This was an explicit user decision (design spec §5), not an oversight — do not "improve" it mid-implementation.
- Every local write that touches more than one table happens inside one `sqlx::Transaction`, with outbox entries enqueued in the SAME transaction (established pattern, `src-tauri/src/commands/sync.rs:16-34`).
- A regular field-edit outbox payload must never carry a value only a delta-op may change (`stock_qty` via `stock_delta`). `cost_price_cents` is explicitly NOT one of these — per the design decision above, it travels as an ordinary field in the full-row `products`/`upsert` payload, same as any other regular product edit.
- New Postgres migrations go in `src-tauri/migrations/postgres/`, new SQLite migrations in `src-tauri/migrations/sqlite/` — append-only numbered files, never edit an existing one. Current tips: `postgres/0008_summaries.sql`, `sqlite/0010_outbox_summary_delta.sql`.
- Tauri command parameter names are plain Rust snake_case; the IPC layer auto-converts to/from camelCase JS keys automatically.
- Any local write must fail loudly BEFORE mutating anything if a referenced entity (supplier, product) doesn't exist locally — established convention throughout this codebase.

---

## Task 1: Firebase-side fix — denormalize `supplierName` onto purchases

**Files:**
- Modify: `src/data/schemas.ts` (`purchaseSchema`)
- Modify: `src/data/repositories/purchases.ts` (`purchasesRepo.record`)
- Modify: `src/features/purchases/PurchaseFormDialog.tsx`
- Modify: `src/features/purchases/purchaseColumns.tsx`
- Test: `src/data/repositories/sales.int.test.ts` pattern — check whether an equivalent `purchases.int.test.ts` exists; if not, this task relies on the existing unit/type-check suite plus a manual read of the affected files, matching how minor schema additions have been verified in this project when no integration-test harness covers the specific repo.

**Interfaces:**
- Produces: `PurchaseDoc.supplierName?: string` — consumed by Task 2's Postgres/SQLite schema (`purchases.supplier_name`) and every later Rust/TS task that reads or writes a purchase.

- [ ] **Step 1: Add `supplierName` to `purchaseSchema`**

In `src/data/schemas.ts`, find:
```ts
export const purchaseSchema = z.object({
  supplierId: z.string().optional(),
  lines: z.array(purchaseLineSchema).min(1),
  totalCents: cents,
  date: isoDate,
  createdBy: z.string().min(1),
});
```
Change to:
```ts
export const purchaseSchema = z.object({
  supplierId: z.string().optional(),
  supplierName: z.string().optional(),
  lines: z.array(purchaseLineSchema).min(1),
  totalCents: cents,
  date: isoDate,
  createdBy: z.string().min(1),
});
```

- [ ] **Step 2: Thread `supplierName` through `purchasesRepo.record`**

In `src/data/repositories/purchases.ts`, find the `record` method's input type and `parse(purchaseSchema, {...})` call:
```ts
async record(input: {
    supplierId?: string;
    lines: PurchaseLineInput[];
    by: string;
  }): Promise<string> {
    const totalCents = input.lines.reduce((s, l) => s + Math.round(l.qty * l.unitCostCents), 0);
    const purchase = parse(purchaseSchema, {
      supplierId: input.supplierId,
      lines: input.lines,
      totalCents,
      date: nowIso(),
      createdBy: input.by,
    });
```
Change to:
```ts
async record(input: {
    supplierId?: string;
    supplierName?: string;
    lines: PurchaseLineInput[];
    by: string;
  }): Promise<string> {
    const totalCents = input.lines.reduce((s, l) => s + Math.round(l.qty * l.unitCostCents), 0);
    const purchase = parse(purchaseSchema, {
      supplierId: input.supplierId,
      supplierName: input.supplierName,
      lines: input.lines,
      totalCents,
      date: nowIso(),
      createdBy: input.by,
    });
```

- [ ] **Step 3: Pass `supplierName` from `PurchaseFormDialog.tsx`**

In `src/features/purchases/PurchaseFormDialog.tsx`, find:
```ts
async function save() {
    try {
      await purchasesRepo.record({
        supplierId: supplier?.id,
        lines: lines.map(({ product: _p, ...line }) => line),
        by: uid!,
      });
```
Change to:
```ts
async function save() {
    try {
      await purchasesRepo.record({
        supplierId: supplier?.id,
        supplierName: supplier?.name,
        lines: lines.map(({ product: _p, ...line }) => line),
        by: uid!,
      });
```

- [ ] **Step 4: Render the name instead of the raw id in `purchaseColumns.tsx`**

In `src/features/purchases/purchaseColumns.tsx`, find:
```tsx
    {
      accessorKey: "supplierId",
      header: "Supplier",
      // PurchaseDoc stores only a supplierId (no denormalized supplier name,
      // unlike SaleDoc.customerName) — resolving it to a name would require
      // an ad-hoc cross-collection join in the table, which is out of scope
      // here. Show the raw id, or a walk-in fallback when absent.
      cell: ({ getValue }) => {
        const id = getValue<string | undefined>();
        return id ? <span className="font-mono text-xs">{id}</span> : "Walk-in";
      },
    },
```
Change to:
```tsx
    {
      id: "supplier",
      header: "Supplier",
      cell: ({ row }) => row.original.supplierName ?? "Walk-in",
    },
```

- [ ] **Step 5: Verify**

```
npx tsc -b --noEmit
npm test
```
Expected: `tsc` clean, no regressions. `purchaseColumns.tsx`'s `accessorKey: "supplierId"` becoming `id: "supplier"` with a `cell` reading `row.original` directly means no column-id collision and no `PurchaseDoc` field requirement beyond what's now on the type.

- [ ] **Step 6: Commit**

```bash
git add src/data/schemas.ts src/data/repositories/purchases.ts src/features/purchases/PurchaseFormDialog.tsx src/features/purchases/purchaseColumns.tsx
git commit -m "fix: denormalize supplierName onto purchases, matching SaleDoc.customerName"
```

---

## Task 2: Migrations — `suppliers`, `purchases`, `purchase_lines` tables

**Files:**
- Create: `src-tauri/migrations/postgres/0009_suppliers_purchases.sql`
- Create: `src-tauri/migrations/sqlite/0011_suppliers_purchases.sql`
- Modify: `src-tauri/src/db.rs` (the four table-list regression tests)

**Interfaces:**
- Produces: `suppliers`, `purchases`, `purchase_lines` tables (both databases).

- [ ] **Step 1: Write the Postgres migration**

`src-tauri/migrations/postgres/0009_suppliers_purchases.sql`:

```sql
CREATE TABLE suppliers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  phone text,
  address text,
  active boolean NOT NULL DEFAULT true,
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE purchases (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  supplier_id uuid REFERENCES suppliers(id),
  supplier_name text,
  total_cents integer NOT NULL,
  date timestamptz NOT NULL,
  created_by uuid NOT NULL REFERENCES users(id)
);

CREATE TABLE purchase_lines (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  purchase_id uuid NOT NULL REFERENCES purchases(id),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL,
  unit_cost_cents integer NOT NULL
);
```

- [ ] **Step 2: Write the SQLite migration**

`src-tauri/migrations/sqlite/0011_suppliers_purchases.sql`:

```sql
CREATE TABLE suppliers (
  id text PRIMARY KEY,
  name text NOT NULL,
  phone text,
  address text,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE purchases (
  id text PRIMARY KEY,
  supplier_id text,
  supplier_name text,
  total_cents integer NOT NULL,
  date text NOT NULL,
  created_by text NOT NULL
);

CREATE TABLE purchase_lines (
  id text PRIMARY KEY,
  purchase_id text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL,
  unit_cost_cents integer NOT NULL
);
```

- [ ] **Step 3: Update the four table-list regression tests**

`src-tauri/src/db.rs` — update all four (`migrations_create_the_expected_tables`, `local_migrations_include_customers_payments_and_ledger` — both SQLite; `remote_pool_migrates_the_expected_tables`, `remote_migrations_include_customers_payments_and_ledger` — both Postgres).

SQLite lists become:
```rust
vec![
    "categories", "customers", "devices", "ledger", "outbox", "payments",
    "products", "purchase_lines", "purchases", "sale_lines", "sales",
    "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
    "suppliers", "sync_state",
]
```

Postgres lists become:
```rust
vec![
    "categories", "customers", "devices", "ledger", "payments",
    "products", "purchase_lines", "purchases", "sale_lines", "sales",
    "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
    "suppliers", "users",
]
```

- [ ] **Step 4: Run migrations and the updated tests**

```
cd src-tauri
cargo test db::tests -- --nocapture
```
Expected: 5 passed.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/migrations/postgres/0009_suppliers_purchases.sql src-tauri/migrations/sqlite/0011_suppliers_purchases.sql src-tauri/src/db.rs
git commit -m "feat(desktop): add suppliers, purchases, purchase_lines tables"
```

---

## Task 3: Suppliers CRUD — Rust commands

**Files:**
- Modify: `src-tauri/src/models.rs` (add `Supplier`)
- Create: `src-tauri/src/commands/suppliers.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `pub(crate) async fn do_list_suppliers(pool, after: Option<String>, page_size: i64) -> Result<(Vec<Supplier>, Option<String>), String>`, `do_search_suppliers_by_name(pool, prefix: String, max: i64) -> Result<Vec<Supplier>, String>`, `do_get_supplier(pool, id: String) -> Result<Option<Supplier>, String>`, `do_create_supplier(pool, name, phone: Option<String>, address: Option<String>) -> Result<Supplier, String>`, `do_update_supplier(pool, id, name, phone, address, active: bool) -> Result<Supplier, String>`, `do_deactivate_supplier(pool, id) -> Result<(), String>` — consumed by Task 4 (preflight existence check for `do_record_purchase`) and Task 7 (TS repo).

- [ ] **Step 1: Add the `Supplier` model**

Append to `src-tauri/src/models.rs`:

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Supplier {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub active: bool,
    pub updated_at: String,
}
```

- [ ] **Step 2: Write `src-tauri/src/commands/suppliers.rs`**

This mirrors `commands/customers.rs`'s CRUD shape exactly, minus everything balance/payment/ledger-related:

```rust
use crate::commands::sync::enqueue_outbox_tx;
use crate::models::Supplier;
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;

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

const SUPPLIER_COLUMNS: &str = "id, name, phone, address, active, updated_at";

pub(crate) async fn do_list_suppliers(
    pool: &SqlitePool,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Supplier>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let sql = format!(
        "SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE active = 1{cursor_clause} \
         ORDER BY name COLLATE NOCASE, id LIMIT ?",
        cursor_clause = if after.is_some() { " AND (name COLLATE NOCASE, id) > (? COLLATE NOCASE, ?)" } else { "" },
    );
    let mut query = sqlx::query_as::<_, Supplier>(&sql);
    if let Some(a) = &after {
        let cursor = decode_cursor(a)?;
        query = query.bind(cursor.sort_value).bind(cursor.id);
    }
    let mut rows = query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let has_more = (rows.len() as i64) > page_size;
    rows.truncate(page_size as usize);
    let next_cursor = if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.name, &last.id)) };

    Ok((rows, next_cursor))
}

pub(crate) async fn do_search_suppliers_by_name(pool: &SqlitePool, prefix: String, max: i64) -> Result<Vec<Supplier>, String> {
    let like_pattern = format!("{prefix}%");
    sqlx::query_as(&format!(
        "SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE active = 1 AND name LIKE ? COLLATE NOCASE ORDER BY name COLLATE NOCASE LIMIT ?"
    ))
    .bind(like_pattern)
    .bind(max)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_get_supplier(pool: &SqlitePool, id: String) -> Result<Option<Supplier>, String> {
    sqlx::query_as(&format!("SELECT {SUPPLIER_COLUMNS} FROM suppliers WHERE id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_suppliers(pool: State<'_, SqlitePool>, after: Option<String>, page_size: i64) -> Result<(Vec<Supplier>, Option<String>), String> {
    do_list_suppliers(pool.inner(), after, page_size).await
}

#[tauri::command]
pub async fn search_suppliers_by_name(pool: State<'_, SqlitePool>, prefix: String, max: i64) -> Result<Vec<Supplier>, String> {
    do_search_suppliers_by_name(pool.inner(), prefix, max).await
}

#[tauri::command]
pub async fn get_supplier(pool: State<'_, SqlitePool>, id: String) -> Result<Option<Supplier>, String> {
    do_get_supplier(pool.inner(), id).await
}

pub(crate) async fn do_create_supplier(
    pool: &SqlitePool,
    name: String,
    phone: Option<String>,
    address: Option<String>,
) -> Result<Supplier, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO suppliers (id, name, phone, address, active, updated_at) VALUES (?, ?, ?, ?, 1, ?)")
        .bind(&id).bind(&name).bind(&phone).bind(&address).bind(&updated_at)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let payload = json!({ "id": id, "name": name, "phone": phone, "address": address, "active": true, "updatedAt": updated_at });
    enqueue_outbox_tx(&mut tx, "suppliers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_supplier(pool, id).await?.ok_or_else(|| "supplier vanished immediately after insert".to_string())
}

pub(crate) async fn do_update_supplier(
    pool: &SqlitePool,
    id: String,
    name: String,
    phone: Option<String>,
    address: Option<String>,
    active: bool,
) -> Result<Supplier, String> {
    do_get_supplier(pool, id.clone()).await?.ok_or_else(|| format!("unknown supplier {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE suppliers SET name = ?, phone = ?, address = ?, active = ?, updated_at = ? WHERE id = ?")
        .bind(&name).bind(&phone).bind(&address).bind(active).bind(&updated_at).bind(&id)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let payload = json!({ "id": id, "name": name, "phone": phone, "address": address, "active": active, "updatedAt": updated_at });
    enqueue_outbox_tx(&mut tx, "suppliers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_supplier(pool, id).await?.ok_or_else(|| "supplier vanished immediately after update".to_string())
}

pub(crate) async fn do_deactivate_supplier(pool: &SqlitePool, id: String) -> Result<(), String> {
    let existing = do_get_supplier(pool, id.clone()).await?.ok_or_else(|| format!("unknown supplier {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE suppliers SET active = 0, updated_at = ? WHERE id = ?")
        .bind(&updated_at).bind(&id)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": existing.name, "phone": existing.phone, "address": existing.address,
        "active": false, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "suppliers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn create_supplier(pool: State<'_, SqlitePool>, name: String, phone: Option<String>, address: Option<String>) -> Result<Supplier, String> {
    do_create_supplier(pool.inner(), name, phone, address).await
}

#[tauri::command]
pub async fn update_supplier(pool: State<'_, SqlitePool>, id: String, name: String, phone: Option<String>, address: Option<String>, active: bool) -> Result<Supplier, String> {
    do_update_supplier(pool.inner(), id, name, phone, address, active).await
}

#[tauri::command]
pub async fn deactivate_supplier(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_supplier(pool.inner(), id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    #[tokio::test]
    async fn creates_and_lists_a_supplier() {
        let pool = setup_test_db().await;
        let created = do_create_supplier(&pool, "Acme Traders".to_string(), Some("0771234567".to_string()), None).await.unwrap();
        assert_eq!(created.active, true);

        let (page, cursor) = do_list_suppliers(&pool, None, 10).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].name, "Acme Traders");
        assert!(cursor.is_none());
    }

    #[tokio::test]
    async fn search_by_name_matches_a_case_insensitive_prefix() {
        let pool = setup_test_db().await;
        do_create_supplier(&pool, "Blue Distributors".to_string(), None, None).await.unwrap();
        do_create_supplier(&pool, "Red Distributors".to_string(), None, None).await.unwrap();

        let results = do_search_suppliers_by_name(&pool, "blue".to_string(), 10).await.unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "Blue Distributors");
    }

    #[tokio::test]
    async fn update_never_loses_fields_and_deactivate_preserves_them() {
        let pool = setup_test_db().await;
        let created = do_create_supplier(&pool, "Original".to_string(), Some("111".to_string()), None).await.unwrap();

        let updated = do_update_supplier(&pool, created.id.clone(), "Renamed".to_string(), Some("222".to_string()), Some("New Address".to_string()), true).await.unwrap();
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.address, Some("New Address".to_string()));

        do_deactivate_supplier(&pool, created.id.clone()).await.unwrap();
        let after = do_get_supplier(&pool, created.id).await.unwrap().unwrap();
        assert_eq!(after.name, "Renamed", "deactivate must preserve all other fields");
        assert!(!after.active);
    }

    #[tokio::test]
    async fn update_rejects_an_unknown_id() {
        let pool = setup_test_db().await;
        let result = do_update_supplier(&pool, uuid::Uuid::new_v4().to_string(), "Ghost".to_string(), None, None, true).await;
        assert!(result.is_err());
    }
}
```

- [ ] **Step 3: Register the module and commands**

`src-tauri/src/commands/mod.rs` — current contents are `categories, customers, devices, products, sales, sync` (alphabetical). Add `pub mod suppliers;` between `sales` and `sync`.

`src-tauri/src/lib.rs` — add after `commands::sales::get_my_sales_total,`:
```rust
commands::suppliers::list_suppliers,
commands::suppliers::search_suppliers_by_name,
commands::suppliers::get_supplier,
commands::suppliers::create_supplier,
commands::suppliers::update_supplier,
commands::suppliers::deactivate_supplier,
```

- [ ] **Step 4: Run tests**

```
cd src-tauri
cargo test commands::suppliers::tests -- --nocapture
```
Expected: 4 passed.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/models.rs src-tauri/src/commands/suppliers.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): suppliers CRUD commands"
```

---

## Task 4: `do_record_purchase` + `do_list_purchases`

**Files:**
- Modify: `src-tauri/src/models.rs` (add `Purchase`, `PurchaseLine`, `PurchaseWithLines`)
- Create: `src-tauri/src/commands/purchases.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `crate::commands::suppliers::do_get_supplier` (Task 3), `crate::commands::products::do_get_product` (existing), `crate::commands::sync::enqueue_outbox_tx` (existing).
- Produces: `pub(crate) async fn do_record_purchase(pool, input: RecordPurchaseInput) -> Result<PurchaseWithLines, String>`, `pub(crate) async fn do_list_purchases(pool, filters: PurchaseFilters, after: Option<String>, page_size: i64) -> Result<(Vec<PurchaseWithLines>, Option<String>), String>` — consumed by Task 8's TS repo.

- [ ] **Step 1: Add the models**

Append to `src-tauri/src/models.rs`:

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Purchase {
    pub id: String,
    pub supplier_id: Option<String>,
    pub supplier_name: Option<String>,
    pub total_cents: i64,
    pub date: String,
    pub created_by: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseLine {
    pub id: String,
    pub purchase_id: String,
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_cost_cents: i64,
}

// Not a #[derive(FromRow)] type -- purchase_lines is a separate table,
// assembled onto its parent Purchase in Rust, not read off one flat SQL row.
// Mirrors SaleWithLines exactly.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseWithLines {
    #[serde(flatten)]
    pub purchase: Purchase,
    pub lines: Vec<PurchaseLine>,
}
```

- [ ] **Step 2: Write the failing tests for `do_record_purchase`**

`src-tauri/src/commands/purchases.rs` (new file):

```rust
use crate::commands::sync::enqueue_outbox_tx;
use crate::models::{Purchase, PurchaseLine, PurchaseWithLines};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use std::collections::HashMap;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordPurchaseLine {
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_cost_cents: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordPurchaseInput {
    pub supplier_id: Option<String>,
    pub supplier_name: Option<String>,
    pub lines: Vec<RecordPurchaseLine>,
    pub created_by: String,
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

const PURCHASE_COLUMNS: &str = "id, supplier_id, supplier_name, total_cents, date, created_by";

async fn lines_for_purchases(pool: &SqlitePool, purchase_ids: &[String]) -> Result<HashMap<String, Vec<PurchaseLine>>, String> {
    if purchase_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders = purchase_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT id, purchase_id, product_id, name, qty, unit_cost_cents FROM purchase_lines WHERE purchase_id IN ({placeholders})"
    );
    let mut query = sqlx::query_as::<_, PurchaseLine>(&sql);
    for id in purchase_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await.map_err(|e| e.to_string())?;
    let mut by_purchase: HashMap<String, Vec<PurchaseLine>> = HashMap::new();
    for row in rows {
        by_purchase.entry(row.purchase_id.clone()).or_default().push(row);
    }
    Ok(by_purchase)
}

fn attach_lines(purchases: Vec<Purchase>, mut lines_by_purchase: HashMap<String, Vec<PurchaseLine>>) -> Vec<PurchaseWithLines> {
    purchases
        .into_iter()
        .map(|purchase| {
            let lines = lines_by_purchase.remove(&purchase.id).unwrap_or_default();
            PurchaseWithLines { purchase, lines }
        })
        .collect()
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseFilters {
    pub supplier_id: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

pub(crate) async fn do_list_purchases(
    pool: &SqlitePool,
    filters: PurchaseFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<PurchaseWithLines>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let mut clauses = String::new();
    if filters.supplier_id.is_some() {
        clauses.push_str(" AND supplier_id = ?");
    }
    if filters.date_from.is_some() {
        clauses.push_str(" AND date >= ?");
    }
    if filters.date_to.is_some() {
        clauses.push_str(" AND date <= ?");
    }
    let cursor_clause = if after.is_some() { " AND (date, id) < (?, ?)" } else { "" };
    let sql = format!("SELECT {PURCHASE_COLUMNS} FROM purchases WHERE 1=1{clauses}{cursor_clause} ORDER BY date DESC, id DESC LIMIT ?");

    let mut query = sqlx::query_as::<_, Purchase>(&sql);
    if let Some(v) = &filters.supplier_id { query = query.bind(v); }
    if let Some(v) = &filters.date_from { query = query.bind(v); }
    if let Some(v) = &filters.date_to { query = query.bind(v); }
    if let Some(a) = &after {
        let cursor = decode_cursor(a)?;
        query = query.bind(cursor.sort_value).bind(cursor.id);
    }
    let mut rows = query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let has_more = (rows.len() as i64) > page_size;
    rows.truncate(page_size as usize);
    let next_cursor = if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.date, &last.id)) };

    let purchase_ids: Vec<String> = rows.iter().map(|p| p.id.clone()).collect();
    let lines_by_purchase = lines_for_purchases(pool, &purchase_ids).await?;
    Ok((attach_lines(rows, lines_by_purchase), next_cursor))
}

pub(crate) async fn do_get_purchase(pool: &SqlitePool, id: String) -> Result<Option<PurchaseWithLines>, String> {
    let sql = format!("SELECT {PURCHASE_COLUMNS} FROM purchases WHERE id = ?");
    let purchase: Option<Purchase> = sqlx::query_as(&sql).bind(&id).fetch_optional(pool).await.map_err(|e| e.to_string())?;
    match purchase {
        None => Ok(None),
        Some(purchase) => {
            let lines_by_purchase = lines_for_purchases(pool, &[id]).await?;
            Ok(Some(attach_lines(vec![purchase], lines_by_purchase).into_iter().next().unwrap()))
        }
    }
}

#[tauri::command]
pub async fn list_purchases(pool: State<'_, SqlitePool>, filters: PurchaseFilters, after: Option<String>, page_size: i64) -> Result<(Vec<PurchaseWithLines>, Option<String>), String> {
    do_list_purchases(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn get_purchase(pool: State<'_, SqlitePool>, id: String) -> Result<Option<PurchaseWithLines>, String> {
    do_get_purchase(pool.inner(), id).await
}

// Direct Rust port of src/domain/costing.ts's weightedAverageCost -- same
// formula, same edge case (oldQty <= 0 returns addCostCents directly, i.e. a
// brand-new product's first purchase just sets its cost, no averaging).
fn weighted_average_cost(old_qty: f64, old_cost_cents: i64, add_qty: f64, add_cost_cents: i64) -> i64 {
    if old_qty <= 0.0 {
        return add_cost_cents;
    }
    ((old_qty * old_cost_cents as f64 + add_qty * add_cost_cents as f64) / (old_qty + add_qty)).round() as i64
}

pub(crate) async fn do_record_purchase(pool: &SqlitePool, input: RecordPurchaseInput) -> Result<PurchaseWithLines, String> {
    if input.lines.is_empty() {
        return Err("a purchase must have at least one line".to_string());
    }
    if let Some(supplier_id) = &input.supplier_id {
        crate::commands::suppliers::do_get_supplier(pool, supplier_id.clone())
            .await?
            .ok_or_else(|| format!("unknown supplier {supplier_id}"))?;
    }
    let mut current_products = Vec::with_capacity(input.lines.len());
    for l in &input.lines {
        let product = crate::commands::products::do_get_product(pool, l.product_id.clone())
            .await?
            .ok_or_else(|| format!("unknown product {}", l.product_id))?;
        current_products.push(product);
    }

    let id = uuid::Uuid::new_v4().to_string();
    let date = chrono::Utc::now().to_rfc3339();
    let total_cents: i64 = input.lines.iter().map(|l| (l.qty * l.unit_cost_cents as f64).round() as i64).sum();

    // Line ids are generated up front (not inside the loop below) so the SAME
    // id is used for each line's local INSERT and its entry in the purchase's
    // outbox "lines" array -- push_purchase_upsert (Task 5) reads an "id" per
    // line and uses it as the remote row's primary key, so a push retry after
    // a partial failure must always resend the identical ids. Mirrors
    // do_commit_sale's identical line_ids/lines_json pattern exactly.
    let line_ids: Vec<String> = input.lines.iter().map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let lines_json: Vec<serde_json::Value> = input
        .lines
        .iter()
        .zip(&line_ids)
        .map(|(l, line_id)| {
            json!({ "id": line_id, "productId": l.product_id, "name": l.name, "qty": l.qty, "unitCostCents": l.unit_cost_cents })
        })
        .collect();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query("INSERT INTO purchases (id, supplier_id, supplier_name, total_cents, date, created_by) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&id).bind(&input.supplier_id).bind(&input.supplier_name).bind(total_cents).bind(&date).bind(&input.created_by)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    // "lines" is nested inside this SAME payload -- purchase_lines rows are
    // not independently synced, exactly mirroring sale_lines/do_commit_sale.
    // See push_purchase_upsert (Task 5), which reads this array to also
    // insert the remote purchase_lines rows in the same push.
    let purchase_payload = json!({
        "id": id, "supplierId": input.supplier_id, "supplierName": input.supplier_name,
        "totalCents": total_cents, "date": date, "createdBy": input.created_by, "lines": lines_json,
    });
    enqueue_outbox_tx(&mut tx, "purchases", "upsert", &id, &purchase_payload).await.map_err(|e| e.to_string())?;

    for ((l, current), line_id) in input.lines.iter().zip(&current_products).zip(&line_ids) {
        sqlx::query("INSERT INTO purchase_lines (id, purchase_id, product_id, name, qty, unit_cost_cents) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(line_id).bind(&id).bind(&l.product_id).bind(&l.name).bind(l.qty).bind(l.unit_cost_cents)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        let new_cost = weighted_average_cost(current.stock_qty, current.cost_price_cents, l.qty, l.unit_cost_cents);

        sqlx::query("UPDATE products SET stock_qty = stock_qty + ?, cost_price_cents = ? WHERE id = ?")
            .bind(l.qty).bind(new_cost).bind(&l.product_id)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;

        let movement_id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO stock_movements (id, product_id, kind, qty_delta, ref_id, date, by) VALUES (?, ?, 'purchase', ?, ?, ?, ?)")
            .bind(&movement_id).bind(&l.product_id).bind(l.qty).bind(&id).bind(&date).bind(&input.created_by)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;
        let movement_payload = json!({
            "id": movement_id, "productId": l.product_id, "kind": "purchase",
            "qtyDelta": l.qty, "refId": id, "date": date, "by": input.created_by,
        });
        enqueue_outbox_tx(&mut tx, "stock_movements", "upsert", &movement_id, &movement_payload).await.map_err(|e| e.to_string())?;

        let delta_payload = json!({ "productId": l.product_id, "delta": l.qty, "movementId": movement_id });
        enqueue_outbox_tx(&mut tx, "products", "stock_delta", &l.product_id, &delta_payload).await.map_err(|e| e.to_string())?;

        // Weighted-average cost travels as an ordinary FULL-ROW products
        // upsert -- matches the real app's own accepted client-computed-cost
        // race (design spec §5), not a server-recomputed delta. Every other
        // field is carried unchanged from the preflight-fetched row; only
        // cost_price_cents (and updated_at) reflect this purchase's effect.
        // stock_qty is deliberately absent -- only stock_delta may change it.
        let product_payload = json!({
            "id": current.id, "name": current.name, "sku": current.sku, "categoryId": current.category_id,
            "unit": current.unit, "costPriceCents": new_cost, "retailPriceCents": current.retail_price_cents,
            "wholesalePriceCents": current.wholesale_price_cents, "lowStockThreshold": current.low_stock_threshold,
            "active": current.active, "updatedAt": chrono::Utc::now().to_rfc3339(),
        });
        enqueue_outbox_tx(&mut tx, "products", "upsert", &l.product_id, &product_payload).await.map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    do_get_purchase(pool, id).await?.ok_or_else(|| "purchase vanished immediately after insert".to_string())
}

#[tauri::command]
pub async fn record_purchase(pool: State<'_, SqlitePool>, input: RecordPurchaseInput) -> Result<PurchaseWithLines, String> {
    do_record_purchase(pool.inner(), input).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::products::do_create_product;
    use crate::commands::suppliers::do_create_supplier;
    use crate::db::test_helpers::setup_test_db;

    fn line(product_id: &str, qty: f64, unit_cost_cents: i64) -> RecordPurchaseLine {
        RecordPurchaseLine { product_id: product_id.to_string(), name: "Test Product".to_string(), qty, unit_cost_cents }
    }

    #[tokio::test]
    async fn record_purchase_increments_stock_and_sets_cost_for_a_brand_new_product() {
        let pool = setup_test_db().await;
        let supplier = do_create_supplier(&pool, "Test Supplier".to_string(), None, None).await.unwrap();
        let product = do_create_product(
            &pool, "New Product".to_string(), "SKU-PUR-1".to_string(), "cat-1".to_string(), "pcs".to_string(),
            0, 200, 150, 5.0, 0.0, "user-1".to_string(),
        ).await.unwrap();

        do_record_purchase(&pool, RecordPurchaseInput {
            supplier_id: Some(supplier.id), supplier_name: Some("Test Supplier".to_string()),
            lines: vec![line(&product.id, 10.0, 300)], created_by: "user-1".to_string(),
        }).await.unwrap();

        let after = crate::commands::products::do_get_product(&pool, product.id).await.unwrap().unwrap();
        assert_eq!(after.stock_qty, 10.0);
        assert_eq!(after.cost_price_cents, 300, "brand-new stock: cost is just the purchase's own cost, no averaging");
    }

    #[tokio::test]
    async fn record_purchase_computes_a_true_weighted_average_for_existing_stock() {
        let pool = setup_test_db().await;
        let product = do_create_product(
            &pool, "Existing Product".to_string(), "SKU-PUR-2".to_string(), "cat-1".to_string(), "pcs".to_string(),
            200, 400, 300, 5.0, 10.0, "user-1".to_string(),
        ).await.unwrap();

        do_record_purchase(&pool, RecordPurchaseInput {
            supplier_id: None, supplier_name: None,
            lines: vec![line(&product.id, 10.0, 400)], created_by: "user-1".to_string(),
        }).await.unwrap();

        // (10 opening * 200 cost + 10 new * 400 cost) / 20 total = 300
        let after = crate::commands::products::do_get_product(&pool, product.id).await.unwrap().unwrap();
        assert_eq!(after.stock_qty, 20.0);
        assert_eq!(after.cost_price_cents, 300);
    }

    #[tokio::test]
    async fn record_purchase_rejects_an_unknown_product() {
        let pool = setup_test_db().await;
        let result = do_record_purchase(&pool, RecordPurchaseInput {
            supplier_id: None, supplier_name: None,
            lines: vec![line(&uuid::Uuid::new_v4().to_string(), 1.0, 100)], created_by: "user-1".to_string(),
        }).await;
        assert!(result.is_err());
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM purchases").fetch_one(&pool).await.unwrap();
        assert_eq!(count, 0, "rejected before writing");
    }

    #[tokio::test]
    async fn record_purchase_enqueues_outbox_entries_in_dependency_order_for_one_line() {
        let pool = setup_test_db().await;
        let product = do_create_product(
            &pool, "Order Test".to_string(), "SKU-PUR-3".to_string(), "cat-1".to_string(), "pcs".to_string(),
            100, 200, 150, 5.0, 0.0, "user-1".to_string(),
        ).await.unwrap();

        do_record_purchase(&pool, RecordPurchaseInput {
            supplier_id: None, supplier_name: None,
            lines: vec![line(&product.id, 5.0, 120)], created_by: "user-1".to_string(),
        }).await.unwrap();

        // create_product's own upsert (1), then this purchase's 4:
        // purchases/upsert, stock_movements/upsert, products/stock_delta, products/upsert.
        let ops: Vec<(String, String)> = sqlx::query_as("SELECT table_name, op FROM outbox ORDER BY id").fetch_all(&pool).await.unwrap();
        assert_eq!(
            &ops[1..],
            &[
                ("purchases".to_string(), "upsert".to_string()),
                ("stock_movements".to_string(), "upsert".to_string()),
                ("products".to_string(), "stock_delta".to_string()),
                ("products".to_string(), "upsert".to_string()),
            ],
        );
    }
}
```

- [ ] **Step 3: Run the tests**

```
cd src-tauri
cargo test commands::purchases::tests -- --nocapture
```
Expected: 4 passed.

- [ ] **Step 4: Register the module and commands**

`src-tauri/src/commands/mod.rs` — add `pub mod purchases;` (alphabetically, after `products`, before `sales`).

`src-tauri/src/lib.rs` — add after `commands::suppliers::deactivate_supplier,`:
```rust
commands::purchases::list_purchases,
commands::purchases::get_purchase,
commands::purchases::record_purchase,
```

- [ ] **Step 5: Run the full suite to check for regressions**

```
cd src-tauri
cargo test --lib
```
Expected: no regressions.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/purchases.rs src-tauri/src/models.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): do_record_purchase -- stock increment + weighted-average cost"
```

---

## Task 5: Sync — suppliers and purchases push/pull

**Files:**
- Modify: `src-tauri/src/commands/sync.rs`

**Interfaces:**
- Produces: `push_supplier_upsert`, `pull_suppliers`, `push_purchase_upsert`, `pull_purchases` — registered into `do_drain_and_push`/`do_pull_and_apply`.

- [ ] **Step 1: Add `push_supplier_upsert`**

Add after `push_customer_upsert` in `src-tauri/src/commands/sync.rs`:

```rust
async fn push_supplier_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "suppliers payload missing name".to_string())?;
    let phone = payload["phone"].as_str();
    let address = payload["address"].as_str();
    let active = payload["active"].as_bool().ok_or_else(|| "suppliers payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "suppliers payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO suppliers (id, name, phone, address, active, updated_at) VALUES ($1::uuid, $2, $3, $4, $5, $6::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, phone = excluded.phone,
           address = excluded.address, active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id).bind(name).bind(phone).bind(address).bind(active).bind(updated_at)
    .execute(remote).await.map_err(|e| e.to_string())?;
    Ok(())
}
```

- [ ] **Step 2: Add `push_purchase_upsert`**

Add after `push_supplier_upsert`. Mirrors `push_sale_upsert`'s transactional multi-row shape exactly — `purchase_lines` are never independently synced; they travel nested inside this same payload's `"lines"` array (Task 4's `do_record_purchase` already writes this array, generating each line's id up front and reusing it for both the local `purchase_lines` INSERT and this payload — exactly mirroring `do_commit_sale`/`push_sale_upsert`'s `lines_json` pattern):

```rust
async fn push_purchase_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let supplier_id = payload["supplierId"].as_str();
    let supplier_name = payload["supplierName"].as_str();
    let total_cents = payload["totalCents"].as_i64().ok_or_else(|| "purchases payload missing totalCents".to_string())?;
    let date = payload["date"].as_str().ok_or_else(|| "purchases payload missing date".to_string())?;
    let created_by = payload["createdBy"].as_str().ok_or_else(|| "purchases payload missing createdBy".to_string())?;
    let lines = payload["lines"].as_array().ok_or_else(|| "purchases payload missing lines".to_string())?;

    let mut tx = remote.begin().await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO purchases (id, supplier_id, supplier_name, total_cents, date, created_by)
         VALUES ($1::uuid, $2::uuid, $3, $4, $5::timestamptz, $6::uuid)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(entity_id).bind(supplier_id).bind(supplier_name).bind(total_cents as i32).bind(date).bind(created_by)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    for l in lines {
        let line_id = l["id"].as_str().ok_or_else(|| "purchase line missing id".to_string())?;
        let product_id = l["productId"].as_str().ok_or_else(|| "purchase line missing productId".to_string())?;
        let name = l["name"].as_str().ok_or_else(|| "purchase line missing name".to_string())?;
        let qty = l["qty"].as_f64().ok_or_else(|| "purchase line missing qty".to_string())?;
        let unit_cost_cents = l["unitCostCents"].as_i64().ok_or_else(|| "purchase line missing unitCostCents".to_string())?;

        sqlx::query(
            "INSERT INTO purchase_lines (id, purchase_id, product_id, name, qty, unit_cost_cents)
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(line_id).bind(entity_id).bind(product_id).bind(name).bind(qty).bind(unit_cost_cents as i32)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}
```

- [ ] **Step 3: Add `pull_suppliers` and `pull_purchases`**

`pull_suppliers` mirrors `pull_customers`'s exact shape (last-write-wins by `updated_at`, self-healing on malformed timestamps) minus the `balance_cents` field. `pull_purchases` mirrors `pull_sales`'s exact shape (append-only insert-if-absent, transactional per-purchase local write wrapping the purchase row + its lines — mirroring the Dashboard phase's final-review fix to `pull_sales`'s sibling `pull_summaries`, so this doesn't ship with the same missing-transaction gap that had to be fixed after the fact there). Add two new cursor constants (`SUPPLIERS_CURSOR_KEY`, `PURCHASES_CURSOR_KEY`) alongside the existing ones.

- [ ] **Step 4: Wire the new dispatch entries**

In `do_drain_and_push`'s match statement, add:
```rust
("suppliers", "upsert") => push_supplier_upsert(remote, &entry.entity_id, &payload).await,
("purchases", "upsert") => push_purchase_upsert(remote, &entry.entity_id, &payload).await,
```

In `do_pull_and_apply`, add:
```rust
total_applied += pull_suppliers(local, remote).await?;
total_applied += pull_purchases(local, remote).await?;
```

- [ ] **Step 5: Run existing sync tests to check nothing regressed**

```
cd src-tauri
cargo test commands::sync -- --nocapture --test-threads=1
```

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/commands/sync.rs src-tauri/src/commands/purchases.rs
git commit -m "feat(desktop): sync suppliers and purchases (push/pull)"
```

---

## Task 6: Idempotency-free regression tests — round trip for suppliers and purchases

**Files:**
- Modify: `src-tauri/src/commands/sync.rs` (append to `#[cfg(test)] mod sync_tests`)

Purchases/suppliers have no balance/summary-style delta to test for idempotency (unlike sales) — the risk here is purely the transactional multi-row push/pull correctness, written from the start this time (per design spec §9, avoiding the pattern where the Sales/POS phase's `pull_sales` test gap wasn't caught until Task 6 found a real `::uuid`-cast bug after the fact).

- [ ] **Step 1: Write the tests**

Add three tests to `sync_tests`: `commit_purchase_end_to_end_drain_actually_updates_remote_stock_and_cost` (records a purchase locally, drains, asserts remote `products.stock_qty`/`cost_price_cents` reflect it), `two_devices_recording_purchases_for_the_same_product_both_land` (two devices each record a purchase for the same product, push in reverse order, assert final remote `stock_qty` reflects both — the `stock_delta` component is commutative and proven elsewhere, this test's real point is proving the LAST-pushed device's cost-overwrite is what remains, matching the accepted race documented in the design spec, not silently averaging twice), `pull_and_apply_brings_a_remote_only_purchase_and_supplier_into_local_sqlite` (device B never pushes, pure pull, asserts the purchase + its lines + the supplier all land locally).

Use the exact same helper patterns already established in `sync_tests` (`setup_test_db`, `test_remote_pool`, `insert_test_user`, `categories_test_lock`, `cleanup_products`, `cleanup_customers` as templates — add `cleanup_suppliers`/`cleanup_purchases` following the exact same shape).

- [ ] **Step 2: Run the new tests**

```
cd src-tauri
cargo test commands::sync::sync_tests -- --nocapture --test-threads=1
```

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/commands/sync.rs
git commit -m "test(desktop): end-to-end + two-device + pull regression tests for suppliers/purchases"
```

---

## Task 7: TS repos — `suppliers.ts`, `purchases.ts`

**Files:**
- Create: `src/data/repositories-tauri/suppliers.ts`
- Create: `src/data/repositories-tauri/purchases.ts`
- Modify: `vite.config.ts`

**Interfaces:**
- Produces: `suppliersRepo` matching the real repo's interface (`listPage`, `searchByName`, `save`, `deactivate`); `purchasesRepo` matching the real repo's interface (`record`, `listPage`).

- [ ] **Step 1: `src/data/repositories-tauri/suppliers.ts`**

Mirrors `customers.ts`'s pattern minus balance concerns. Before writing, read `src/data/schemas.ts`'s `supplierSchema`/`SupplierDoc` to confirm field names.

```ts
import { invoke } from "@tauri-apps/api/core";
import { supplierSchema, type SupplierDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

interface SupplierRustRow {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  active: boolean;
  updatedAt: string;
}

function toDoc(row: SupplierRustRow): WithId<SupplierDoc> {
  return {
    id: row.id,
    name: row.name,
    nameLower: row.name.toLowerCase(),
    phone: row.phone ?? undefined,
    address: row.address ?? undefined,
    active: row.active,
  };
}

export const suppliersRepo = {
  async listPage(after?: Cursor, pageSize = 25): Promise<Page<SupplierDoc>> {
    const [rows, cursor] = await invoke<[SupplierRustRow[], unknown]>("list_suppliers", { after, pageSize });
    return { rows: rows.map(toDoc), cursor };
  },
  async searchByName(prefix: string, max = 10): Promise<WithId<SupplierDoc>[]> {
    const rows = await invoke<SupplierRustRow[]>("search_suppliers_by_name", { prefix, max });
    return rows.map(toDoc);
  },
  async save(id: string | null, data: SupplierDoc): Promise<string> {
    const clean = supplierSchema.parse({ ...data, nameLower: data.name.toLowerCase() });
    if (id) {
      const row = await invoke<SupplierRustRow>("update_supplier", {
        id, name: clean.name, phone: clean.phone, address: clean.address, active: clean.active,
      });
      return row.id;
    }
    const row = await invoke<SupplierRustRow>("create_supplier", { name: clean.name, phone: clean.phone, address: clean.address });
    return row.id;
  },
  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_supplier", { id });
  },
};
```

- [ ] **Step 2: `src/data/repositories-tauri/purchases.ts`**

Before writing, read `src/data/schemas.ts`'s `purchaseSchema`/`PurchaseDoc` (post-Task-1's `supplierName` addition) and `src/data/repositories/purchases.ts`'s `PurchaseLineInput`/`PurchaseFilters` types.

```ts
import { invoke } from "@tauri-apps/api/core";
import type { PurchaseDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";
import type { PurchaseLineInput, PurchaseFilters } from "@/data/repositories/purchases";

interface PurchaseRustRow {
  id: string;
  supplierId: string | null;
  supplierName: string | null;
  totalCents: number;
  date: string;
  createdBy: string;
  lines: { productId: string; name: string; qty: number; unitCostCents: number }[];
}

function toDoc(row: PurchaseRustRow): WithId<PurchaseDoc> {
  return {
    id: row.id,
    supplierId: row.supplierId ?? undefined,
    supplierName: row.supplierName ?? undefined,
    lines: row.lines,
    totalCents: row.totalCents,
    date: row.date,
    createdBy: row.createdBy,
  };
}

export const purchasesRepo = {
  async record(input: { supplierId?: string; supplierName?: string; lines: PurchaseLineInput[]; by: string }): Promise<string> {
    const row = await invoke<PurchaseRustRow>("record_purchase", {
      input: {
        supplierId: input.supplierId ?? null,
        supplierName: input.supplierName ?? null,
        lines: input.lines.map((l) => ({ productId: l.productId, name: l.name, qty: l.qty, unitCostCents: l.unitCostCents })),
        createdBy: input.by,
      },
    });
    return row.id;
  },
  async listPage(filters: PurchaseFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<PurchaseDoc>> {
    const [rows, cursor] = await invoke<[PurchaseRustRow[], unknown]>("list_purchases", {
      filters: { supplierId: filters.supplierId, dateFrom: filters.dateFrom, dateTo: filters.dateTo },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },
};
```

- [ ] **Step 3: Add the two Vite aliases**

`vite.config.ts` — inside the `isTauriTarget ? [...] : []` array, add after the existing `@/data/repositories/summaries` entry:

```ts
{
  find: "@/data/repositories/suppliers",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/suppliers.ts"),
},
{
  find: "@/data/repositories/purchases",
  replacement: path.resolve(__dirname, "src/data/repositories-tauri/purchases.ts"),
},
```

- [ ] **Step 4: Verify**

```
npx tsc -b --noEmit
npm test
```

- [ ] **Step 5: Commit**

```bash
git add src/data/repositories-tauri/suppliers.ts src/data/repositories-tauri/purchases.ts vite.config.ts
git commit -m "feat(desktop): Tauri-backed suppliersRepo, purchasesRepo"
```

---

## Task 8: Router wiring, frontend tests, manual verify

**Files:**
- Modify: `src/app-tauri/TauriLayout.tsx`
- Modify: `src/app-tauri/TauriApp.tsx`
- Modify: `src/app-tauri/TauriApp.test.tsx`

**Interfaces:**
- Consumes: `suppliersRepo`/`purchasesRepo` (Task 7), `SuppliersPage`/`PurchasesPage` (real, unmodified).

- [ ] **Step 1: Add the two routes and nav buttons**

`src/app-tauri/TauriLayout.tsx` — extend `TAURI_ROUTES` with `{ path: "/suppliers", label: "Suppliers" }` and `{ path: "/purchases", label: "Purchases" }`.

`src/app-tauri/TauriApp.tsx` — import `SuppliersPage`/`PurchasesPage`, add the two routes to `tauriRoutes`'s `children`.

- [ ] **Step 2: Extend `TauriApp.test.tsx`**

Add `vi.mock` entries for `@/data/repositories/suppliers` and `@/data/repositories/purchases` matching the existing pattern. Add one new navigation test asserting both pages render (`SuppliersPage`'s `<h1>Suppliers</h1>`, `PurchasesPage`'s `<h1>Purchases</h1>`), mocking `list_suppliers` and `list_purchases` to return empty-state responses.

- [ ] **Step 3: Run the frontend suite**

```
npx vitest run src/app-tauri
npx tsc -b --noEmit
npm test
```

- [ ] **Step 4: Full verification sweep**

```
npx tsc -b --noEmit
npm test
cd src-tauri && cargo test --lib
cd .. && npm run desktop:dev
```
Manually confirm the Suppliers and Purchases nav buttons appear and the app boots cleanly. Be honest in the report about what could and couldn't be click-through verified (no GUI-automation tool available), matching this project's established discipline.

- [ ] **Step 5: Commit**

```bash
git add src/app-tauri/TauriLayout.tsx src/app-tauri/TauriApp.tsx src/app-tauri/TauriApp.test.tsx
git commit -m "feat(desktop): wire Suppliers and Purchases into the Tauri router"
```

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review (most capable model) before considering this plan complete. Specifically re-verify, across task boundaries:
- Task 4's `do_record_purchase` and Task 5's `push_purchase_upsert` agree on the exact `lines[]` payload shape (this plan's Task 5 called out that Task 4 needed revisiting mid-plan to add nested lines — confirm that revision actually landed correctly, not just described).
- `pull_purchases` genuinely wraps its multi-table local write in a transaction, unlike the Dashboard phase's `pull_sales`-adjacent `pull_summaries`, which shipped without one and had to be fixed in a final-review pass — this plan explicitly calls for avoiding that repeat; confirm it actually was avoided.
- The weighted-average-cost race documented in design spec §5 is exactly what got implemented — no accidental "improvement" to server-side recomputation crept in anywhere.
- Task 1's Firebase-side fix didn't regress the real (non-Tauri) purchase-recording flow — its own test suite passes, and no Tauri-specific assumption leaked into the shared files.
