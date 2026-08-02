use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Sqlite, SqlitePool, Transaction};
use tauri::State;

mod categories;
mod customers;
mod payments;
mod products;
mod purchases;
mod sales;
mod summaries;
mod suppliers;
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
#[path = "purchases_test.rs"]
mod purchases_test;
#[cfg(test)]
#[path = "sales_test.rs"]
mod sales_test;
#[cfg(test)]
#[path = "summaries_test.rs"]
mod summaries_test;
#[cfg(test)]
#[path = "suppliers_test.rs"]
mod suppliers_test;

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
            ("suppliers", "upsert") => suppliers::push_supplier_upsert(remote, &entry.entity_id, &payload).await,
            ("purchases", "upsert") => purchases::push_purchase_upsert(remote, &entry.entity_id, &payload).await,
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
    total_applied += suppliers::pull_suppliers(local, remote).await?;
    total_applied += purchases::pull_purchases(local, remote).await?;
    total_applied += pull_users(local, remote).await?;
    total_applied += pull_business_settings(local, remote).await?;
    total_applied += pull_invoicing_settings(local, remote).await?;
    Ok(total_applied)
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
    use crate::db::test_helpers::setup_test_db;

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
