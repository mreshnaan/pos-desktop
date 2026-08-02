use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const SUPPLIERS_CURSOR_KEY: &str = "suppliers_last_pulled_at";

// Structurally identical to push_customer_upsert minus balance_cents --
// suppliers has no server-owned running-total column, so this is a plain
// full-row upsert with no excluded column list.
pub(super) async fn push_supplier_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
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
pub(super) async fn pull_suppliers(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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
