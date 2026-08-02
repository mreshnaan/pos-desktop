use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const PURCHASES_CURSOR_KEY: &str = "purchases_last_pulled_at";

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
pub(super) async fn push_purchase_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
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
pub(super) async fn pull_purchases(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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
