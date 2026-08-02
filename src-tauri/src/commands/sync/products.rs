use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const PRODUCTS_CURSOR_KEY: &str = "products_last_pulled_at";
const STOCK_MOVEMENTS_CURSOR_KEY: &str = "stock_movements_last_pulled_at";

// A regular field edit's outbox payload NEVER carries stock_qty (see
// do_create_product/do_update_product/do_deactivate_product) -- this INSERT's
// column list and ON CONFLICT clause deliberately exclude stock_qty entirely
// so a regular edit can never clobber the authoritative running stock total.
// Only push_stock_delta may ever change stock_qty in Postgres.
pub(super) async fn push_product_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let sku = payload["sku"].as_str().ok_or_else(|| "outbox payload missing sku".to_string())?;
    let category_id = payload["categoryId"].as_str().ok_or_else(|| "outbox payload missing categoryId".to_string())?;
    let unit = payload["unit"].as_str().ok_or_else(|| "outbox payload missing unit".to_string())?;
    let cost_price_cents = payload["costPriceCents"].as_i64().ok_or_else(|| "outbox payload missing costPriceCents".to_string())?;
    let retail_price_cents = payload["retailPriceCents"].as_i64().ok_or_else(|| "outbox payload missing retailPriceCents".to_string())?;
    let wholesale_price_cents = payload["wholesalePriceCents"].as_i64().ok_or_else(|| "outbox payload missing wholesalePriceCents".to_string())?;
    let low_stock_threshold = payload["lowStockThreshold"].as_f64().ok_or_else(|| "outbox payload missing lowStockThreshold".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                wholesale_price_cents, low_stock_threshold, active, updated_at)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9, $10, $11::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, sku = excluded.sku,
           category_id = excluded.category_id, unit = excluded.unit, cost_price_cents = excluded.cost_price_cents,
           retail_price_cents = excluded.retail_price_cents, wholesale_price_cents = excluded.wholesale_price_cents,
           low_stock_threshold = excluded.low_stock_threshold, active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(name)
    .bind(sku)
    .bind(category_id)
    .bind(unit)
    .bind(cost_price_cents as i32)
    .bind(retail_price_cents as i32)
    .bind(wholesale_price_cents as i32)
    .bind(low_stock_threshold)
    .bind(active)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

// The commutative half of the delta design: a plain `stock_qty = stock_qty +
// delta` increment in Postgres. Since addition commutes, it is safe for two
// devices' deltas for the SAME product to land in either order -- unlike a
// full-row upsert, which would require one device's write to clobber the
// other's. See the Phase 2a design spec §4/§7 and the
// two_devices_pushing_stock_deltas_for_the_same_product_both_land test below.
//
// Also folds in final-review IMPORTANT FIX 3 (bump `updated_at` so
// `pull_products`'s cursor-driven pull actually picks up the change on other
// devices -- previously nothing bumped it here, so a device that didn't
// originate the adjustment never re-pulled the row) and IMPORTANT FIX 7
// (idempotency): the movement row (always pushed first within the SAME
// do_adjust_stock transaction, as a separate outbox entry with a
// lower/earlier outbox id) is used as a one-shot ledger. The `marked` CTE
// flips `applied_to_stock` from false to true and returns a row ONLY the
// first time it runs for a given movement id; on any re-delivery (e.g. a
// crash after this commits but before the local outbox row is deleted), the
// movement is already `applied_to_stock = true`, `marked` returns zero rows,
// the `updated` CTE's `WHERE ... EXISTS` is false, and the whole query is a
// correct, safe no-op instead of a silent double-application. See
// push_stock_delta_is_idempotent_under_outbox_redelivery below.
//
// Re-review fix I1: `movementId` was hard-required above (a missing field
// returned Err), but any `stock_delta` outbox row enqueued by the PRE-fix
// code only ever carried `{productId, delta}` -- no movementId -- and
// do_drain_and_push stops at the first failure by design, so a single
// pending legacy entry would wedge the ENTIRE outbox forever. Following this
// file's established "self-heal on malformed legacy data instead of
// hard-failing forever" pattern (see pull_categories/pull_products's
// cursor/local-row-timestamp self-healing above), a payload with no
// movementId is now treated as a one-time legacy compatibility case: fall
// back to the OLD non-idempotent increment for that ONE entry (no movement to
// mark, since there is no movement id), and log that idempotency could not be
// guaranteed for it. Every NEW entry from here on always carries movementId
// (do_adjust_stock/opening-stock creation both set it), so this fallback is
// narrow and does not weaken idempotency going forward. See
// push_stock_delta_falls_back_for_a_legacy_payload_missing_movement_id below.
//
// Re-review fix I2: a data-modifying `WITH` clause in Postgres executes
// exactly once, always -- regardless of whether the primary query's WHERE
// clause ends up using its result. So the ORIGINAL single-statement version
// of this query (a bare `UPDATE products ... WHERE ... EXISTS (SELECT 1 FROM
// marked)`) would still have permanently flipped `applied_to_stock` to true
// even if the outer UPDATE matched zero product rows (e.g. a payload naming a
// product id that doesn't exist) -- silently and permanently losing that
// delta, with the marker then suppressing every future retry too. This
// version wraps BOTH the marking UPDATE and the products UPDATE in CTEs with
// `RETURNING`, counts each in Rust, and treats "marked exactly one row this
// call, but the products UPDATE affected zero rows" as a loud Err rather than
// a silent Ok -- the marker still ends up flipped to true in that case (the
// data-modifying CTE still only runs once), which is exactly why the error
// message says to investigate before that marker suppresses any retry,
// rather than claiming this recovers automatically. See
// push_stock_delta_errors_loudly_when_the_product_row_is_not_found below.
pub(super) async fn push_stock_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let product_id = payload["productId"].as_str().ok_or_else(|| "stock_delta payload missing productId".to_string())?;
    let delta = payload["delta"].as_f64().ok_or_else(|| "stock_delta payload missing delta".to_string())?;

    let Some(movement_id) = payload["movementId"].as_str() else {
        eprintln!(
            "push_stock_delta: payload for product {product_id} has no movementId (a legacy entry enqueued \
             before the idempotency fix landed) -- falling back to the old non-idempotent increment for this \
             ONE entry; idempotency cannot be guaranteed if this exact push is ever retried"
        );
        sqlx::query("UPDATE products SET stock_qty = stock_qty + $1, updated_at = now() WHERE id = $2::uuid")
            .bind(delta)
            .bind(product_id)
            .execute(remote)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(());
    };

    let (marked_count, updated_count): (i64, i64) = sqlx::query_as(
        "WITH marked AS (
           UPDATE stock_movements SET applied_to_stock = true
           WHERE id = $1::uuid AND applied_to_stock = false
           RETURNING 1
         ), updated AS (
           UPDATE products SET stock_qty = stock_qty + $2, updated_at = now()
           WHERE id = $3::uuid AND EXISTS (SELECT 1 FROM marked)
           RETURNING 1
         )
         SELECT (SELECT COUNT(*) FROM marked)::bigint, (SELECT COUNT(*) FROM updated)::bigint",
    )
    .bind(movement_id)
    .bind(delta)
    .bind(product_id)
    .fetch_one(remote)
    .await
    .map_err(|e| e.to_string())?;

    if marked_count == 1 && updated_count == 0 {
        return Err(format!(
            "push_stock_delta: movement {movement_id} was marked applied but product {product_id} was not \
             found/updated -- delta may be lost, investigate before this movement's marker suppresses any retry"
        ));
    }
    Ok(())
}

// stock_movements rows are append-only in practice -- nothing ever updates an
// existing movement -- hence ON CONFLICT (id) DO NOTHING rather than a full DO
// UPDATE, appropriate for an audit trail that should never be silently
// overwritten.
pub(super) async fn push_stock_movement_upsert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let id = payload["id"].as_str().ok_or_else(|| "stock_movements payload missing id".to_string())?;
    let product_id = payload["productId"].as_str().ok_or_else(|| "stock_movements payload missing productId".to_string())?;
    let kind = payload["kind"].as_str().ok_or_else(|| "stock_movements payload missing kind".to_string())?;
    let qty_delta = payload["qtyDelta"].as_f64().ok_or_else(|| "stock_movements payload missing qtyDelta".to_string())?;
    let note = payload["note"].as_str();
    let date = payload["date"].as_str().ok_or_else(|| "stock_movements payload missing date".to_string())?;
    let by = payload["by"].as_str().ok_or_else(|| "stock_movements payload missing by".to_string())?;

    sqlx::query(
        "INSERT INTO stock_movements (id, product_id, kind, qty_delta, note, date, by)
         VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6::timestamptz, $7::uuid)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(product_id)
    .bind(kind)
    .bind(qty_delta)
    .bind(note)
    .bind(date)
    .bind(by)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

// A row shape wide enough that a positional tuple would be unwieldy -- a
// named struct makes the field <-> column mapping unambiguous and keeps the
// SELECT/bind lists below easy to eyeball against each other.
#[derive(Debug, sqlx::FromRow)]
struct ProductPullRow {
    id: String,
    name: String,
    sku: String,
    category_id: String,
    unit: String,
    cost_price_cents: i32,
    retail_price_cents: i32,
    wholesale_price_cents: i32,
    stock_qty: f64,
    low_stock_threshold: f64,
    active: bool,
    updated_at: DateTime<Utc>,
}

// Mirrors pull_categories's exact structure (cursor read with self-healing on
// a malformed stored value, last-write-wins per row with self-healing on a
// malformed LOCAL row's updated_at, cursor advanced to the max updated_at
// seen regardless of per-row outcome). The one deliberate difference:
// stock_qty IS included in this SELECT/upsert, because a pulled product row
// is allowed to bring the authoritative running stock total to a device that
// was offline -- unlike a regular edit's outbox payload (push_product_upsert
// above), which never carries stock_qty at all.
//
// stock_value_cents is NOT part of the local INSERT/UPDATE column list: it is
// a generated column in both the Postgres and SQLite schemas -- Postgres as
// `GENERATED ALWAYS AS (ROUND((stock_qty * cost_price_cents)::numeric)::integer) STORED`
// (widened to fractional stock_qty in migrations/postgres/0004_stock_qty_fractional.sql,
// then fixed to round-half-away-from-zero -- matching SQLite -- in
// migrations/postgres/0005_stock_value_cents_rounding.sql) and SQLite as
// `GENERATED ALWAYS AS (CAST(ROUND(stock_qty * cost_price_cents) AS INTEGER)) STORED`
// (migrations/sqlite/0005_stock_qty_fractional.sql), so SQLite recomputes it
// locally from the stock_qty/cost_price_cents written here -- explicitly
// assigning to a generated column is a SQLite error, not merely redundant.
pub(super) async fn pull_products(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(PRODUCTS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    // Same self-healing as pull_categories's cursor handling: a malformed
    // stored cursor must trigger a full resync from the epoch, not a hard
    // failure that would break sync forever.
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_products: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<ProductPullRow> = sqlx::query_as(
        "SELECT id::text, name, sku, category_id::text, unit, cost_price_cents, retail_price_cents,
                wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at
         FROM products WHERE updated_at > $1 ORDER BY updated_at",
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

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM products WHERE id = ?")
            .bind(&row.id)
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        // Same self-healing as pull_categories's local-row handling: a local
        // row whose stored updated_at fails to parse must not hard-fail sync
        // forever -- treat it as infinitely old so the remote row always wins
        // and rewrites it in RFC3339, self-healing on the very next sync.
        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_products: local row {} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal",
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
            "INSERT INTO products (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, sku = excluded.sku,
               category_id = excluded.category_id, unit = excluded.unit, cost_price_cents = excluded.cost_price_cents,
               retail_price_cents = excluded.retail_price_cents, wholesale_price_cents = excluded.wholesale_price_cents,
               stock_qty = excluded.stock_qty, low_stock_threshold = excluded.low_stock_threshold,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(&row.id)
        .bind(&row.name)
        .bind(&row.sku)
        .bind(&row.category_id)
        .bind(&row.unit)
        .bind(row.cost_price_cents as i64)
        .bind(row.retail_price_cents as i64)
        .bind(row.wholesale_price_cents as i64)
        .bind(row.stock_qty)
        .bind(row.low_stock_threshold)
        .bind(row.active)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(PRODUCTS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[derive(Debug, sqlx::FromRow)]
struct StockMovementPullRow {
    id: String,
    product_id: String,
    kind: String,
    qty_delta: f64,
    note: Option<String>,
    date: DateTime<Utc>,
    by: String,
}

// stock_movements has no updated_at column -- it is append-only and
// immutable once written (nothing in this codebase ever updates an existing
// movement, see push_stock_movement_upsert's ON CONFLICT DO NOTHING), so
// there is no per-row last-write-wins to do here and therefore no local-row
// malformed-timestamp case to self-heal either: a movement is either already
// present locally (by id) or it isn't, full stop. `date` stands in for
// `updated_at` purely as the pull-cursor field (self-healing on a malformed
// STORED CURSOR still applies, exactly like pull_categories/pull_products,
// since the cursor itself is still parsed the same way).
pub(super) async fn pull_stock_movements(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(STOCK_MOVEMENTS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_stock_movements: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<StockMovementPullRow> = sqlx::query_as(
        "SELECT id::text, product_id::text, kind, qty_delta, note, date, by::text
         FROM stock_movements WHERE date > $1 ORDER BY date",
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

        // Insert-if-absent, never an update -- an audit trail row is never
        // edited after creation, so there is nothing to reconcile beyond
        // "do we already have this id locally".
        let result = sqlx::query(
            "INSERT INTO stock_movements (id, product_id, kind, qty_delta, note, date, by)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&row.id)
        .bind(&row.product_id)
        .bind(&row.kind)
        .bind(row.qty_delta)
        .bind(&row.note)
        .bind(row.date.to_rfc3339())
        .bind(&row.by)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        if result.rows_affected() > 0 {
            applied += 1;
        }
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(STOCK_MOVEMENTS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
