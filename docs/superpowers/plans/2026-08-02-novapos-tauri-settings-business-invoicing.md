# NovaPOS Tauri Desktop — Settings: Business + Invoicing Phase Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port the Business and Invoicing tabs of Settings to the Tauri desktop app, reusing `src/features/settings/{SettingsPage,BusinessTab,InvoicingTab}.tsx` unmodified, and wire `/settings` into the Tauri router.

**Architecture:** The first "singleton settings" data model in this project — two dedicated tables (`business_settings`, `invoicing_settings`), each holding exactly one row at a hardcoded id. Plain full-row upsert sync (no deltas). A real `settingsRepo` in the Tauri TS repo layer with an *actively used* `listeners`/`refreshListeners`-after-save pub-sub shim (unlike `users.ts`'s currently-dormant one), since `BusinessTab.tsx`/`InvoicingTab.tsx` rely on their subscription re-firing after a successful save rather than updating their own local form state.

**Tech Stack:** Rust (sqlx, Tauri commands), SQLite + Postgres (dual-migration sync pattern), React + react-router-dom + react-hook-form (unchanged, reused), Vitest.

## Global Constraints

- The SQL `id` column on both new tables is an internal-only implementation detail (always the literal `'business'`/`'invoicing'`) — it must NEVER appear on the Rust model structs returned to the frontend or in the TS types. Neither `businessSettingsSchema` nor `invoicingSettingsSchema` (`src/data/schemas.ts`) has an `id` field — this is the one entity type in this project not wrapped in `WithId<T>`.
- `save_business_settings`/`save_invoicing_settings` are always unconditional full-row UPSERTs at the fixed id — no id-branching between create and update, unlike every other `save`-style command in this codebase. A second save must overwrite every field (not a partial merge), matching `saveBusiness(data)`/`saveInvoicing(data)`'s real-repo shape.
- Two independent outbox op pairs — `("business_settings", "upsert")` and `("invoicing_settings", "upsert")` — never combined into one, matching the real app's two independent Firestore docs and two independent save buttons.
- No changes to `sales.rs`, `PosPage.tsx`, `UsersTab.tsx`, `UserFormDialog.tsx`, or `usersRepo`'s `save`/`get`/`createWithAuth` — confirmed during design that `PosPage.tsx` already sources `taxRatePct`/`prefix`/business info entirely client-side from `settingsRepo`, so no backend changes to sales are needed; Users-admin write paths are a separate future phase.
- `SettingsPage.tsx`, `BusinessTab.tsx`, `InvoicingTab.tsx`, `UsersTab.tsx`, `UserFormDialog.tsx` are real, unmodified, shared feature code — do not edit any of them.
- Every multi-statement local write goes through one `sqlx::Transaction` (table write + outbox insert together), matching every prior phase.
- Cleanup helpers in sync tests must run both before AND after each test (matching the established `cleanup_suppliers`/`cleanup_categories` convention), since `business_settings`/`invoicing_settings` are singletons — a single leftover row from a crashed prior run would otherwise silently poison every subsequent `do_pull_and_apply()`-based test's `applied` count assertion (an already-accepted, pre-existing fragility class in this test suite, not something this plan introduces or needs to architecturally fix).

---

### Task 1: Migrations — `business_settings`, `invoicing_settings`

**Files:**
- Create: `src-tauri/migrations/postgres/0010_settings.sql`
- Create: `src-tauri/migrations/sqlite/0013_settings.sql`
- Modify: `src-tauri/src/db.rs`

**Interfaces:**
- Produces: Postgres + SQLite tables `business_settings(id, name, address, phone, logo_data_url, footer_note, updated_at)` and `invoicing_settings(id, template, prefix, tax_enabled, tax_rate_pct, currency, updated_at)`.

- [ ] **Step 1: Create the Postgres migration**

```sql
-- src-tauri/migrations/postgres/0010_settings.sql
CREATE TABLE business_settings (
  id text PRIMARY KEY,
  name text NOT NULL,
  address text,
  phone text,
  logo_data_url text,
  footer_note text,
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE invoicing_settings (
  id text PRIMARY KEY,
  template text NOT NULL CHECK (template IN ('classic', 'modern')),
  prefix text NOT NULL,
  tax_enabled boolean NOT NULL DEFAULT false,
  tax_rate_pct double precision NOT NULL DEFAULT 0,
  currency text NOT NULL DEFAULT 'LKR',
  updated_at timestamptz NOT NULL DEFAULT now()
);
```

- [ ] **Step 2: Create the SQLite migration**

```sql
-- src-tauri/migrations/sqlite/0013_settings.sql
CREATE TABLE business_settings (
  id text PRIMARY KEY,
  name text NOT NULL,
  address text,
  phone text,
  logo_data_url text,
  footer_note text,
  updated_at text NOT NULL
);

CREATE TABLE invoicing_settings (
  id text PRIMARY KEY,
  template text NOT NULL,
  prefix text NOT NULL,
  tax_enabled integer NOT NULL DEFAULT 0,
  tax_rate_pct real NOT NULL DEFAULT 0,
  currency text NOT NULL DEFAULT 'LKR',
  updated_at text NOT NULL
);
```

(No CHECK constraint on SQLite's `template` column, matching this project's established convention of enforcing constraints only where Postgres already does, e.g. `users.role` — SQLite stays permissive.)

- [ ] **Step 3: Update the four table-list regression tests in `db.rs`**

Add `"business_settings"` (sorts first, before `"categories"`) and `"invoicing_settings"` (sorts between `"devices"` and `"ledger"`) to all four vectors:

`migrations_create_the_expected_tables` and `local_migrations_include_customers_payments_and_ledger` (both SQLite):
```rust
vec![
    "business_settings", "categories", "customers", "devices", "invoicing_settings",
    "ledger", "outbox", "payments", "products", "purchase_lines", "purchases",
    "sale_lines", "sales", "stock_movements", "summaries", "summary_by_cashier",
    "summary_by_product", "suppliers", "sync_state", "users",
]
```

`remote_pool_migrates_the_expected_tables` and `remote_migrations_include_customers_payments_and_ledger` (both Postgres):
```rust
vec![
    "business_settings", "categories", "customers", "devices", "invoicing_settings",
    "ledger", "payments", "products", "purchase_lines", "purchases", "sale_lines",
    "sales", "stock_movements", "summaries", "summary_by_cashier", "summary_by_product",
    "suppliers", "users",
]
```

- [ ] **Step 4: Run the tests**

```bash
cd src-tauri
cargo test db::tests -- --nocapture --test-threads=1
```

Expected: all pass, including the four updated table-list tests.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/migrations/postgres/0010_settings.sql src-tauri/migrations/sqlite/0013_settings.sql src-tauri/src/db.rs
git commit -m "feat(desktop): add business_settings, invoicing_settings tables"
```

---

### Task 2: `save_business_settings`/`get_business_settings`, `save_invoicing_settings`/`get_invoicing_settings`

**Files:**
- Modify: `src-tauri/src/models.rs`
- Create: `src-tauri/src/commands/settings.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: the `business_settings`/`invoicing_settings` tables from Task 1.
- Produces: `#[tauri::command] get_business_settings(pool) -> Result<Option<BusinessSettings>, String>`, `#[tauri::command] save_business_settings(pool, name, address, phone, logo_data_url, footer_note) -> Result<BusinessSettings, String>`, `#[tauri::command] get_invoicing_settings(pool) -> Result<Option<InvoicingSettings>, String>`, `#[tauri::command] save_invoicing_settings(pool, template, prefix, tax_enabled, tax_rate_pct, currency) -> Result<InvoicingSettings, String>`. `BusinessSettings { name: String, address: Option<String>, phone: Option<String>, logo_data_url: Option<String>, footer_note: Option<String> }` and `InvoicingSettings { template: String, prefix: String, tax_enabled: bool, tax_rate_pct: f64, currency: String }` (both `#[serde(rename_all = "camelCase")]`, neither has an `id` field — see Global Constraints).

- [ ] **Step 1: Add the model structs**

Append to the end of `src-tauri/src/models.rs` (after `User`):

```rust
#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BusinessSettings {
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub logo_data_url: Option<String>,
    pub footer_note: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InvoicingSettings {
    pub template: String,
    pub prefix: String,
    pub tax_enabled: bool,
    pub tax_rate_pct: f64,
    pub currency: String,
}
```

- [ ] **Step 2: Create `src-tauri/src/commands/settings.rs`**

```rust
use crate::commands::sync::enqueue_outbox_tx;
use crate::models::{BusinessSettings, InvoicingSettings};
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;

const BUSINESS_SETTINGS_ID: &str = "business";
const INVOICING_SETTINGS_ID: &str = "invoicing";

pub(crate) async fn do_get_business_settings(pool: &SqlitePool) -> Result<Option<BusinessSettings>, String> {
    sqlx::query_as(
        "SELECT name, address, phone, logo_data_url, footer_note FROM business_settings WHERE id = ?",
    )
    .bind(BUSINESS_SETTINGS_ID)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_save_business_settings(
    pool: &SqlitePool,
    name: String,
    address: Option<String>,
    phone: Option<String>,
    logo_data_url: Option<String>,
    footer_note: Option<String>,
) -> Result<BusinessSettings, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO business_settings (id, name, address, phone, logo_data_url, footer_note, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, address = excluded.address,
           phone = excluded.phone, logo_data_url = excluded.logo_data_url,
           footer_note = excluded.footer_note, updated_at = excluded.updated_at",
    )
    .bind(BUSINESS_SETTINGS_ID)
    .bind(&name)
    .bind(&address)
    .bind(&phone)
    .bind(&logo_data_url)
    .bind(&footer_note)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "name": name, "address": address, "phone": phone,
        "logoDataUrl": logo_data_url, "footerNote": footer_note, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "business_settings", "upsert", BUSINESS_SETTINGS_ID, &payload)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_business_settings(pool)
        .await?
        .ok_or_else(|| "business settings vanished immediately after save".to_string())
}

pub(crate) async fn do_get_invoicing_settings(pool: &SqlitePool) -> Result<Option<InvoicingSettings>, String> {
    sqlx::query_as(
        "SELECT template, prefix, tax_enabled, tax_rate_pct, currency FROM invoicing_settings WHERE id = ?",
    )
    .bind(INVOICING_SETTINGS_ID)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_save_invoicing_settings(
    pool: &SqlitePool,
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
) -> Result<InvoicingSettings, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO invoicing_settings (id, template, prefix, tax_enabled, tax_rate_pct, currency, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
           tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
           currency = excluded.currency, updated_at = excluded.updated_at",
    )
    .bind(INVOICING_SETTINGS_ID)
    .bind(&template)
    .bind(&prefix)
    .bind(tax_enabled)
    .bind(tax_rate_pct)
    .bind(&currency)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "template": template, "prefix": prefix, "taxEnabled": tax_enabled,
        "taxRatePct": tax_rate_pct, "currency": currency, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "invoicing_settings", "upsert", INVOICING_SETTINGS_ID, &payload)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_invoicing_settings(pool)
        .await?
        .ok_or_else(|| "invoicing settings vanished immediately after save".to_string())
}

#[tauri::command]
pub async fn get_business_settings(pool: State<'_, SqlitePool>) -> Result<Option<BusinessSettings>, String> {
    do_get_business_settings(pool.inner()).await
}

#[tauri::command]
pub async fn save_business_settings(
    pool: State<'_, SqlitePool>,
    name: String,
    address: Option<String>,
    phone: Option<String>,
    logo_data_url: Option<String>,
    footer_note: Option<String>,
) -> Result<BusinessSettings, String> {
    do_save_business_settings(pool.inner(), name, address, phone, logo_data_url, footer_note).await
}

#[tauri::command]
pub async fn get_invoicing_settings(pool: State<'_, SqlitePool>) -> Result<Option<InvoicingSettings>, String> {
    do_get_invoicing_settings(pool.inner()).await
}

#[tauri::command]
pub async fn save_invoicing_settings(
    pool: State<'_, SqlitePool>,
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
) -> Result<InvoicingSettings, String> {
    do_save_invoicing_settings(pool.inner(), template, prefix, tax_enabled, tax_rate_pct, currency).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    #[tokio::test]
    async fn get_business_settings_returns_none_when_never_saved() {
        let pool = setup_test_db().await;
        let result = do_get_business_settings(&pool).await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn save_business_settings_round_trips_and_a_second_save_overwrites_in_place() {
        let pool = setup_test_db().await;

        let saved = do_save_business_settings(
            &pool,
            "My Shop".to_string(),
            Some("123 Main St".to_string()),
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(saved.name, "My Shop");
        assert_eq!(saved.address, Some("123 Main St".to_string()));

        let fetched = do_get_business_settings(&pool).await.unwrap().unwrap();
        assert_eq!(fetched.name, "My Shop");

        let resaved = do_save_business_settings(
            &pool,
            "Renamed Shop".to_string(),
            None,
            Some("077".to_string()),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(resaved.name, "Renamed Shop");
        assert_eq!(resaved.phone, Some("077".to_string()));
        assert_eq!(resaved.address, None, "a full save replaces every field, not a partial merge");

        let (row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM business_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row_count, 1, "a second save must overwrite the singleton row, not insert a second one");
    }

    #[tokio::test]
    async fn get_invoicing_settings_returns_none_when_never_saved() {
        let pool = setup_test_db().await;
        let result = do_get_invoicing_settings(&pool).await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn save_invoicing_settings_round_trips_and_a_second_save_overwrites_in_place() {
        let pool = setup_test_db().await;

        let saved = do_save_invoicing_settings(&pool, "classic".to_string(), "INV".to_string(), false, 0.0, "LKR".to_string())
            .await
            .unwrap();
        assert_eq!(saved.prefix, "INV");
        assert!(!saved.tax_enabled);

        let resaved = do_save_invoicing_settings(&pool, "modern".to_string(), "SHOP".to_string(), true, 15.5, "LKR".to_string())
            .await
            .unwrap();
        assert_eq!(resaved.template, "modern");
        assert_eq!(resaved.prefix, "SHOP");
        assert!(resaved.tax_enabled);
        assert_eq!(resaved.tax_rate_pct, 15.5);

        let (row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM invoicing_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row_count, 1);
    }
}
```

- [ ] **Step 3: Register the module**

In `src-tauri/src/commands/mod.rs`, add `pub mod settings;` alphabetically between `sales` and `suppliers`:

```rust
pub mod categories;
pub mod customers;
pub mod devices;
pub mod products;
pub mod purchases;
pub mod sales;
pub mod settings;
pub mod suppliers;
pub mod sync;
pub mod users;
```

- [ ] **Step 4: Register the four commands in `lib.rs`**

In `src-tauri/src/lib.rs`'s `tauri::generate_handler![...]` list, add after `commands::users::list_users,` and before `commands::sync::drain_and_push,`:

```rust
            commands::users::list_users,
            commands::settings::get_business_settings,
            commands::settings::save_business_settings,
            commands::settings::get_invoicing_settings,
            commands::settings::save_invoicing_settings,
            commands::sync::drain_and_push,
            commands::sync::pull_and_apply,
```

- [ ] **Step 5: Run the tests**

```bash
cd src-tauri
cargo test commands::settings::tests -- --nocapture --test-threads=1
cargo build --lib
```

Expected: 4 passed. Build compiles clean.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/models.rs src-tauri/src/commands/settings.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): save/get business and invoicing settings commands"
```

---

### Task 3: Sync — business_settings and invoicing_settings push/pull

**Files:**
- Modify: `src-tauri/src/commands/sync.rs`

**Interfaces:**
- Consumes: `enqueue_outbox_tx` payload shapes written by `do_save_business_settings`/`do_save_invoicing_settings` (Task 2).
- Produces: `push_business_settings_upsert`, `pull_business_settings`, `push_invoicing_settings_upsert`, `pull_invoicing_settings` — registered into `do_drain_and_push`/`do_pull_and_apply`.

- [ ] **Step 1: Add the two cursor constants**

In `src-tauri/src/commands/sync.rs`, add to the existing block of cursor constants (currently ending with `USERS_CURSOR_KEY` at line 15):

```rust
const BUSINESS_SETTINGS_CURSOR_KEY: &str = "business_settings_last_pulled_at";
const INVOICING_SETTINGS_CURSOR_KEY: &str = "invoicing_settings_last_pulled_at";
```

- [ ] **Step 2: Add `push_business_settings_upsert` and `push_invoicing_settings_upsert`**

Add after `push_purchase_upsert` (before `pull_categories` or wherever the first `pull_*` function begins). The literal id (`'business'`/`'invoicing'`) is bound as plain text, unlike `push_supplier_upsert`'s `$1::uuid` — these ids are never real UUIDs:

```rust
async fn push_business_settings_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "business_settings payload missing name".to_string())?;
    let address = payload["address"].as_str();
    let phone = payload["phone"].as_str();
    let logo_data_url = payload["logoDataUrl"].as_str();
    let footer_note = payload["footerNote"].as_str();
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "business_settings payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO business_settings (id, name, address, phone, logo_data_url, footer_note, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, address = excluded.address,
           phone = excluded.phone, logo_data_url = excluded.logo_data_url,
           footer_note = excluded.footer_note, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(name)
    .bind(address)
    .bind(phone)
    .bind(logo_data_url)
    .bind(footer_note)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn push_invoicing_settings_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let template = payload["template"].as_str().ok_or_else(|| "invoicing_settings payload missing template".to_string())?;
    let prefix = payload["prefix"].as_str().ok_or_else(|| "invoicing_settings payload missing prefix".to_string())?;
    let tax_enabled = payload["taxEnabled"].as_bool().ok_or_else(|| "invoicing_settings payload missing taxEnabled".to_string())?;
    let tax_rate_pct = payload["taxRatePct"].as_f64().ok_or_else(|| "invoicing_settings payload missing taxRatePct".to_string())?;
    let currency = payload["currency"].as_str().ok_or_else(|| "invoicing_settings payload missing currency".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "invoicing_settings payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO invoicing_settings (id, template, prefix, tax_enabled, tax_rate_pct, currency, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7::timestamptz)
         ON CONFLICT (id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
           tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
           currency = excluded.currency, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(template)
    .bind(prefix)
    .bind(tax_enabled)
    .bind(tax_rate_pct)
    .bind(currency)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
```

- [ ] **Step 3: Add `pull_business_settings` and `pull_invoicing_settings`**

Add after `pull_users`. Mirrors `pull_suppliers`'s exact structure (cursor read with self-healing, per-row last-write-wins with self-healing on a malformed local timestamp, cursor advanced to the max `updated_at` seen), scoped to `WHERE id = '...'` since each table only ever has one conceptual row:

```rust
#[derive(Debug, sqlx::FromRow)]
struct BusinessSettingsPullRow {
    name: String,
    address: Option<String>,
    phone: Option<String>,
    logo_data_url: Option<String>,
    footer_note: Option<String>,
    updated_at: DateTime<Utc>,
}

async fn pull_business_settings(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(BUSINESS_SETTINGS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_business_settings: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<BusinessSettingsPullRow> = sqlx::query_as(
        "SELECT name, address, phone, logo_data_url, footer_note, updated_at
         FROM business_settings WHERE id = 'business' AND updated_at > $1 ORDER BY updated_at",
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

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM business_settings WHERE id = 'business'")
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_business_settings: local row has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal"
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO business_settings (id, name, address, phone, logo_data_url, footer_note, updated_at) VALUES ('business', ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, address = excluded.address,
               phone = excluded.phone, logo_data_url = excluded.logo_data_url,
               footer_note = excluded.footer_note, updated_at = excluded.updated_at",
        )
        .bind(&row.name)
        .bind(&row.address)
        .bind(&row.phone)
        .bind(&row.logo_data_url)
        .bind(&row.footer_note)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(BUSINESS_SETTINGS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[derive(Debug, sqlx::FromRow)]
struct InvoicingSettingsPullRow {
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
    updated_at: DateTime<Utc>,
}

async fn pull_invoicing_settings(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(INVOICING_SETTINGS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_invoicing_settings: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<InvoicingSettingsPullRow> = sqlx::query_as(
        "SELECT template, prefix, tax_enabled, tax_rate_pct, currency, updated_at
         FROM invoicing_settings WHERE id = 'invoicing' AND updated_at > $1 ORDER BY updated_at",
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

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM invoicing_settings WHERE id = 'invoicing'")
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_invoicing_settings: local row has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal"
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO invoicing_settings (id, template, prefix, tax_enabled, tax_rate_pct, currency, updated_at) VALUES ('invoicing', ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
               tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
               currency = excluded.currency, updated_at = excluded.updated_at",
        )
        .bind(&row.template)
        .bind(&row.prefix)
        .bind(row.tax_enabled)
        .bind(row.tax_rate_pct)
        .bind(&row.currency)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(INVOICING_SETTINGS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
```

- [ ] **Step 4: Wire the new dispatch entries**

In `do_drain_and_push`'s match statement, add before the `(table, op) =>` fallback arm:
```rust
            ("business_settings", "upsert") => push_business_settings_upsert(remote, &entry.entity_id, &payload).await,
            ("invoicing_settings", "upsert") => push_invoicing_settings_upsert(remote, &entry.entity_id, &payload).await,
```

In `do_pull_and_apply`, add after the `pull_users(local, remote).await?;` line:
```rust
    total_applied += pull_business_settings(local, remote).await?;
    total_applied += pull_invoicing_settings(local, remote).await?;
```

- [ ] **Step 5: Add the cleanup helpers and regression tests**

Add to `mod sync_tests`, after `cleanup_user`:

```rust
    async fn cleanup_business_settings(pool: &PgPool) {
        sqlx::query("DELETE FROM business_settings").execute(pool).await.unwrap();
    }

    async fn cleanup_invoicing_settings(pool: &PgPool) {
        sqlx::query("DELETE FROM invoicing_settings").execute(pool).await.unwrap();
    }
```

Add four tests, mirroring `drain_and_push_sends_a_pending_supplier_to_postgres_and_clears_the_outbox` and `pull_and_apply_brings_a_remote_only_supplier_into_local_sqlite`:

```rust
    #[tokio::test]
    async fn drain_and_push_sends_pending_business_settings_to_postgres_and_clears_the_outbox() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_business_settings(&remote).await;
        crate::commands::settings::do_save_business_settings(
            &local, "Acme Shop".to_string(), None, None, None, None,
        )
        .await
        .unwrap();

        let pushed = do_drain_and_push(&local, &remote).await.unwrap();

        assert_eq!(pushed, 1);
        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM business_settings WHERE name = 'Acme Shop'")
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1);

        cleanup_business_settings(&remote).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_business_settings_row_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_business_settings(&remote).await;

        sqlx::query("INSERT INTO business_settings (id, name, address) VALUES ('business', 'Remote Only Shop', '5 Remote Ave')")
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert!(applied >= 1);
        let (name,): (String,) = sqlx::query_as("SELECT name FROM business_settings WHERE id = 'business'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(name, "Remote Only Shop");

        cleanup_business_settings(&remote).await;
    }

    #[tokio::test]
    async fn drain_and_push_sends_pending_invoicing_settings_to_postgres_and_clears_the_outbox() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_invoicing_settings(&remote).await;
        crate::commands::settings::do_save_invoicing_settings(
            &local, "modern".to_string(), "SHOP".to_string(), true, 15.0, "LKR".to_string(),
        )
        .await
        .unwrap();

        let pushed = do_drain_and_push(&local, &remote).await.unwrap();

        assert_eq!(pushed, 1);
        let (prefix,): (String,) = sqlx::query_as("SELECT prefix FROM invoicing_settings WHERE id = 'invoicing'")
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(prefix, "SHOP");

        cleanup_invoicing_settings(&remote).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_invoicing_settings_row_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_invoicing_settings(&remote).await;

        sqlx::query("INSERT INTO invoicing_settings (id, template, prefix, tax_enabled, tax_rate_pct, currency) VALUES ('invoicing', 'classic', 'REMOTE', true, 8.5, 'LKR')")
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert!(applied >= 1);
        let (prefix,): (String,) = sqlx::query_as("SELECT prefix FROM invoicing_settings WHERE id = 'invoicing'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(prefix, "REMOTE");

        cleanup_invoicing_settings(&remote).await;
    }
```

- [ ] **Step 6: Run the tests**

```bash
cd src-tauri
cargo test commands::sync::sync_tests -- --nocapture --test-threads=1
```

Expected: all pass, including the four new tests.

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/commands/sync.rs
git commit -m "feat(desktop): sync business and invoicing settings (push/pull)"
```

---

### Task 4: `settingsRepo` (Tauri TS repo)

**Files:**
- Modify: `src/data/repositories-tauri/settings.ts`
- Create: `src/data/repositories-tauri/settings.test.ts`

**Interfaces:**
- Consumes: `get_business_settings`, `save_business_settings`, `get_invoicing_settings`, `save_invoicing_settings` Tauri commands from Task 2.
- Produces: `settingsRepo.watchBusiness(cb): Unsubscribe`, `settingsRepo.saveBusiness(data): Promise<void>`, `settingsRepo.watchInvoicing(cb): Unsubscribe`, `settingsRepo.saveInvoicing(data): Promise<void>` — real implementations, replacing the always-default stub.

No `vite.config.ts` change needed — `@/data/repositories/settings` is already aliased to this file.

- [ ] **Step 1: Replace `src/data/repositories-tauri/settings.ts`**

Full new file contents. `refreshBusinessListeners`/`refreshInvoicingListeners` are genuinely called by `saveBusiness`/`saveInvoicing` in this same file — unlike `users.ts`'s currently-dormant `refreshListeners`, these have a real caller from the start, so no `@ts-expect-error`/unused-code workaround is needed here:

```typescript
import {
  businessSettingsSchema,
  invoicingSettingsSchema,
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type InvoicingSettings,
} from "@/data/schemas";
import type { Unsubscribe } from "@/data/repositories/helpers";
import { invoke } from "@tauri-apps/api/core";

// `invoke("get_business_settings"/"get_invoicing_settings")` is a one-shot
// fetch, not a live subscription like the Firestore version's `onSnapshot`.
// BusinessTab.tsx/InvoicingTab.tsx rely on their watch* callback re-firing
// with fresh data after a successful save (they don't update their own form
// state locally on submit) -- mirrors categories.ts's listeners/
// refreshListeners fix for the same gap, actively used here since
// saveBusiness/saveInvoicing genuinely exist in this file.
const businessListeners = new Set<(s: BusinessSettings) => void>();
const invoicingListeners = new Set<(s: InvoicingSettings) => void>();

function refreshBusinessListeners(): void {
  invoke<BusinessSettings | null>("get_business_settings")
    .then((row) => {
      const value = row ?? DEFAULT_BUSINESS;
      businessListeners.forEach((cb) => cb(value));
    })
    .catch((error: unknown) => {
      console.error("settingsRepo: refresh business settings after save failed", error);
    });
}

function refreshInvoicingListeners(): void {
  invoke<InvoicingSettings | null>("get_invoicing_settings")
    .then((row) => {
      const value = row ?? DEFAULT_INVOICING;
      invoicingListeners.forEach((cb) => cb(value));
    })
    .catch((error: unknown) => {
      console.error("settingsRepo: refresh invoicing settings after save failed", error);
    });
}

export const settingsRepo = {
  watchBusiness(cb: (s: BusinessSettings) => void): Unsubscribe {
    businessListeners.add(cb);
    invoke<BusinessSettings | null>("get_business_settings")
      .then((row) => cb(row ?? DEFAULT_BUSINESS))
      .catch((error: unknown) => {
        console.error("settingsRepo.watchBusiness: get_business_settings failed", error);
      });
    return () => {
      businessListeners.delete(cb);
    };
  },
  watchInvoicing(cb: (s: InvoicingSettings) => void): Unsubscribe {
    invoicingListeners.add(cb);
    invoke<InvoicingSettings | null>("get_invoicing_settings")
      .then((row) => cb(row ?? DEFAULT_INVOICING))
      .catch((error: unknown) => {
        console.error("settingsRepo.watchInvoicing: get_invoicing_settings failed", error);
      });
    return () => {
      invoicingListeners.delete(cb);
    };
  },
  async saveBusiness(data: BusinessSettings): Promise<void> {
    const clean = businessSettingsSchema.parse(data);
    await invoke<BusinessSettings>("save_business_settings", {
      name: clean.name,
      address: clean.address ?? null,
      phone: clean.phone ?? null,
      logoDataUrl: clean.logoDataUrl ?? null,
      footerNote: clean.footerNote ?? null,
    });
    refreshBusinessListeners();
  },
  async saveInvoicing(data: InvoicingSettings): Promise<void> {
    const clean = invoicingSettingsSchema.parse(data);
    await invoke<InvoicingSettings>("save_invoicing_settings", {
      template: clean.template,
      prefix: clean.prefix,
      taxEnabled: clean.taxEnabled,
      taxRatePct: clean.taxRatePct,
      currency: clean.currency,
    });
    refreshInvoicingListeners();
  },
};
```

- [ ] **Step 2: Create `src/data/repositories-tauri/settings.test.ts`**

```typescript
import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { settingsRepo } from "./settings";
import { DEFAULT_BUSINESS, DEFAULT_INVOICING } from "@/data/schemas";

describe("settingsRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchBusiness calls get_business_settings and invokes the callback with the saved row", async () => {
    invokeMock.mockResolvedValue({ name: "My Shop", address: "123 Main St", phone: null, logoDataUrl: null, footerNote: null });
    const cb = vi.fn();

    settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("get_business_settings");
    expect(cb).toHaveBeenCalledWith({ name: "My Shop", address: "123 Main St", phone: null, logoDataUrl: null, footerNote: null });
  });

  it("watchBusiness falls back to DEFAULT_BUSINESS when nothing has been saved yet", async () => {
    invokeMock.mockResolvedValue(null);
    const cb = vi.fn();

    settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledWith(DEFAULT_BUSINESS);
  });

  it("saveBusiness calls save_business_settings and re-broadcasts fresh data to a registered watchBusiness callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_business_settings") {
        return Promise.resolve({ name: "My Shop", address: null, phone: null, logoDataUrl: null, footerNote: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_business_settings" || cmd === "get_business_settings") {
        return Promise.resolve({ name: "Renamed Shop", address: null, phone: null, logoDataUrl: null, footerNote: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    await settingsRepo.saveBusiness({ name: "Renamed Shop" });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith({ name: "Renamed Shop", address: null, phone: null, logoDataUrl: null, footerNote: null });
    unsubscribe();
  });

  it("watchInvoicing calls get_invoicing_settings and invokes the callback with the saved row", async () => {
    invokeMock.mockResolvedValue({ template: "classic", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
    const cb = vi.fn();

    settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("get_invoicing_settings");
    expect(cb).toHaveBeenCalledWith({ template: "classic", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
  });

  it("watchInvoicing falls back to DEFAULT_INVOICING when nothing has been saved yet", async () => {
    invokeMock.mockResolvedValue(null);
    const cb = vi.fn();

    settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledWith(DEFAULT_INVOICING);
  });

  it("saveInvoicing calls save_invoicing_settings and re-broadcasts fresh data to a registered watchInvoicing callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_invoicing_settings") {
        return Promise.resolve({ template: "classic", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_invoicing_settings" || cmd === "get_invoicing_settings") {
        return Promise.resolve({ template: "modern", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    await settingsRepo.saveInvoicing({ template: "modern", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith({ template: "modern", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
    unsubscribe();
  });
});
```

- [ ] **Step 3: Run the tests**

```bash
npx vitest run src/data/repositories-tauri/settings.test.ts
npx tsc -b --noEmit
```

Expected: 6 passed. `tsc` clean.

- [ ] **Step 4: Commit**

```bash
git add src/data/repositories-tauri/settings.ts src/data/repositories-tauri/settings.test.ts
git commit -m "feat(desktop): real settingsRepo backed by business/invoicing settings commands"
```

---

### Task 5: Route wiring, frontend tests, manual verify

**Files:**
- Modify: `src/app-tauri/TauriLayout.tsx`
- Modify: `src/app-tauri/TauriApp.tsx`
- Modify: `src/app-tauri/TauriApp.test.tsx`

**Interfaces:**
- Consumes: `settingsRepo` (Task 4), `SettingsPage` (real, unmodified — renders `BusinessTab`/`InvoicingTab`/`UsersTab` together).

- [ ] **Step 1: Add the route and nav button**

In `src/app-tauri/TauriLayout.tsx`, add to `TAURI_ROUTES` (after the `/reports` entry):
```typescript
  { path: "/settings", label: "Settings", adminOnly: true },
```

In `src/app-tauri/TauriApp.tsx`, add the import:
```typescript
import SettingsPage from "@/features/settings/SettingsPage";
```

Add to `tauriRoutes`'s `children` (after the `/reports` entry):
```typescript
      {
        path: "/settings",
        element: (
          <RequireRole role="admin">
            <SettingsPage />
          </RequireRole>
        ),
      },
```

- [ ] **Step 2: Update the existing role-gating test**

In `src/app-tauri/TauriApp.test.tsx`, the `"hides admin-only nav buttons and redirects direct navigation for a non-admin user"` test currently asserts Reports/Categories/Suppliers/Purchases are hidden. Add one more line to that same block:
```typescript
    expect(screen.queryByText("Settings")).not.toBeInTheDocument();
```

- [ ] **Step 3: Add a Settings navigation test**

Add after the `"navigates to Reports via a real route change"` test, at the end of the `describe` block:

```typescript
  it("navigates to Settings via a real route change", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "get_business_settings") return Promise.resolve(null);
      if (cmd === "get_invoicing_settings") return Promise.resolve(null);
      if (cmd === "list_users") return Promise.resolve([]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Settings"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
  });
```

(`get_business_settings`/`get_invoicing_settings` mocked `null` since nothing has been saved in this test — `SettingsPage` renders `BusinessTab`/`InvoicingTab` with `DEFAULT_BUSINESS`/`DEFAULT_INVOICING`; `list_users` mocked `[]` since `SettingsPage` also renders `UsersTab`, which calls `usersRepo.watchAll` → `list_users`, same as the Reports-phase Invoices test needed.)

- [ ] **Step 4: Run the frontend suite**

```bash
npx vitest run src/app-tauri
npx tsc -b --noEmit
npm test
```

Expected: all pass, including the new Settings test and the updated role-gating test.

- [ ] **Step 5: Full verification sweep**

```bash
npx tsc -b --noEmit
npm test
cd src-tauri && cargo test --lib -- --test-threads=1
cd .. && npm run desktop:dev
```

Manually confirm the app boots cleanly and the Settings nav button appears for an admin session. Be honest in the report about what could and couldn't be click-through verified (no GUI-automation tool available), matching this project's established discipline.

- [ ] **Step 6: Commit**

```bash
git add src/app-tauri/TauriLayout.tsx src/app-tauri/TauriApp.tsx src/app-tauri/TauriApp.test.tsx
git commit -m "feat(desktop): wire Settings (Business+Invoicing) into the Tauri router"
```

---

## After all tasks: final whole-plan review

Dispatch a final whole-branch/whole-plan review (most capable model) before considering this phase complete. Specifically re-verify, across task boundaries:
- `do_save_business_settings`/`do_save_invoicing_settings` and `push_business_settings_upsert`/`push_invoicing_settings_upsert` agree on the exact payload field names (camelCase) on both ends.
- Neither `BusinessSettings` nor `InvoicingSettings` (Rust struct or TS type) ever gained an `id` field anywhere across all five tasks.
- A second `saveBusiness`/`saveInvoicing` call genuinely overwrites every field (confirm via `save_business_settings_round_trips_and_a_second_save_overwrites_in_place`'s assertion that `address` reverts to `None` after a save that omits it — this is the concrete proof it's a full overwrite, not a merge).
- `pull_business_settings`/`pull_invoicing_settings` are both reachable from `do_pull_and_apply`, and no push arm for either table was accidentally omitted from `do_drain_and_push`'s match statement.
- `SettingsPage.tsx`, `BusinessTab.tsx`, `InvoicingTab.tsx`, `UsersTab.tsx`, `UserFormDialog.tsx` were not modified anywhere in this phase's diff.
- `sales.rs` and `PosPage.tsx` have zero diff for this phase — confirming the design's up-front claim that no backend changes were needed there.
