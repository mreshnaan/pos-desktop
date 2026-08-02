use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Sqlite, SqlitePool, Transaction};
use tauri::State;

mod categories;
mod customers;
mod payments;
mod products;
mod sales;
mod summaries;
#[cfg(test)]
mod test_support;
#[cfg(test)]
#[path = "categories_test.rs"]
mod categories_test;
#[cfg(test)]
#[path = "customers_test.rs"]
mod customers_test;
#[cfg(test)]
#[path = "payments_test.rs"]
mod payments_test;
#[cfg(test)]
#[path = "products_test.rs"]
mod products_test;
#[cfg(test)]
#[path = "sales_test.rs"]
mod sales_test;
#[cfg(test)]
#[path = "summaries_test.rs"]
mod summaries_test;

const SUPPLIERS_CURSOR_KEY: &str = "suppliers_last_pulled_at";
const PURCHASES_CURSOR_KEY: &str = "purchases_last_pulled_at";
const USERS_CURSOR_KEY: &str = "users_last_pulled_at";
const BUSINESS_SETTINGS_CURSOR_KEY: &str = "business_settings_last_pulled_at";
const INVOICING_SETTINGS_CURSOR_KEY: &str = "invoicing_settings_last_pulled_at";

// Inserts the outbox row in the SAME transaction as the caller's table
// write, so a crash rolls back both or neither -- the concrete correctness
// improvement over the superseded Dexie/IndexedDB design.
pub async fn enqueue_outbox_tx(
    tx: &mut Transaction<'_, Sqlite>,
    table: &str,
    op: &str,
    entity_id: &str,
    payload: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO outbox (table_name, op, entity_id, payload_json, client_updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(table)
    .bind(op)
    .bind(entity_id)
    .bind(payload.to_string())
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct OutboxEntryRow {
    id: i64,
    table_name: String,
    op: String,
    entity_id: String,
    payload_json: String,
}

// Pushes each pending outbox entry straight to Postgres (no HTTP -- there is
// no API server in this architecture). Stops at the first failure so
// ordering is never violated, matching the superseded design's SyncEngine.
//
// Dispatches on (table_name, op) so each combination gets its own handler --
// a regular full-row "upsert" (categories, products), the commutative
// "stock_delta" increment (products only, see push_stock_delta), and the
// append-only "upsert" for stock_movements. Any other combination is a
// genuinely unsupported case and must fail loudly rather than being silently
// skipped (Minor Fix 5's "fail loudly on an unrecognized op" philosophy,
// extended to the table dimension too now that there is more than one table).
pub(crate) async fn do_drain_and_push(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let entries: Vec<OutboxEntryRow> = sqlx::query_as(
        "SELECT id, table_name, op, entity_id, payload_json FROM outbox ORDER BY id",
    )
    .fetch_all(local)
    .await
    .map_err(|e| e.to_string())?;

    let mut pushed = 0usize;
    for entry in entries {
        let payload: serde_json::Value = serde_json::from_str(&entry.payload_json).map_err(|e| e.to_string())?;

        let result = match (entry.table_name.as_str(), entry.op.as_str()) {
            ("categories", "upsert") => categories::push_category_upsert(remote, &entry.entity_id, &payload).await,
            ("products", "upsert") => products::push_product_upsert(remote, &entry.entity_id, &payload).await,
            ("products", "stock_delta") => products::push_stock_delta(remote, &payload).await,
            ("stock_movements", "upsert") => products::push_stock_movement_upsert(remote, &payload).await,
            ("customers", "upsert") => customers::push_customer_upsert(remote, &entry.entity_id, &payload).await,
            ("customers", "balance_delta") => payments::push_balance_delta(remote, &payload).await,
            ("payments", "upsert") => payments::push_payment_upsert(remote, &payload).await,
            ("ledger", "upsert") => payments::push_ledger_upsert(remote, &payload).await,
            ("sales", "upsert") => sales::push_sale_upsert(remote, &entry.entity_id, &payload).await,
            ("summaries", "summary_delta") => summaries::push_summary_delta(remote, &payload).await,
            ("suppliers", "upsert") => push_supplier_upsert(remote, &entry.entity_id, &payload).await,
            ("purchases", "upsert") => push_purchase_upsert(remote, &entry.entity_id, &payload).await,
            ("business_settings", "upsert") => push_business_settings_upsert(remote, &entry.entity_id, &payload).await,
            ("invoicing_settings", "upsert") => push_invoicing_settings_upsert(remote, &entry.entity_id, &payload).await,
            (table, op) => Err(format!(
                "do_drain_and_push: unsupported table_name/op combination '{table}'/'{op}'"
            )),
        };

        match result {
            Ok(()) => {
                sqlx::query("DELETE FROM outbox WHERE id = ?")
                    .bind(entry.id)
                    .execute(local)
                    .await
                    .map_err(|e| e.to_string())?;
                pushed += 1;
            }
            Err(e) => return Err(e),
        }
    }

    Ok(pushed)
}

// Structurally identical to push_customer_upsert minus balance_cents --
// suppliers has no server-owned running-total column, so this is a plain
// full-row upsert with no excluded column list.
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

// purchase_lines travel nested inside this SAME payload (the "lines" array)
// and are pushed as one unit -- there is no separate purchase_lines outbox
// entry (see do_record_purchase, Task 4). A purchase is created once and
// never edited after the fact by this codebase, so ON CONFLICT (id) DO
// NOTHING is appropriate, mirroring push_sale_upsert exactly. Wraps the
// purchase row and all its lines in one Postgres transaction for the same
// reason push_sale_upsert does: without it, a peer device's pull_and_apply
// could race the window between the purchase row committing and its lines
// committing and observe a purchase with zero/partial lines -- and since
// pull_purchases (below) only re-fetches lines the FIRST time it sees a
// given purchase locally, that peer would never backfill the missing lines
// on a later pull either.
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

fn epoch_utc() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("1970-01-01T00:00:00+00:00").unwrap().with_timezone(&Utc)
}

// Dispatches to a per-table pull, reusing the exact same last-write-wins +
// self-healing-malformed-timestamp logic Phase 1 already proved for
// categories (see CRITICAL FIX 2 and its follow-up local-row-timestamp fix,
// both quoted in pull_categories below). Each table keeps its own cursor key
// in `sync_state` so the three pulls advance independently.
pub(crate) async fn do_pull_and_apply(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let mut total_applied = 0usize;
    total_applied += categories::pull_categories(local, remote).await?;
    total_applied += products::pull_products(local, remote).await?;
    total_applied += products::pull_stock_movements(local, remote).await?;
    total_applied += customers::pull_customers(local, remote).await?;
    total_applied += payments::pull_ledger(local, remote).await?;
    total_applied += sales::pull_sales(local, remote).await?;
    total_applied += summaries::pull_summaries(local, remote).await?;
    total_applied += pull_suppliers(local, remote).await?;
    total_applied += pull_purchases(local, remote).await?;
    total_applied += pull_users(local, remote).await?;
    total_applied += pull_business_settings(local, remote).await?;
    total_applied += pull_invoicing_settings(local, remote).await?;
    Ok(total_applied)
}

// A row shape wide enough that a positional tuple would be unwieldy -- mirrors
// CustomerPullRow's rationale.
#[derive(Debug, sqlx::FromRow)]
struct SupplierPullRow {
    id: String,
    name: String,
    phone: Option<String>,
    address: Option<String>,
    active: bool,
    updated_at: DateTime<Utc>,
}

// Mirrors pull_customers's exact structure (cursor read with self-healing on
// a malformed stored value, last-write-wins per row with self-healing on a
// malformed LOCAL row's updated_at, cursor advanced to the max updated_at
// seen regardless of per-row outcome) -- suppliers is structurally identical
// to customers minus balance_cents (there is no server-owned running total
// on a supplier), so unlike pull_customers there is no extra
// authoritative-total column to carry down.
async fn pull_suppliers(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SUPPLIERS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_suppliers: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<SupplierPullRow> = sqlx::query_as(
        "SELECT id::text, name, phone, address, active, updated_at
         FROM suppliers WHERE updated_at > $1 ORDER BY updated_at",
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

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM suppliers WHERE id = ?")
            .bind(&row.id)
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        // Same self-healing as pull_customers's local-row handling: a local
        // row whose stored updated_at fails to parse must not hard-fail sync
        // forever -- treat it as infinitely old so the remote row always wins
        // and rewrites it in RFC3339, self-healing on the very next sync.
        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_suppliers: local row {} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal",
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
            "INSERT INTO suppliers (id, name, phone, address, active, updated_at) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, phone = excluded.phone,
               address = excluded.address, active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.name)
        .bind(&row.phone)
        .bind(&row.address)
        .bind(row.active)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SUPPLIERS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[derive(Debug, sqlx::FromRow)]
struct UserPullRow {
    id: String,
    name: String,
    role: String,
    active: bool,
    updated_at: DateTime<Utc>,
}

// Mirrors pull_suppliers's exact structure. Read-only: no push_users_upsert
// exists (see this plan's Global Constraints) since nothing in this phase
// writes to users -- a future Users-admin phase will add writes and their
// own sync, at which point this pull function does not need to change.
async fn pull_users(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(USERS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_users: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<UserPullRow> = sqlx::query_as(
        "SELECT id::text, name, role, active, updated_at
         FROM users WHERE updated_at > $1 ORDER BY updated_at",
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

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM users WHERE id = ?")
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
                        "pull_users: local row {} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal",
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
            "INSERT INTO users (id, name, role, active, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, role = excluded.role,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.name)
        .bind(&row.role)
        .bind(row.active)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(USERS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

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

#[derive(Debug, sqlx::FromRow)]
struct PurchaseLinePullRow {
    id: String,
    purchase_id: String,
    product_id: String,
    name: String,
    qty: f64,
    unit_cost_cents: i32,
}

#[derive(Debug, sqlx::FromRow)]
struct PurchasePullRow {
    id: String,
    supplier_id: Option<String>,
    supplier_name: Option<String>,
    total_cents: i32,
    date: DateTime<Utc>,
    created_by: String,
}

// Purchases are append-only and immutable once written (nothing in this
// codebase ever updates an existing purchase, mirroring
// sales/stock_movements/ledger/payments), so this is insert-if-absent, no
// last-write-wins, `date` as the cursor field -- same shape as pull_sales.
// Lines are pulled alongside their parent purchase in the same pass (a
// purchase and its lines are always written/read together, never
// independently), and -- confirmed against pull_sales's CURRENT code, which
// was hardened after its own initial version shipped without this -- each
// purchase's local INSERT and all its purchase_lines INSERTs are wrapped in
// one SQLite transaction (`local.begin()` / `.execute(&mut *tx)` /
// `tx.commit()` per purchase), exactly mirroring pull_sales, so this does not
// ship with the same missing-transaction gap that had to be fixed after the
// fact there. Remote reads for a purchase's lines happen BEFORE the local
// transaction opens, keeping it short -- same reasoning as pull_sales's own
// lines fetch.
async fn pull_purchases(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(PURCHASES_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_purchases: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<PurchasePullRow> = sqlx::query_as(
        "SELECT id::text, supplier_id::text, supplier_name, total_cents, date, created_by::text
         FROM purchases WHERE date > $1 ORDER BY date",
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

        // Lines are fetched from remote BEFORE the local transaction opens --
        // remote is a separate pool/connection from local, so there is nothing
        // to gain by delaying this read, and it keeps the local transaction as
        // short as possible. Mirrors pull_sales exactly.
        let lines: Vec<PurchaseLinePullRow> = sqlx::query_as(
            "SELECT id::text, purchase_id::text, product_id::text, name, qty, unit_cost_cents
             FROM purchase_lines WHERE purchase_id = $1::uuid",
        )
        .bind(&row.id)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;

        let mut tx = local.begin().await.map_err(|e| e.to_string())?;

        let result = sqlx::query(
            "INSERT INTO purchases (id, supplier_id, supplier_name, total_cents, date, created_by)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&row.id).bind(&row.supplier_id).bind(&row.supplier_name).bind(row.total_cents as i64)
        .bind(row.date.to_rfc3339()).bind(&row.created_by)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

        if result.rows_affected() == 0 {
            // already have this purchase locally (e.g. it's the device that
            // created it) -- nothing to commit, but still release the
            // transaction cleanly rather than leaving it open.
            tx.commit().await.map_err(|e| e.to_string())?;
            continue;
        }
        applied += 1;

        for l in &lines {
            sqlx::query(
                "INSERT INTO purchase_lines (id, purchase_id, product_id, name, qty, unit_cost_cents)
                 VALUES (?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO NOTHING",
            )
            .bind(&l.id).bind(&l.purchase_id).bind(&l.product_id).bind(&l.name).bind(l.qty).bind(l.unit_cost_cents as i64)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
        }

        tx.commit().await.map_err(|e| e.to_string())?;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(PURCHASES_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[tauri::command]
pub async fn drain_and_push(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<usize, String> {
    do_drain_and_push(local.inner(), remote.inner()).await
}

#[tauri::command]
pub async fn pull_and_apply(local: State<'_, SqlitePool>, remote: State<'_, PgPool>) -> Result<usize, String> {
    do_pull_and_apply(local.inner(), remote.inner()).await
}

#[cfg(test)]
mod sync_tests {
    use super::*;
    use super::test_support::*;
    use crate::commands::categories::do_create_category;
    use crate::db::test_helpers::setup_test_db;

    // Task 5: proves push_supplier_upsert's plain full-row upsert actually
    // reaches Postgres via the real outbox drain path, mirroring
    // drain_and_push_sends_a_pending_category_to_postgres_and_clears_the_outbox's
    // structure exactly. No categories_test_lock needed -- this test never
    // touches the categories table.
    #[tokio::test]
    async fn drain_and_push_sends_a_pending_supplier_to_postgres_and_clears_the_outbox() {
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_suppliers(&remote).await;
        crate::commands::suppliers::do_create_supplier(&local, "Acme Supplies".to_string(), Some("0771234567".to_string()), None)
            .await
            .unwrap();

        let pushed = do_drain_and_push(&local, &remote).await.unwrap();

        assert_eq!(pushed, 1);
        let (remaining,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
        assert_eq!(remaining, 0);
        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM suppliers WHERE name = 'Acme Supplies'")
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1);

        cleanup_suppliers(&remote).await;
    }

    // Task 5: mirrors pull_and_apply_brings_a_remote_only_customer_into_local_sqlite
    // exactly, for suppliers instead of customers. Holds categories_test_lock
    // because do_pull_and_apply always pulls the whole categories table too,
    // same reasoning as the customer/sale pull tests below.
    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_supplier_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_suppliers(&remote).await;

        sqlx::query("INSERT INTO suppliers (name, phone, address, active) VALUES ('Remote Only Supplier', '0770000000', NULL, true)")
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert!(applied >= 1);
        let (name,): (String,) = sqlx::query_as("SELECT name FROM suppliers WHERE name = 'Remote Only Supplier'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(name, "Remote Only Supplier");

        cleanup_suppliers(&remote).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_user_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        let user_id = insert_test_user(&remote, "pull-users-remote-only-test@example.com").await;

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert!(applied >= 1);
        let (name, role, active): (String, String, bool) =
            sqlx::query_as("SELECT name, role, active FROM users WHERE id = ?")
                .bind(&user_id)
                .fetch_one(&local)
                .await
                .unwrap();
        assert_eq!(name, "Test User");
        assert_eq!(role, "admin");
        assert!(active);

        cleanup_user(&remote, &user_id).await;
    }

    // Task 5: mirrors push_sale_upsert_pushes_the_sale_and_all_its_lines_together
    // exactly, for purchases instead of sales -- drives the real production
    // path (do_record_purchase -> do_drain_and_push, nothing hand-inserted
    // into remote) and asserts BOTH the purchase row AND all its
    // purchase_lines rows land in Postgres.
    #[tokio::test]
    async fn push_purchase_upsert_pushes_the_purchase_and_all_its_lines_together() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        let user_id = insert_test_user(&remote, "purchase-line-integrity-test@example.com").await;

        let category = do_create_category(&local, "Purchase Line Integrity Category".to_string(), 1).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "Purchase Line Integrity Product".to_string(), "SKU-PUR-LINE-INTEGRITY".to_string(), category.id.clone(),
            "pcs".to_string(), 300, 500, 400, 5.0, 0.0, user_id.clone(),
        )
        .await
        .unwrap();
        let supplier = crate::commands::suppliers::do_create_supplier(&local, "Line Integrity Supplier".to_string(), None, None)
            .await
            .unwrap();

        // Push the category/product/supplier to Postgres first so the
        // purchase's and purchase_lines' own foreign keys (supplier_id,
        // product_id) resolve when the purchase itself is pushed below.
        do_drain_and_push(&local, &remote).await.unwrap();

        let recorded = crate::commands::purchases::do_record_purchase(
            &local,
            crate::commands::purchases::RecordPurchaseInput {
                supplier_id: Some(supplier.id.clone()),
                supplier_name: Some(supplier.name.clone()),
                lines: vec![
                    crate::commands::purchases::RecordPurchaseLine {
                        product_id: product.id.clone(), name: product.name.clone(), qty: 2.0, unit_cost_cents: 300,
                    },
                    crate::commands::purchases::RecordPurchaseLine {
                        product_id: product.id.clone(), name: product.name.clone(), qty: 1.0, unit_cost_cents: 300,
                    },
                ],
                created_by: user_id.clone(),
            },
        )
        .await
        .unwrap();

        do_drain_and_push(&local, &remote).await.unwrap();

        let (remote_purchase_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM purchases WHERE id = $1::uuid")
            .bind(&recorded.purchase.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_purchase_count, 1, "the purchase row itself must reach Postgres");

        let (remote_line_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM purchase_lines WHERE purchase_id = $1::uuid")
            .bind(&recorded.purchase.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_line_count, 2, "both purchase_lines rows must reach Postgres alongside the purchase, not zero/partial");

        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Task 5: mirrors pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite
    // exactly, for purchases instead of sales -- proves a second device's
    // pull_and_apply actually brings a remote-only purchase (and its lines)
    // down, not just that the pushing device's own drain succeeds.
    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_purchase_and_its_lines_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        let user_id = insert_test_user(&remote, "pull-purchases@example.com").await;

        let category = do_create_category(&device_a, "Pull Purchase Category".to_string(), 1).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Pull Purchase Product".to_string(), "SKU-PULL-PUR".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 0.0, user_id.clone(),
        )
        .await
        .unwrap();
        let supplier = crate::commands::suppliers::do_create_supplier(&device_a, "Pull Purchase Supplier".to_string(), None, None)
            .await
            .unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        crate::commands::purchases::do_record_purchase(
            &device_a,
            crate::commands::purchases::RecordPurchaseInput {
                supplier_id: Some(supplier.id.clone()),
                supplier_name: Some(supplier.name.clone()),
                lines: vec![
                    crate::commands::purchases::RecordPurchaseLine {
                        product_id: product.id.clone(), name: "Pull Purchase Product".to_string(), qty: 1.0, unit_cost_cents: 200,
                    },
                    crate::commands::purchases::RecordPurchaseLine {
                        product_id: product.id.clone(), name: "Pull Purchase Product".to_string(), qty: 2.0, unit_cost_cents: 200,
                    },
                ],
                created_by: user_id.clone(),
            },
        )
        .await
        .unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        // device_b never recorded or pushed anything -- this is a pure pull.
        let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
        assert!(applied > 0, "pull_and_apply must report at least the pulled purchase as applied");

        let (local_purchase_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM purchases WHERE supplier_name = 'Pull Purchase Supplier'")
                .fetch_one(&device_b)
                .await
                .unwrap();
        assert_eq!(local_purchase_count, 1, "the remote-only purchase must land locally on device_b");

        let (local_line_count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM purchase_lines WHERE purchase_id = (SELECT id FROM purchases WHERE supplier_name = 'Pull Purchase Supplier')",
        )
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_line_count, 2, "both of the purchase's lines must land locally too, not just the purchase row");

        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Task 6: purchases/suppliers have no balance/summary-style delta to test
    // for idempotency (unlike sales) -- the risk here is purely the
    // transactional multi-row push/pull correctness. Mirrors
    // commit_sale_end_to_end_drain_actually_updates_the_remote_balance's
    // structure exactly: records a purchase locally, drains it through the
    // REAL do_record_purchase -> do_drain_and_push path (nothing hand-inserted
    // into remote), then asserts remote products.stock_qty AND
    // cost_price_cents both reflect it -- proving push_purchase_upsert's
    // products/stock_delta and products/upsert outbox entries both actually
    // land, not just one of the two.
    #[tokio::test]
    async fn commit_purchase_end_to_end_drain_actually_updates_remote_stock_and_cost() {
        // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
        // for why this needs a real remote category row and the shared lock.
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        let user_id = insert_test_user(&remote, "purchase-e2e@example.com").await;

        // Seed a category, product and supplier locally AND push them remotely
        // first, via the same drain path a real device would use --
        // do_record_purchase's own preflight checks require the product (and,
        // when set, the supplier) to already exist locally.
        let category = do_create_category(&local, "Purchase E2E Category".to_string(), 1).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "Purchase E2E Product".to_string(), "SKU-PUR-E2E".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 20.0, user_id.clone(),
        ).await.unwrap();
        let supplier = crate::commands::suppliers::do_create_supplier(&local, "Purchase E2E Supplier".to_string(), None, None)
            .await
            .unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        crate::commands::purchases::do_record_purchase(
            &local,
            crate::commands::purchases::RecordPurchaseInput {
                supplier_id: Some(supplier.id.clone()),
                supplier_name: Some(supplier.name.clone()),
                lines: vec![crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: "Purchase E2E Product".to_string(), qty: 10.0, unit_cost_cents: 200,
                }],
                created_by: user_id.clone(),
            },
        )
        .await
        .unwrap();

        do_drain_and_push(&local, &remote).await.unwrap();

        let (remote_stock, remote_cost): (f64, i32) =
            sqlx::query_as("SELECT stock_qty, cost_price_cents FROM products WHERE id = $1::uuid")
                .bind(&product.id)
                .fetch_one(&remote)
                .await
                .unwrap();
        assert_eq!(remote_stock, 30.0, "20 opening stock + 10 purchased = 30 remotely too");
        // (20 opening * 100 cost + 10 purchased * 200 cost) / 30 total = 133.33.. -> rounds to 133
        assert_eq!(remote_cost, 133, "remote cost_price_cents must reflect the same weighted average computed locally");

        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Two devices each record an independent purchase for the SAME product
    // while offline, then both sync -- proves the products/stock_delta
    // component is commutative (both devices' quantities land in the shared
    // remote stock_qty regardless of push order, exactly like
    // two_devices_pushing_stock_deltas_for_the_same_product_both_land), while
    // the products/upsert component that carries cost_price_cents is a plain
    // full-row overwrite -- NOT commutative, NOT averaged again on the server.
    // The product starts at zero stock/cost so each device's own weighted-
    // average computation collapses to "cost := this purchase's own cost"
    // (do_record_purchase's old_qty <= 0 branch), independent of the other
    // device's unseen purchase. Device A is drained fully, then device B, so
    // the LAST push -- device B's full-row products/upsert -- is what remains
    // in Postgres. This is the accepted client-computed-cost race (design
    // spec §5, Task 4), not a bug: this test is a regression guard proving the
    // CURRENT behavior, not a request to "fix" it.
    #[tokio::test]
    async fn two_devices_recording_purchases_for_the_same_product_both_land() {
        // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
        // for why this needs a real remote category row and the shared lock.
        let _guard = categories_test_lock().lock().await;
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        let user_id = insert_test_user(&remote, "two-device-purchase@example.com").await;

        let category = do_create_category(&device_a, "Two Device Purchase Category".to_string(), 1).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Two Device Purchase Product".to_string(), "SKU-2DEV-PUR".to_string(), category.id.clone(), "pcs".to_string(),
            0, 200, 150, 5.0, 0.0, user_id.clone(),
        ).await.unwrap();
        let supplier = crate::commands::suppliers::do_create_supplier(&device_a, "Two Device Purchase Supplier".to_string(), None, None)
            .await
            .unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();
        do_pull_and_apply(&device_b, &remote).await.unwrap();

        crate::commands::purchases::do_record_purchase(
            &device_a,
            crate::commands::purchases::RecordPurchaseInput {
                supplier_id: Some(supplier.id.clone()),
                supplier_name: Some(supplier.name.clone()),
                lines: vec![crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: "Two Device Purchase Product".to_string(), qty: 5.0, unit_cost_cents: 300,
                }],
                created_by: user_id.clone(),
            },
        )
        .await
        .unwrap();

        crate::commands::purchases::do_record_purchase(
            &device_b,
            crate::commands::purchases::RecordPurchaseInput {
                supplier_id: Some(supplier.id.clone()),
                supplier_name: Some(supplier.name.clone()),
                lines: vec![crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: "Two Device Purchase Product".to_string(), qty: 3.0, unit_cost_cents: 700,
                }],
                created_by: user_id.clone(),
            },
        )
        .await
        .unwrap();

        // Drain device A fully, then device B fully -- a specific, controlled
        // order so device B's products/upsert is deterministically the LAST
        // one to reach Postgres.
        do_drain_and_push(&device_a, &remote).await.unwrap();
        do_drain_and_push(&device_b, &remote).await.unwrap();

        let (remote_stock, remote_cost): (f64, i32) =
            sqlx::query_as("SELECT stock_qty, cost_price_cents FROM products WHERE id = $1::uuid")
                .bind(&product.id)
                .fetch_one(&remote)
                .await
                .unwrap();
        assert_eq!(remote_stock, 8.0, "5 (device A) + 3 (device B) = 8 -- the stock_delta component is commutative");
        assert_eq!(
            remote_cost, 700,
            "cost_price_cents is a plain full-row overwrite, not a commutative delta -- the LAST-pushed device \
             (B) wins outright, it is not silently averaged with device A's 300 again"
        );

        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Mirrors pull_and_apply_brings_a_remote_only_purchase_and_its_lines_into_local_sqlite,
    // but the supplier is deliberately pushed in the SAME drain as the
    // purchase (rather than in an earlier drain, before the purchase even
    // exists) so this test's real point is proving a purchase and its
    // supplier can land TOGETHER in a single pull_and_apply call on a device
    // that never pushed anything itself.
    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_purchase_and_supplier_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        let user_id = insert_test_user(&remote, "pull-purchase-and-supplier@example.com").await;

        let category = do_create_category(&device_a, "Pull Purchase And Supplier Category".to_string(), 1).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Pull Purchase And Supplier Product".to_string(), "SKU-PULL-PUR-SUP".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 10.0, user_id.clone(),
        )
        .await
        .unwrap();
        // Push only the category/product first -- the supplier below is
        // created AFTER this drain, so it and the purchase that references it
        // both get pushed together in the SECOND drain.
        do_drain_and_push(&device_a, &remote).await.unwrap();

        let supplier = crate::commands::suppliers::do_create_supplier(&device_a, "Pull Purchase And Supplier Supplier".to_string(), None, None)
            .await
            .unwrap();
        crate::commands::purchases::do_record_purchase(
            &device_a,
            crate::commands::purchases::RecordPurchaseInput {
                supplier_id: Some(supplier.id.clone()),
                supplier_name: Some(supplier.name.clone()),
                lines: vec![crate::commands::purchases::RecordPurchaseLine {
                    product_id: product.id.clone(), name: "Pull Purchase And Supplier Product".to_string(), qty: 4.0, unit_cost_cents: 200,
                }],
                created_by: user_id.clone(),
            },
        )
        .await
        .unwrap();
        // Supplier upsert and purchase upsert both sit in the outbox together
        // now -- this single drain pushes both to Postgres.
        do_drain_and_push(&device_a, &remote).await.unwrap();

        // device_b never records or pushes anything -- this is a pure pull,
        // and it must bring the purchase, its lines, AND the supplier down
        // together in one call.
        let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
        assert!(applied > 0, "pull_and_apply must report at least the pulled rows as applied");

        let (local_supplier_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM suppliers WHERE name = 'Pull Purchase And Supplier Supplier'")
                .fetch_one(&device_b)
                .await
                .unwrap();
        assert_eq!(local_supplier_count, 1, "the remote-only supplier must land locally on device_b");

        let (local_purchase_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM purchases WHERE supplier_name = 'Pull Purchase And Supplier Supplier'")
                .fetch_one(&device_b)
                .await
                .unwrap();
        assert_eq!(local_purchase_count, 1, "the remote-only purchase must land locally on device_b");

        let (local_line_count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM purchase_lines WHERE purchase_id = (SELECT id FROM purchases WHERE supplier_name = 'Pull Purchase And Supplier Supplier')",
        )
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_line_count, 1, "the purchase's line must land locally too, not just the purchase row");

        cleanup_purchases(&remote).await;
        cleanup_products(&remote).await;
        cleanup_suppliers(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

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
}
