use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const CUSTOMERS_CURSOR_KEY: &str = "customers_last_pulled_at";

// A regular field edit's outbox payload NEVER carries balance_cents -- this
// INSERT's column list and ON CONFLICT clause deliberately exclude it so a
// regular edit can never clobber the authoritative running balance. Only
// push_balance_delta may ever change balance_cents in Postgres.
pub(super) async fn push_customer_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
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

// A row shape wide enough that a positional tuple would be unwieldy -- mirrors
// ProductPullRow's rationale.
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

// Mirrors pull_products's exact structure (cursor read with self-healing on a
// malformed stored value, last-write-wins per row with self-healing on a
// malformed LOCAL row's updated_at, cursor advanced to the max updated_at
// seen regardless of per-row outcome). balance_cents IS included in this
// SELECT/upsert, same reasoning as pull_products's stock_qty: a pulled
// customer row is allowed to bring the authoritative running balance to a
// device that was offline -- unlike a regular edit's outbox payload
// (push_customer_upsert above), which never carries balance_cents at all.
pub(super) async fn pull_customers(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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

        // Same self-healing as pull_products's local-row handling: a local
        // row whose stored updated_at fails to parse must not hard-fail sync
        // forever -- treat it as infinitely old so the remote row always wins
        // and rewrites it in RFC3339, self-healing on the very next sync.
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
