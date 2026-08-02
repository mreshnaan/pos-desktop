use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Sqlite, SqlitePool, Transaction};
use tauri::State;

const SYNC_CURSOR_KEY: &str = "categories_last_pulled_at";
const PRODUCTS_CURSOR_KEY: &str = "products_last_pulled_at";
const STOCK_MOVEMENTS_CURSOR_KEY: &str = "stock_movements_last_pulled_at";
const CUSTOMERS_CURSOR_KEY: &str = "customers_last_pulled_at";
const LEDGER_CURSOR_KEY: &str = "ledger_last_pulled_at";
const SALES_CURSOR_KEY: &str = "sales_last_pulled_at";
const SUMMARIES_CURSOR_KEY: &str = "summaries_last_pulled_date_key";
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
            ("categories", "upsert") => push_category_upsert(remote, &entry.entity_id, &payload).await,
            ("products", "upsert") => push_product_upsert(remote, &entry.entity_id, &payload).await,
            ("products", "stock_delta") => push_stock_delta(remote, &payload).await,
            ("stock_movements", "upsert") => push_stock_movement_upsert(remote, &payload).await,
            ("customers", "upsert") => push_customer_upsert(remote, &entry.entity_id, &payload).await,
            ("customers", "balance_delta") => push_balance_delta(remote, &payload).await,
            ("payments", "upsert") => push_payment_upsert(remote, &payload).await,
            ("ledger", "upsert") => push_ledger_upsert(remote, &payload).await,
            ("sales", "upsert") => push_sale_upsert(remote, &entry.entity_id, &payload).await,
            ("summaries", "summary_delta") => push_summary_delta(remote, &payload).await,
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

// CRITICAL FIX 1 (defense in depth): a missing/malformed field must fail the
// push loudly -- leaving the entry in the outbox for retry (do_drain_and_push's
// existing behavior on any error) -- rather than silently defaulting to "" / 0
// and overwriting the shared Postgres row with corrupted data.
async fn push_category_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "outbox payload missing name".to_string())?;
    let sort_order = payload["sortOrder"].as_i64().ok_or_else(|| "outbox payload missing sortOrder".to_string())?;
    let active = payload["active"].as_bool().ok_or_else(|| "outbox payload missing active".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "outbox payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES ($1::uuid, $2, $3, $4, $5::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
           active = excluded.active, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(name)
    .bind(sort_order as i32)
    .bind(active)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

// A regular field edit's outbox payload NEVER carries stock_qty (see
// do_create_product/do_update_product/do_deactivate_product) -- this INSERT's
// column list and ON CONFLICT clause deliberately exclude stock_qty entirely
// so a regular edit can never clobber the authoritative running stock total.
// Only push_stock_delta may ever change stock_qty in Postgres.
async fn push_product_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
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
async fn push_stock_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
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
async fn push_stock_movement_upsert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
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

// payments rows are append-only, exactly like stock_movements/ledger -- hence
// ON CONFLICT (id) DO NOTHING rather than a full DO UPDATE. Critically, this
// column list deliberately EXCLUDES applied_to_balance (left to its DEFAULT
// false): applied_to_balance is a server-side-only field push_balance_delta
// mutates independently as its idempotency marker (see that function below).
// If this INSERT ever became an ON CONFLICT DO UPDATE that touched
// applied_to_balance (directly, or implicitly via a full-column-list
// `SET ... = excluded.*`), a re-delivery of this SAME outbox entry (e.g.
// after a crash between Postgres commit and local outbox-row delete) could
// silently reset the marker back to false and re-enable a double-application
// of the balance delta -- undoing push_balance_delta's whole idempotency
// mechanism. This mirrors push_stock_movement_upsert's ON CONFLICT DO NOTHING
// reasoning exactly, with applied_to_balance in place of applied_to_stock.
//
// Also the fix for the Task 5 Critical finding: do_receive_payment used to
// insert its `payments` row into LOCAL SQLite only, with no matching outbox
// entry -- so the row never reached Postgres, push_balance_delta's marking
// UPDATE matched zero rows (indistinguishable from "already applied"), and
// the balance update was silently skipped while the outbox entry was deleted
// as if it had succeeded. do_receive_payment now enqueues this "payments"/
// "upsert" entry BEFORE its "customers"/"balance_delta" entry in the SAME
// local transaction, guaranteeing (via do_drain_and_push's ascending-id push
// order) that the payments row exists remotely before the delta that depends
// on it -- exactly mirroring do_adjust_stock's stock_movements-before-
// stock_delta ordering.
async fn push_payment_upsert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let id = payload["id"].as_str().ok_or_else(|| "payments payload missing id".to_string())?;
    let customer_id = payload["customerId"].as_str().ok_or_else(|| "payments payload missing customerId".to_string())?;
    let sale_id = payload["saleId"].as_str();
    let amount_cents = payload["amountCents"].as_i64().ok_or_else(|| "payments payload missing amountCents".to_string())?;
    let method = payload["method"].as_str().ok_or_else(|| "payments payload missing method".to_string())?;
    let date = payload["date"].as_str().ok_or_else(|| "payments payload missing date".to_string())?;
    let received_by = payload["receivedBy"].as_str().ok_or_else(|| "payments payload missing receivedBy".to_string())?;

    sqlx::query(
        "INSERT INTO payments (id, customer_id, sale_id, amount_cents, method, date, received_by)
         VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6::timestamptz, $7::uuid)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(customer_id)
    .bind(sale_id)
    .bind(amount_cents as i32)
    .bind(method)
    .bind(date)
    .bind(received_by)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

// Reuses push_stock_delta's CURRENT (post-idempotency-hardening) two-CTE
// pattern directly, not the simpler single-statement shape this function was
// originally drafted with: a data-modifying WITH clause in Postgres always
// executes exactly once, so a bare `UPDATE customers ... WHERE ... EXISTS
// (SELECT 1 FROM marked)` would still permanently flip `applied_to_balance`
// to true even if the outer UPDATE matched zero customer rows, silently and
// permanently losing that delta. Instead this wraps BOTH the marking UPDATE
// and the customers UPDATE in CTEs with RETURNING, counts each in Rust, and
// treats "marked exactly one row this call, but the customers UPDATE
// affected zero rows" as a loud Err rather than a silent Ok -- exactly
// mirroring push_stock_delta's marked/updated-count logic (see that
// function's comments for the full reasoning) with
// payments-or-sales/customers/applied_to_balance/balance_cents in place of
// stock_movements/products/applied_to_stock/stock_qty.
//
// Task 5: two possible idempotency marker sources now feed this SAME
// customers.balance_cents update -- a payment (do_receive_payment, Phase 2b)
// or a sale (do_commit_sale, Task 3) -- because both commands can leave a
// customer with an unpaid balance and both enqueue a "customers"/
// "balance_delta" outbox entry to apply it. Each has its own marker
// column/table (payments.applied_to_balance / sales.applied_to_balance,
// see migrations/postgres/0006_customers.sql and 0007_sales.sql) since they
// are independent one-shot ledgers for independent rows -- a sale and a
// payment can never share a marker id. Exactly one of paymentId/saleId must
// be present in the payload; do_receive_payment only ever sets paymentId and
// do_commit_sale only ever sets saleId (see that function's comments in
// commands/sales.rs), so a payload carrying both or neither indicates a bug
// upstream and must fail loudly rather than guess.
async fn push_balance_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let customer_id = payload["customerId"].as_str().ok_or_else(|| "balance_delta payload missing customerId".to_string())?;
    let delta = payload["delta"].as_i64().ok_or_else(|| "balance_delta payload missing delta".to_string())?;

    let payment_id = payload["paymentId"].as_str();
    let sale_id = payload["saleId"].as_str();
    let (marker_table, marker_id): (&str, &str) = match (payment_id, sale_id) {
        (Some(p), None) => ("payments", p),
        (None, Some(s)) => ("sales", s),
        (Some(_), Some(_)) => {
            return Err("balance_delta payload has both paymentId and saleId -- exactly one marker source is required".to_string());
        }
        (None, None) => {
            return Err("balance_delta payload missing both paymentId and saleId -- exactly one marker source is required".to_string());
        }
    };

    let sql = format!(
        "WITH marked AS (
           UPDATE {marker_table} SET applied_to_balance = true
           WHERE id = $1::uuid AND applied_to_balance = false
           RETURNING 1
         ), updated AS (
           UPDATE customers SET balance_cents = balance_cents + $2, updated_at = now()
           WHERE id = $3::uuid AND EXISTS (SELECT 1 FROM marked)
           RETURNING 1
         )
         SELECT (SELECT COUNT(*) FROM marked)::bigint, (SELECT COUNT(*) FROM updated)::bigint"
    );
    let (marked_count, updated_count): (i64, i64) = sqlx::query_as(&sql)
        .bind(marker_id)
        .bind(delta as i32)
        .bind(customer_id)
        .fetch_one(remote)
        .await
        .map_err(|e| e.to_string())?;

    if marked_count == 1 && updated_count == 0 {
        return Err(format!(
            "push_balance_delta: {marker_table} row {marker_id} was marked applied but customer {customer_id} was not \
             found/updated -- delta may be lost, investigate before this marker suppresses any retry"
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

// sale_lines travel nested inside this SAME payload (the "lines" array) and
// are pushed as one unit -- there is no separate sale_lines outbox entry
// (see do_commit_sale, Task 3). A sale is created once and never edited
// after the fact by this codebase, so ON CONFLICT (id) DO NOTHING is
// appropriate, mirroring push_payment_upsert/push_stock_movement_upsert.
//
// Review Fix (Task 5 Important finding): the `sales` INSERT and every
// `sale_lines` INSERT below used to be separate, un-transacted statements
// against `remote` -- a peer device's pull_and_apply, racing in the narrow
// window between the sale row committing and its lines committing, could
// read the sale with zero or partial lines. Because pull_sales only
// re-fetches lines the FIRST time it sees a given sale locally
// (`rows_affected() == 1` on that device's own local insert -- see
// pull_sales below), that peer would never backfill the missing lines on a
// later pull either. Wrapping the sale row and all its lines in one Postgres
// transaction (`remote.begin()` / `.execute(&mut *tx)` / `tx.commit()`,
// mirroring do_commit_sale's own transactional shape in commands/sales.rs)
// guarantees any peer's pull always observes either the complete sale or
// nothing at all. See push_sale_upsert_pushes_the_sale_and_all_its_lines_together below.
async fn push_sale_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let invoice_no = payload["invoiceNo"].as_str().ok_or_else(|| "sales payload missing invoiceNo".to_string())?;
    let sale_type = payload["type"].as_str().ok_or_else(|| "sales payload missing type".to_string())?;
    let customer_id = payload["customerId"].as_str().ok_or_else(|| "sales payload missing customerId".to_string())?;
    let customer_name = payload["customerName"].as_str();
    let invoice_discount_kind = payload["invoiceDiscountKind"].as_str();
    let invoice_discount_value = payload["invoiceDiscountValue"].as_f64();
    let subtotal_cents = payload["subtotalCents"].as_i64().ok_or_else(|| "sales payload missing subtotalCents".to_string())?;
    let line_discount_cents = payload["lineDiscountCents"].as_i64().ok_or_else(|| "sales payload missing lineDiscountCents".to_string())?;
    let invoice_discount_cents = payload["invoiceDiscountCents"].as_i64().ok_or_else(|| "sales payload missing invoiceDiscountCents".to_string())?;
    let discount_total_cents = payload["discountTotalCents"].as_i64().ok_or_else(|| "sales payload missing discountTotalCents".to_string())?;
    let tax_rate_pct = payload["taxRatePct"].as_f64();
    let tax_cents = payload["taxCents"].as_i64().ok_or_else(|| "sales payload missing taxCents".to_string())?;
    let grand_total_cents = payload["grandTotalCents"].as_i64().ok_or_else(|| "sales payload missing grandTotalCents".to_string())?;
    let paid_cents = payload["paidCents"].as_i64().ok_or_else(|| "sales payload missing paidCents".to_string())?;
    let balance_cents = payload["balanceCents"].as_i64().ok_or_else(|| "sales payload missing balanceCents".to_string())?;
    let payment_method = payload["paymentMethod"].as_str().ok_or_else(|| "sales payload missing paymentMethod".to_string())?;
    let status = payload["status"].as_str().ok_or_else(|| "sales payload missing status".to_string())?;
    let cashier_id = payload["cashierId"].as_str().ok_or_else(|| "sales payload missing cashierId".to_string())?;
    let date = payload["date"].as_str().ok_or_else(|| "sales payload missing date".to_string())?;
    let lines = payload["lines"].as_array().ok_or_else(|| "sales payload missing lines".to_string())?;

    let mut tx = remote.begin().await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO sales (id, invoice_no, type, customer_id, customer_name, invoice_discount_kind,
            invoice_discount_value, subtotal_cents, line_discount_cents, invoice_discount_cents,
            discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, paid_cents, balance_cents,
            payment_method, status, cashier_id, date)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19::uuid, $20::timestamptz)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(entity_id).bind(invoice_no).bind(sale_type).bind(customer_id).bind(customer_name)
    .bind(invoice_discount_kind).bind(invoice_discount_value).bind(subtotal_cents as i32)
    .bind(line_discount_cents as i32).bind(invoice_discount_cents as i32).bind(discount_total_cents as i32)
    .bind(tax_rate_pct).bind(tax_cents as i32).bind(grand_total_cents as i32).bind(paid_cents as i32)
    .bind(balance_cents as i32).bind(payment_method).bind(status).bind(cashier_id).bind(date)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    for l in lines {
        let line_id = l["id"].as_str().ok_or_else(|| "sale line missing id".to_string())?;
        let product_id = l["productId"].as_str().ok_or_else(|| "sale line missing productId".to_string())?;
        let name = l["name"].as_str().ok_or_else(|| "sale line missing name".to_string())?;
        let qty = l["qty"].as_f64().ok_or_else(|| "sale line missing qty".to_string())?;
        let unit_price_cents = l["unitPriceCents"].as_i64().ok_or_else(|| "sale line missing unitPriceCents".to_string())?;
        let unit_cost_cents = l["unitCostCents"].as_i64().ok_or_else(|| "sale line missing unitCostCents".to_string())?;
        let discount_kind = l["discountKind"].as_str();
        let discount_value = l["discountValue"].as_f64();

        sqlx::query(
            "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents,
                                      discount_kind, discount_value)
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(line_id).bind(entity_id).bind(product_id).bind(name).bind(qty)
        .bind(unit_price_cents as i32).bind(unit_cost_cents as i32).bind(discount_kind).bind(discount_value)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

// Idempotency marker: sales.applied_to_summary. UNLIKE push_stock_delta/
// push_balance_delta's single-statement `WITH marked AS (...), updated AS
// (...)` CTE (which can atomically prove "marked but not updated" inside one
// statement because there's exactly one thing being updated), this function
// has THREE separate tables to increment (summaries, summary_by_cashier, one
// row per product line in summary_by_product) -- too many statements to
// express as one CTE cleanly. Instead it opens a Postgres transaction FIRST,
// does the marking UPDATE inside that same transaction, and only proceeds to
// the three increments (also inside that transaction) if the marker actually
// flipped. If anything fails anywhere in between -- the marking UPDATE, any
// of the three increments, or the final commit -- the WHOLE transaction rolls
// back, including the marker itself. This is the fix for the final-review
// Important finding: the previous version ran the marking UPDATE directly
// against `remote` (auto-committing immediately as its own standalone
// transaction) and only opened `remote.begin()` afterward for the three
// increments -- so a crash/error between those two steps left the marker
// durably `true` in Postgres with NONE of the three increments applied, and a
// retry would then see `marked_count == 0` and silently no-op forever,
// permanently losing that sale's contribution to the day's totals. See
// push_summary_delta_rolls_back_the_marker_when_an_increment_fails below.
async fn push_summary_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
    let date_key = payload["dateKey"].as_str().ok_or_else(|| "summary_delta payload missing dateKey".to_string())?;
    let sale_id = payload["saleId"].as_str().ok_or_else(|| "summary_delta payload missing saleId".to_string())?;
    let sales_count_delta = payload["salesCountDelta"].as_i64().ok_or_else(|| "summary_delta payload missing salesCountDelta".to_string())?;
    let revenue_cents_delta = payload["revenueCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing revenueCentsDelta".to_string())?;
    let net_cents_delta = payload["netCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing netCentsDelta".to_string())?;
    let cost_cents_delta = payload["costCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing costCentsDelta".to_string())?;
    let profit_cents_delta = payload["profitCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing profitCentsDelta".to_string())?;
    let discount_cents_delta = payload["discountCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing discountCentsDelta".to_string())?;
    let tax_cents_delta = payload["taxCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing taxCentsDelta".to_string())?;
    let cashier_id = payload["cashierId"].as_str().ok_or_else(|| "summary_delta payload missing cashierId".to_string())?;
    let cashier_count_delta = payload["cashierCountDelta"].as_i64().ok_or_else(|| "summary_delta payload missing cashierCountDelta".to_string())?;
    let cashier_revenue_cents_delta = payload["cashierRevenueCentsDelta"].as_i64().ok_or_else(|| "summary_delta payload missing cashierRevenueCentsDelta".to_string())?;
    let products = payload["products"].as_array().ok_or_else(|| "summary_delta payload missing products".to_string())?;

    let mut tx = remote.begin().await.map_err(|e| e.to_string())?;

    let (marked_count,): (i64,) = sqlx::query_as(
        "WITH marked AS (
           UPDATE sales SET applied_to_summary = true
           WHERE id = $1::uuid AND applied_to_summary = false
           RETURNING 1
         )
         SELECT (SELECT COUNT(*) FROM marked)::bigint",
    )
    .bind(sale_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    if marked_count == 0 {
        tx.rollback().await.map_err(|e| e.to_string())?;
        return Ok(()); // already applied -- safe no-op, marker check ran in the same tx we're now discarding
    }

    sqlx::query(
        "INSERT INTO summaries (date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (date_key) DO UPDATE SET
           sales_count = summaries.sales_count + excluded.sales_count,
           revenue_cents = summaries.revenue_cents + excluded.revenue_cents,
           net_cents = summaries.net_cents + excluded.net_cents,
           cost_cents = summaries.cost_cents + excluded.cost_cents,
           profit_cents = summaries.profit_cents + excluded.profit_cents,
           discount_cents = summaries.discount_cents + excluded.discount_cents,
           tax_cents = summaries.tax_cents + excluded.tax_cents",
    )
    .bind(date_key).bind(sales_count_delta as i32).bind(revenue_cents_delta as i32).bind(net_cents_delta as i32)
    .bind(cost_cents_delta as i32).bind(profit_cents_delta as i32).bind(discount_cents_delta as i32).bind(tax_cents_delta as i32)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO summary_by_cashier (date_key, cashier_id, count, revenue_cents)
         VALUES ($1, $2::uuid, $3, $4)
         ON CONFLICT (date_key, cashier_id) DO UPDATE SET
           count = summary_by_cashier.count + excluded.count,
           revenue_cents = summary_by_cashier.revenue_cents + excluded.revenue_cents",
    )
    .bind(date_key).bind(cashier_id).bind(cashier_count_delta as i32).bind(cashier_revenue_cents_delta as i32)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;

    for p in products {
        let product_id = p["productId"].as_str().ok_or_else(|| "summary_delta product missing productId".to_string())?;
        let name = p["name"].as_str().ok_or_else(|| "summary_delta product missing name".to_string())?;
        let qty_delta = p["qtyDelta"].as_f64().ok_or_else(|| "summary_delta product missing qtyDelta".to_string())?;
        let revenue_cents_delta = p["revenueCentsDelta"].as_i64().ok_or_else(|| "summary_delta product missing revenueCentsDelta".to_string())?;

        sqlx::query(
            "INSERT INTO summary_by_product (date_key, product_id, name, qty, revenue_cents)
             VALUES ($1, $2::uuid, $3, $4, $5)
             ON CONFLICT (date_key, product_id) DO UPDATE SET
               qty = summary_by_product.qty + excluded.qty,
               revenue_cents = summary_by_product.revenue_cents + excluded.revenue_cents",
        )
        .bind(date_key).bind(product_id).bind(name).bind(qty_delta).bind(revenue_cents_delta as i32)
        .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

// Pulls categories changed since the local cursor and upserts them locally
// (last-write-wins by updated_at), then advances the cursor.
//
// CRITICAL FIX 2: last-write-wins used to compare `updated_at::text` (Postgres's
// own text rendering, e.g. "2026-07-30 12:53:59.229378+00") against the
// locally-stored RFC3339 string (e.g. "2026-07-30T12:53:58.207273500+00:00")
// as plain STRINGS in the SQLite upsert's WHERE guard. Because these are two
// different lexical formats (space vs 'T', no colon in the offset), that
// comparison was not equivalent to a real timestamp comparison -- a remote
// update on the same calendar date could never win, and since `applied` was
// incremented and the cursor advanced regardless, a dropped update was lost
// permanently, not retried. This version parses both sides into real
// `chrono::DateTime<Utc>` values and compares those in Rust instead.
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
    total_applied += pull_categories(local, remote).await?;
    total_applied += pull_products(local, remote).await?;
    total_applied += pull_stock_movements(local, remote).await?;
    total_applied += pull_customers(local, remote).await?;
    total_applied += pull_ledger(local, remote).await?;
    total_applied += pull_sales(local, remote).await?;
    total_applied += pull_summaries(local, remote).await?;
    total_applied += pull_suppliers(local, remote).await?;
    total_applied += pull_purchases(local, remote).await?;
    total_applied += pull_users(local, remote).await?;
    total_applied += pull_business_settings(local, remote).await?;
    total_applied += pull_invoicing_settings(local, remote).await?;
    Ok(total_applied)
}

async fn pull_categories(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SYNC_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    // A cursor that fails to parse (e.g. one written by an older app version
    // in a different timestamp format -- this exact scenario was reproduced
    // during this pass: an earlier build stored Postgres's own text-rendered
    // "2026-07-30 12:26:31.828006+00" instead of RFC3339) must not hard-fail
    // sync forever. Fall back to a full resync from the epoch instead --
    // consistent with this whole fix pass's theme of failing loudly for NEW
    // corruption but recovering gracefully from already-stale stored state.
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_and_apply: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<(String, String, i32, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id::text, name, sort_order, active, updated_at FROM categories WHERE updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    // Tracks "how far into Postgres's history have we looked" -- advances for
    // every row considered, independent of whether it actually won locally,
    // so a locally-superseding remote row is still marked as seen and isn't
    // re-pulled forever.
    let mut latest = since;
    for (id, name, sort_order, active, updated_at) in &rows {
        if *updated_at > latest {
            latest = *updated_at;
        }

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM categories WHERE id = ?")
            .bind(id)
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        // A local row whose stored updated_at fails to parse (e.g. one
        // written by the pre-Critical-Fix-2 code, which round-tripped
        // Postgres's own text format instead of RFC3339 on every fresh
        // insert from a pull -- not just on the cursor, which was the first
        // instance of this bug class found and fixed) must not hard-fail
        // sync forever, the same way an unparseable cursor mustn't. Treat it
        // as infinitely old so the remote row always wins and rewrites it in
        // RFC3339, self-healing the poisoned row on the very next sync.
        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => *updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_and_apply: local row {id} has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal"
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, sort_order = excluded.sort_order,
               active = excluded.active, updated_at = excluded.updated_at",
        )
        .bind(id)
        .bind(name)
        .bind(*sort_order as i64)
        .bind(*active)
        .bind(updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        // Only rows that were ACTUALLY written locally (i.e. were newer)
        // count as applied -- not every row considered.
        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SYNC_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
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
async fn pull_products(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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
async fn pull_stock_movements(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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
// updates an existing entry -- mirrors pull_stock_movements exactly), so this
// is insert-if-absent, no last-write-wins, `date` as the cursor field.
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

        // Insert-if-absent, never an update -- an audit trail row is never
        // edited after creation, so there is nothing to reconcile beyond
        // "do we already have this id locally".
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

#[derive(Debug, sqlx::FromRow)]
struct SaleLinePullRow {
    id: String,
    sale_id: String,
    product_id: String,
    name: String,
    qty: f64,
    unit_price_cents: i32,
    unit_cost_cents: i32,
    discount_kind: Option<String>,
    discount_value: Option<f64>,
}

#[derive(Debug, sqlx::FromRow)]
struct SalePullRow {
    id: String,
    invoice_no: String,
    #[sqlx(rename = "type")]
    sale_type: String,
    customer_id: Option<String>,
    customer_name: Option<String>,
    invoice_discount_kind: Option<String>,
    invoice_discount_value: Option<f64>,
    subtotal_cents: i32,
    line_discount_cents: i32,
    invoice_discount_cents: i32,
    discount_total_cents: i32,
    tax_rate_pct: Option<f64>,
    tax_cents: i32,
    grand_total_cents: i32,
    paid_cents: i32,
    balance_cents: i32,
    payment_method: String,
    status: String,
    cashier_id: String,
    date: DateTime<Utc>,
}

// Sales are append-only and immutable once written (nothing in this codebase
// ever updates an existing sale, mirroring stock_movements/ledger/payments),
// so this is insert-if-absent, no last-write-wins, `date` as the cursor
// field -- same shape as pull_ledger/pull_stock_movements. Lines are pulled
// alongside their parent sale in the same pass (a sale and its lines are
// always written/read together, never independently).
//
// Review Fix (Task 5 Important finding): the per-sale `sales` INSERT and its
// `sale_lines` INSERTs below used to be separate, un-transacted (autocommitting)
// statements against `local`. If the process crashed (or a line insert
// errored) between the sale committing and its lines committing, the sale
// would exist locally with no lines -- and because the `rows_affected() == 0`
// check just below only re-fetches lines the FIRST time a sale is inserted
// locally, a retry would see the sale row already present, skip it, and never
// backfill the missing lines, ever. Wrapping each sale's local INSERT and all
// its sale_lines INSERTs in one SQLite transaction (`local.begin()` /
// `.execute(&mut *tx)` / `tx.commit()` per sale) guarantees a sale is only
// ever locally visible together with all of its lines.
async fn pull_sales(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SALES_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_sales: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<SalePullRow> = sqlx::query_as(
        "SELECT id::text, invoice_no, type, customer_id::text, customer_name, invoice_discount_kind,
                invoice_discount_value, subtotal_cents, line_discount_cents, invoice_discount_cents,
                discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, paid_cents, balance_cents,
                payment_method, status, cashier_id::text, date
         FROM sales WHERE date > $1 ORDER BY date",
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
        // short as possible.
        let lines: Vec<SaleLinePullRow> = sqlx::query_as(
            "SELECT id::text, sale_id::text, product_id::text, name, qty, unit_price_cents, unit_cost_cents,
                    discount_kind, discount_value
             FROM sale_lines WHERE sale_id = $1::uuid",
        )
        .bind(&row.id)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;

        let mut tx = local.begin().await.map_err(|e| e.to_string())?;

        let result = sqlx::query(
            "INSERT INTO sales (id, invoice_no, type, customer_id, customer_name, invoice_discount_kind,
                invoice_discount_value, subtotal_cents, line_discount_cents, invoice_discount_cents,
                discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, paid_cents, balance_cents,
                payment_method, status, cashier_id, date)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&row.id).bind(&row.invoice_no).bind(&row.sale_type).bind(&row.customer_id).bind(&row.customer_name)
        .bind(&row.invoice_discount_kind).bind(row.invoice_discount_value).bind(row.subtotal_cents as i64)
        .bind(row.line_discount_cents as i64).bind(row.invoice_discount_cents as i64)
        .bind(row.discount_total_cents as i64).bind(row.tax_rate_pct).bind(row.tax_cents as i64)
        .bind(row.grand_total_cents as i64).bind(row.paid_cents as i64).bind(row.balance_cents as i64)
        .bind(&row.payment_method).bind(&row.status).bind(&row.cashier_id).bind(row.date.to_rfc3339())
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

        if result.rows_affected() == 0 {
            // already have this sale locally (e.g. it's the device that
            // created it) -- nothing to commit, but still release the
            // transaction cleanly rather than leaving it open.
            tx.commit().await.map_err(|e| e.to_string())?;
            continue;
        }
        applied += 1;

        for l in &lines {
            sqlx::query(
                "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents,
                                          discount_kind, discount_value)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO NOTHING",
            )
            .bind(&l.id).bind(&l.sale_id).bind(&l.product_id).bind(&l.name).bind(l.qty)
            .bind(l.unit_price_cents as i64).bind(l.unit_cost_cents as i64).bind(&l.discount_kind).bind(l.discount_value)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
        }

        tx.commit().await.map_err(|e| e.to_string())?;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SALES_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

// UNLIKE every other pull_* in this file, this is not last-write-wins on a
// per-row updated_at, and not append-only insert-if-absent either --
// summaries/summary_by_cashier/summary_by_product are mutable AGGREGATES
// whose current value is already the authoritative total (every write to
// them is itself an increment, never a plain field edit -- see
// push_summary_delta). Pulling one just means overwriting the local row with
// the remote row's current totals verbatim. Cursor is date_key itself (a
// small, sparse space -- at most one row per calendar day), not a timestamp:
// today's row is always re-pulled every sync (cheap, matches the real
// Firestore summaries/{YYMMDD}-doc-per-day design the same way).
async fn pull_summaries(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(SUMMARIES_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since_key = cursor.map(|(v,)| v).unwrap_or_else(|| "000000".to_string());

    #[derive(sqlx::FromRow)]
    struct RemoteSummaryRow {
        date_key: String,
        sales_count: i32,
        revenue_cents: i32,
        net_cents: i32,
        cost_cents: i32,
        profit_cents: i32,
        discount_cents: i32,
        tax_cents: i32,
    }
    let rows: Vec<RemoteSummaryRow> = sqlx::query_as(
        "SELECT date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents
         FROM summaries WHERE date_key >= $1 ORDER BY date_key",
    )
    .bind(&since_key)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest_key = since_key.clone();
    for row in &rows {
        if row.date_key > latest_key {
            latest_key = row.date_key.clone();
        }

        // Cashier/product breakdowns are fetched from remote BEFORE the local
        // transaction opens -- same reasoning as pull_sales's lines fetch:
        // remote is a separate pool/connection from local, so there is
        // nothing to gain by delaying these reads, and it keeps the local
        // transaction as short as possible.
        let cashiers: Vec<(String, i32, i32)> = sqlx::query_as(
            "SELECT cashier_id::text, count, revenue_cents FROM summary_by_cashier WHERE date_key = $1",
        )
        .bind(&row.date_key)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;

        let products: Vec<(String, String, f64, i32)> = sqlx::query_as(
            "SELECT product_id::text, name, qty, revenue_cents FROM summary_by_product WHERE date_key = $1",
        )
        .bind(&row.date_key)
        .fetch_all(remote)
        .await
        .map_err(|e| e.to_string())?;

        // Fix for the final-review Important finding: the `summaries` row
        // insert, the `summary_by_cashier` inserts, and the
        // `summary_by_product` inserts for this one day used to be three
        // separate, un-transacted (autocommitting) statements against
        // `local`. A crash or error partway through could leave a day's
        // summaries row locally with only some (or none) of its breakdown
        // rows written, violating this plan's Global Constraint that every
        // local write touching more than one table happens inside one
        // sqlx::Transaction. Wrapping all of this row's local writes in one
        // SQLite transaction (mirroring pull_sales's per-sale
        // `local.begin()` / `.execute(&mut *tx)` / `tx.commit()` pattern
        // exactly) guarantees a day's summary is only ever locally visible
        // together with all of its breakdown rows.
        let mut tx = local.begin().await.map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO summaries (date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(date_key) DO UPDATE SET
               sales_count = excluded.sales_count, revenue_cents = excluded.revenue_cents,
               net_cents = excluded.net_cents, cost_cents = excluded.cost_cents,
               profit_cents = excluded.profit_cents, discount_cents = excluded.discount_cents,
               tax_cents = excluded.tax_cents",
        )
        .bind(&row.date_key).bind(row.sales_count as i64).bind(row.revenue_cents as i64).bind(row.net_cents as i64)
        .bind(row.cost_cents as i64).bind(row.profit_cents as i64).bind(row.discount_cents as i64).bind(row.tax_cents as i64)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

        for (cashier_id, count, revenue_cents) in cashiers {
            sqlx::query(
                "INSERT INTO summary_by_cashier (date_key, cashier_id, count, revenue_cents) VALUES (?, ?, ?, ?)
                 ON CONFLICT(date_key, cashier_id) DO UPDATE SET count = excluded.count, revenue_cents = excluded.revenue_cents",
            )
            .bind(&row.date_key).bind(&cashier_id).bind(count as i64).bind(revenue_cents as i64)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;
        }

        for (product_id, name, qty, revenue_cents) in products {
            sqlx::query(
                "INSERT INTO summary_by_product (date_key, product_id, name, qty, revenue_cents) VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(date_key, product_id) DO UPDATE SET name = excluded.name, qty = excluded.qty, revenue_cents = excluded.revenue_cents",
            )
            .bind(&row.date_key).bind(&product_id).bind(&name).bind(qty).bind(revenue_cents as i64)
            .execute(&mut *tx).await.map_err(|e| e.to_string())?;
        }

        tx.commit().await.map_err(|e| e.to_string())?;

        applied += 1;
    }

    // Clamp the cursor to never advance past today's local date key (Minor
    // finding from the final review): without this, one device's briefly
    // skewed clock could write a future-dated `date_key` row remotely, and
    // every OTHER device's cursor would then jump straight past it on their
    // next pull (since the cursor is just "max date_key seen"), permanently
    // stranding that day's real data on those other devices -- they would
    // never again pull anything with a date_key <= the skewed one. Clamping
    // means a future-dated row still gets pulled and applied (it's still
    // >= since_key), but the cursor written back never exceeds what THIS
    // device considers "today", so no legitimate day gets skipped.
    let today_key = crate::commands::sales::today_local_date_key();
    if latest_key > today_key {
        latest_key = today_key;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(SUMMARIES_CURSOR_KEY)
        .bind(&latest_key)
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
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
    use crate::commands::categories::do_create_category;
    use crate::db::test_helpers::setup_test_db;
    use sqlx::postgres::PgPoolOptions;
    use std::sync::OnceLock;
    use tokio::sync::Mutex as AsyncMutex;

    // Both tests below read/write the WHOLE remote `categories` table (a
    // full-table pull is the point of do_pull_and_apply), against the same
    // shared dev Postgres database used by db.rs/auth.rs's Postgres tests.
    // Cargo runs tests in parallel by default, so without this lock the two
    // tests race: one test's row can appear in the other's full-table pull
    // before its own cleanup runs. This mutex serializes just these two
    // tests; it does not change do_pull_and_apply's real (correct) semantics.
    fn categories_test_lock() -> &'static AsyncMutex<()> {
        static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| AsyncMutex::new(()))
    }

    async fn test_remote_pool() -> PgPool {
        let _ = dotenvy::dotenv();
        let database_url = std::env::var("DATABASE_URL").expect(
            "DATABASE_URL must be set for Postgres-touching tests — copy src-tauri/.env.example to src-tauri/.env and fill in your local credentials",
        );
        PgPoolOptions::new().max_connections(2).connect(&database_url).await.expect("connect to dev postgres")
    }

    async fn cleanup_categories(pool: &PgPool) {
        sqlx::query("DELETE FROM categories").execute(pool).await.unwrap();
    }

    // summary_by_product REFERENCES products(id), summary_by_cashier REFERENCES
    // users(id), and both REFERENCE summaries(date_key) -- Task 4's
    // push_summary_delta/pull_summaries are the first code to actually write
    // real rows into these three tables remotely, so any cleanup helper that
    // deletes products or users must clear these children first (children
    // deleted before summaries itself, to satisfy summaries' own FK).
    async fn cleanup_summaries(pool: &PgPool) {
        sqlx::query("DELETE FROM summary_by_product").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM summary_by_cashier").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM summaries").execute(pool).await.unwrap();
    }

    async fn cleanup_products(pool: &PgPool) {
        cleanup_summaries(pool).await;
        sqlx::query("DELETE FROM stock_movements").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM products").execute(pool).await.unwrap();
    }

    async fn cleanup_customers(pool: &PgPool) {
        sqlx::query("DELETE FROM ledger").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM payments").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM customers").execute(pool).await.unwrap();
    }

    // sale_lines references sales (and both reference customers/products), so
    // this must run BEFORE cleanup_customers/cleanup_products in any test that
    // uses all three.
    async fn cleanup_sales(pool: &PgPool) {
        sqlx::query("DELETE FROM sale_lines").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM sales").execute(pool).await.unwrap();
    }

    async fn cleanup_suppliers(pool: &PgPool) {
        sqlx::query("DELETE FROM suppliers").execute(pool).await.unwrap();
    }

    // purchase_lines references purchases (and both reference suppliers/
    // products), so this must run BEFORE cleanup_suppliers/cleanup_products in
    // any test that uses all three -- mirrors cleanup_sales's ordering note.
    async fn cleanup_purchases(pool: &PgPool) {
        sqlx::query("DELETE FROM purchase_lines").execute(pool).await.unwrap();
        sqlx::query("DELETE FROM purchases").execute(pool).await.unwrap();
    }

    // stock_movements.by REFERENCES users(id), so any test that inserts a
    // real remote stock_movements row (needed now that push_stock_delta
    // requires a matching movement row to mark as applied) needs a real user
    // row to satisfy that FK.
    async fn insert_test_user(pool: &PgPool, username: &str) -> String {
        // Self-cleaning: a prior test run that panicked before reaching its own
        // cleanup can leave a stale row behind. Delete any leftover row for this
        // username first so re-runs don't fail on a unique-constraint violation
        // that masks the real assertion failure. cleanup_summaries first: a
        // stale user can be referenced by a stale summary_by_cashier row (see
        // cleanup_summaries' comment above), which would otherwise block this
        // delete with the same kind of FK violation.
        cleanup_summaries(pool).await;
        sqlx::query("DELETE FROM users WHERE username = $1").bind(username).execute(pool).await.unwrap();
        let (id,): (String,) = sqlx::query_as(
            "INSERT INTO users (username, pin_hash, name, role, active) VALUES ($1, 'x', 'Test User', 'admin', true)
             RETURNING id::text",
        )
        .bind(username)
        .fetch_one(pool)
        .await
        .unwrap();
        id
    }

    async fn cleanup_user(pool: &PgPool, id: &str) {
        cleanup_summaries(pool).await;
        sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(id).execute(pool).await.unwrap();
    }

    async fn cleanup_business_settings(pool: &PgPool) {
        sqlx::query("DELETE FROM business_settings").execute(pool).await.unwrap();
    }

    async fn cleanup_invoicing_settings(pool: &PgPool) {
        sqlx::query("DELETE FROM invoicing_settings").execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn drain_and_push_sends_a_pending_category_to_postgres_and_clears_the_outbox() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;
        do_create_category(&local, "Beverages".to_string(), 1).await.unwrap();

        let pushed = do_drain_and_push(&local, &remote).await.unwrap();

        assert_eq!(pushed, 1);
        let (remaining,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
        assert_eq!(remaining, 0);
        let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM categories WHERE name = 'Beverages'")
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_count, 1);
        cleanup_categories(&remote).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_category_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;
        sqlx::query("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3)")
            .bind("Snacks")
            .bind(3)
            .bind(true)
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert_eq!(applied, 1);
        let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE name = 'Snacks'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(name, "Snacks");
        cleanup_categories(&remote).await;
    }

    // Regression test for CRITICAL FIX 1: do_deactivate_category used to enqueue
    // a partial payload ({id, active, updatedAt} -- no name/sortOrder), and
    // do_drain_and_push used to silently default missing fields to "" / 0 via
    // .unwrap_or_default(), so deactivating a category would wipe its name and
    // sort_order in the shared Postgres row. This asserts a create-then-deactivate
    // round trip preserves name/sort_order in Postgres and only flips `active`.
    #[tokio::test]
    async fn deactivate_then_drain_preserves_name_and_sort_order_in_postgres() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;

        let created = do_create_category(&local, "Frozen Foods".to_string(), 7).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        crate::commands::categories::do_deactivate_category(&local, created.id.clone()).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        let (name, sort_order, active): (String, i32, bool) = sqlx::query_as(
            "SELECT name, sort_order, active FROM categories WHERE id = $1::uuid",
        )
        .bind(&created.id)
        .fetch_one(&remote)
        .await
        .unwrap();

        assert_eq!(name, "Frozen Foods", "name must survive a deactivate, not get wiped to empty string");
        assert_eq!(sort_order, 7, "sort_order must survive a deactivate, not get wiped to zero");
        assert!(!active, "active must be flipped to false by the deactivate");

        cleanup_categories(&remote).await;
    }

    // Regression test for CRITICAL FIX 2: do_pull_and_apply used to compare
    // Postgres's `updated_at::text` (Postgres's own text rendering, e.g.
    // "2026-07-30 12:53:59.229378+00") against locally-stored RFC3339 text
    // (e.g. "2026-07-30T12:53:58.207273500+00:00") as plain STRINGS in the
    // SQLite upsert's WHERE guard. Because ' ' (0x20) sorts before 'T' (0x54),
    // a remote row on the same calendar date always lost that string
    // comparison regardless of which was chronologically newer -- so a
    // genuinely newer remote update was silently dropped and the row's local
    // copy never got updated (with no error and no retry, since the cursor
    // still advanced). This test makes a remote update strictly newer (by a
    // full second, via a raw SQL bump) than the local copy and asserts it
    // wins.
    #[tokio::test]
    async fn pull_and_apply_lets_a_genuinely_newer_remote_update_win() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;

        let created = do_create_category(&local, "Original Name".to_string(), 1).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        // Bump the remote row's updated_at strictly into the future (a full
        // second ahead) and change its name, so this is unambiguously the
        // "genuinely newer" remote update the last-write-wins logic must
        // accept.
        sqlx::query("UPDATE categories SET name = $1, updated_at = updated_at + interval '1 second' WHERE id = $2::uuid")
            .bind("Updated From Postgres")
            .bind(&created.id)
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert_eq!(applied, 1, "the genuinely newer remote row must be counted as applied");
        let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE id = ?")
            .bind(&created.id)
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(
            name, "Updated From Postgres",
            "a remote update that is genuinely newer (by real timestamp comparison) must win locally, \
             even when its Postgres-formatted timestamp text would lexically compare as NOT newer"
        );

        cleanup_categories(&remote).await;
    }

    // Regression test found live, after Critical Fix 2 landed: an app instance
    // that had run the OLD (pre-fix) code at some point can have a
    // `sync_state` cursor stored in Postgres's own text format (e.g.
    // "2026-07-30 12:26:31.828006+00") rather than RFC3339, since the old
    // code round-tripped whatever text format it happened to fetch. The new
    // strict `DateTime::parse_from_rfc3339` correctly rejects that as
    // unparseable -- but doing so as a hard `Err` broke sync permanently on
    // every single tick for any install that had ever run the old code, since
    // the malformed value never gets overwritten by a failing call. This
    // asserts a malformed stored cursor is treated as "unknown, do a full
    // resync" instead.
    #[tokio::test]
    async fn pull_and_apply_recovers_from_a_malformed_stored_cursor_instead_of_failing_forever() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;

        sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?)")
            .bind(SYNC_CURSOR_KEY)
            .bind("2026-07-30 12:26:31.828006+00") // Postgres's own text format, not RFC3339
            .execute(&local)
            .await
            .unwrap();
        sqlx::query("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3)")
            .bind("Recovered")
            .bind(1)
            .bind(true)
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert_eq!(applied, 1, "a malformed cursor must trigger a full resync, not an error");
        let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE name = 'Recovered'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(name, "Recovered");

        cleanup_categories(&remote).await;
    }

    // Regression test found by an independent re-review: the cursor fix
    // above closed one instance of "unparseable stored timestamp hard-fails
    // sync forever", but a LOCAL ROW's own `updated_at` (not just the
    // cursor) can carry the same pre-Critical-Fix-2 legacy format -- every
    // fresh local INSERT performed by the OLD do_pull_and_apply wrote
    // whatever raw text it fetched from Postgres, not RFC3339. This asserts
    // pulling a remote update for a row whose LOCAL copy has a malformed
    // updated_at self-heals (the remote row wins and gets rewritten in
    // RFC3339) instead of hard-failing.
    #[tokio::test]
    async fn pull_and_apply_recovers_from_a_malformed_local_row_timestamp_instead_of_failing_forever() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_categories(&remote).await;

        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES (?, ?, ?, ?, ?)")
            .bind(&id)
            .bind("Poisoned Local Row")
            .bind(1)
            .bind(true)
            .bind("2026-07-30 12:26:31.828006+00") // Postgres's own text format, not RFC3339
            .execute(&local)
            .await
            .unwrap();
        sqlx::query("INSERT INTO categories (id, name, sort_order, active) VALUES ($1::uuid, $2, $3, $4)")
            .bind(&id)
            .bind("Healed From Remote")
            .bind(2)
            .bind(true)
            .execute(&remote)
            .await
            .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert_eq!(applied, 1, "a malformed local row timestamp must let the remote row win, not error");
        let (name, updated_at): (String, String) =
            sqlx::query_as("SELECT name, updated_at FROM categories WHERE id = ?")
                .bind(&id)
                .fetch_one(&local)
                .await
                .unwrap();
        assert_eq!(name, "Healed From Remote");
        assert!(
            chrono::DateTime::parse_from_rfc3339(&updated_at).is_ok(),
            "the row's updated_at must be rewritten in valid RFC3339 after self-healing, got {updated_at:?}"
        );

        cleanup_categories(&remote).await;
    }

    // The direct proof that delta-based stock sync is actually safe under
    // concurrency, not just an assertion that the code compiles -- two
    // independent local outboxes (simulating two devices) each push their own
    // stock delta for the SAME remote product, and both must land, regardless
    // of push order. See the Phase 2a design spec §4/§7.
    #[tokio::test]
    async fn two_devices_pushing_stock_deltas_for_the_same_product_both_land() {
        let _guard = categories_test_lock().lock().await;
        let remote = test_remote_pool().await;
        cleanup_products(&remote).await;

        let category_id: (String,) = sqlx::query_as(
            "INSERT INTO categories (name, sort_order, active) VALUES ('Test Category For Stock Sync', 1, true) RETURNING id::text",
        )
        .fetch_one(&remote)
        .await
        .unwrap();

        let product_id: (String,) = sqlx::query_as(
            "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active)
             VALUES ('Shared Product', 'SKU-SHARED', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
             RETURNING id::text",
        )
        .bind(&category_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();
        let product_id = product_id.0;

        // push_stock_delta now requires a real, matching stock_movements row
        // (movementId) to mark as applied -- see final-review IMPORTANT FIX
        // 7 -- so each device needs its OWN movement row inserted remotely
        // first, matching what do_adjust_stock would really produce.
        let user_id = insert_test_user(&remote, "stock-sync-test-a@example.com").await;

        let movement_a: (String,) = sqlx::query_as(
            "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
             VALUES ($1::uuid, 'adjustment', -3, 'Device A', now(), $2::uuid) RETURNING id::text",
        )
        .bind(&product_id)
        .bind(&user_id)
        .fetch_one(&remote)
        .await
        .unwrap();

        let movement_b: (String,) = sqlx::query_as(
            "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
             VALUES ($1::uuid, 'adjustment', -5, 'Device B', now(), $2::uuid) RETURNING id::text",
        )
        .bind(&product_id)
        .bind(&user_id)
        .fetch_one(&remote)
        .await
        .unwrap();

        let device_a = crate::db::test_helpers::setup_test_db().await;
        let mut tx_a = device_a.begin().await.unwrap();
        enqueue_outbox_tx(
            &mut tx_a, "products", "stock_delta", &product_id,
            &serde_json::json!({ "productId": product_id, "delta": -3, "movementId": movement_a.0 }),
        ).await.unwrap();
        tx_a.commit().await.unwrap();

        let device_b = crate::db::test_helpers::setup_test_db().await;
        let mut tx_b = device_b.begin().await.unwrap();
        enqueue_outbox_tx(
            &mut tx_b, "products", "stock_delta", &product_id,
            &serde_json::json!({ "productId": product_id, "delta": -5, "movementId": movement_b.0 }),
        ).await.unwrap();
        tx_b.commit().await.unwrap();

        // Push B first, then A -- order must not matter.
        do_drain_and_push(&device_b, &remote).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        let (final_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
            .bind(&product_id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(final_stock, 2.0, "10 - 3 - 5 = 2, regardless of which device's push landed first");

        // cleanup_products (deletes stock_movements then products) MUST run
        // before deleting the category: products.category_id REFERENCES
        // categories(id) with no ON DELETE CASCADE, so deleting the category
        // first would violate that FK while the product still exists.
        cleanup_products(&remote).await;
        sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
        cleanup_user(&remote, &user_id).await;
    }

    // Regression test for final-review IMPORTANT FIX 7: if the app crashes
    // (or the local `DELETE FROM outbox` fails) after a stock_delta's remote
    // increment has already committed but before the local outbox row is
    // deleted, the next sync retry used to re-apply the SAME delta again,
    // silently corrupting the stock total. This simulates exactly that
    // scenario -- "the local outbox entry was never deleted" -- by invoking
    // push_stock_delta directly twice with the same payload, and asserts the
    // delta is reflected exactly once.
    #[tokio::test]
    async fn push_stock_delta_is_idempotent_under_outbox_redelivery() {
        let _guard = categories_test_lock().lock().await;
        let remote = test_remote_pool().await;
        cleanup_products(&remote).await;

        let category_id: (String,) = sqlx::query_as(
            "INSERT INTO categories (name, sort_order, active) VALUES ('Idempotency Test Category', 1, true) RETURNING id::text",
        )
        .fetch_one(&remote)
        .await
        .unwrap();

        let product_id: (String,) = sqlx::query_as(
            "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active)
             VALUES ('Idempotency Product', 'SKU-IDEMPOTENT', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
             RETURNING id::text",
        )
        .bind(&category_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();
        let product_id = product_id.0;

        let user_id = insert_test_user(&remote, "stock-sync-idempotency-test@example.com").await;

        let movement_id: (String,) = sqlx::query_as(
            "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
             VALUES ($1::uuid, 'adjustment', 5, 'Idempotency test', now(), $2::uuid) RETURNING id::text",
        )
        .bind(&product_id)
        .bind(&user_id)
        .fetch_one(&remote)
        .await
        .unwrap();

        let payload = serde_json::json!({ "productId": product_id, "delta": 5, "movementId": movement_id.0 });

        // Re-deliver the SAME payload twice, exactly as a crash-then-retry
        // would, without deleting anything in between.
        push_stock_delta(&remote, &payload).await.unwrap();
        push_stock_delta(&remote, &payload).await.unwrap();

        let (final_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
            .bind(&product_id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(final_stock, 15.0, "10 + 5 applied exactly ONCE despite the delta being pushed twice");

        let (applied,): (bool,) = sqlx::query_as("SELECT applied_to_stock FROM stock_movements WHERE id = $1::uuid")
            .bind(&movement_id.0)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert!(applied, "the movement must be marked applied_to_stock after its first successful push");

        cleanup_products(&remote).await;
        sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
        cleanup_user(&remote, &user_id).await;
    }

    // Regression test for re-review finding I1: any stock_delta outbox row
    // enqueued by code that predates this idempotency mechanism only ever
    // carried {productId, delta} -- no movementId at all -- and
    // do_drain_and_push stops at the first failure by design, so a single
    // pending legacy entry would wedge the ENTIRE outbox forever if
    // push_stock_delta simply hard-required movementId. This asserts a
    // payload missing movementId does NOT error, and instead falls back to
    // the old plain (non-idempotent) increment for that one entry.
    #[tokio::test]
    async fn push_stock_delta_falls_back_for_a_legacy_payload_missing_movement_id() {
        let _guard = categories_test_lock().lock().await;
        let remote = test_remote_pool().await;
        cleanup_products(&remote).await;

        let category_id: (String,) = sqlx::query_as(
            "INSERT INTO categories (name, sort_order, active) VALUES ('I1 Legacy Payload Test Category', 1, true) RETURNING id::text",
        )
        .fetch_one(&remote)
        .await
        .unwrap();

        let product_id: (String,) = sqlx::query_as(
            "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active)
             VALUES ('Legacy Payload Product', 'SKU-LEGACY', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
             RETURNING id::text",
        )
        .bind(&category_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();
        let product_id = product_id.0;

        // Exactly the shape the OLD (pre-idempotency-fix) do_adjust_stock
        // enqueued -- no movementId field at all.
        let legacy_payload = serde_json::json!({ "productId": product_id, "delta": 4 });

        let result = push_stock_delta(&remote, &legacy_payload).await;

        assert!(result.is_ok(), "a legacy payload missing movementId must not hard-fail, got: {result:?}");

        let (final_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
            .bind(&product_id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(final_stock, 14.0, "10 + 4 applied via the old non-idempotent fallback path");

        cleanup_products(&remote).await;
        sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    }

    // Regression test for re-review finding I2: the idempotency CTE's
    // `marked` subquery is a data-modifying WITH clause, which Postgres
    // always executes exactly once regardless of whether the primary query's
    // WHERE clause ends up using its result. Before this fix, if the outer
    // products UPDATE matched zero rows, the movement was still marked
    // applied_to_stock = true, silently and permanently losing that delta
    // with no error and no possible retry (the marker would suppress every
    // future attempt too). This asserts push_stock_delta now returns an Err
    // in that case -- loud failure instead of silent loss -- and that
    // applied_to_stock IS still flipped to true even on this error path,
    // exactly as the error message says ("investigate before this movement's
    // marker suppresses any retry", not a claim of automatic recovery).
    //
    // The movement row must reference a REAL product to satisfy
    // stock_movements.product_id's own FK (and Postgres's NO ACTION default
    // means an existing product referenced by a movement can't just be
    // hard-deleted afterward either) -- so "the outer UPDATE naturally
    // matches zero rows" is constructed here by pushing a delta payload whose
    // productId deliberately does NOT match the movement's real product,
    // naming a product id that was never created at all.
    #[tokio::test]
    async fn push_stock_delta_errors_loudly_when_the_product_row_is_not_found() {
        let _guard = categories_test_lock().lock().await;
        let remote = test_remote_pool().await;
        cleanup_products(&remote).await;

        let category_id: (String,) = sqlx::query_as(
            "INSERT INTO categories (name, sort_order, active) VALUES ('I2 Missing Product Test Category', 1, true) RETURNING id::text",
        )
        .fetch_one(&remote)
        .await
        .unwrap();

        let product_id: (String,) = sqlx::query_as(
            "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active)
             VALUES ('I2 Real Product', 'SKU-I2REAL', $1::uuid, 'pcs', 100, 200, 150, 10, 5, true)
             RETURNING id::text",
        )
        .bind(&category_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();

        let user_id = insert_test_user(&remote, "stock-sync-i2-test@example.com").await;

        let movement_id: (String,) = sqlx::query_as(
            "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
             VALUES ($1::uuid, 'adjustment', 5, 'I2 test', now(), $2::uuid) RETURNING id::text",
        )
        .bind(&product_id.0)
        .bind(&user_id)
        .fetch_one(&remote)
        .await
        .unwrap();

        let nonexistent_product_id = uuid::Uuid::new_v4().to_string();
        let payload = serde_json::json!({
            "productId": nonexistent_product_id, "delta": 5, "movementId": movement_id.0
        });

        let result = push_stock_delta(&remote, &payload).await;

        let err = result.expect_err(
            "a movement marked applied but whose product UPDATE affected zero rows must be a loud error, not a silent Ok",
        );
        assert!(err.contains(&movement_id.0), "error should name the movement id, got: {err}");

        let (applied,): (bool,) = sqlx::query_as("SELECT applied_to_stock FROM stock_movements WHERE id = $1::uuid")
            .bind(&movement_id.0)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert!(
            applied,
            "the marker IS still flipped to true even on this error path -- that's exactly why the error \
             message says to investigate before the marker suppresses any retry, not a claim of automatic recovery"
        );

        cleanup_products(&remote).await;
        sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
        cleanup_user(&remote, &user_id).await;
    }

    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_product_into_local_sqlite() {
        let _guard = categories_test_lock().lock().await;
        let local = crate::db::test_helpers::setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_products(&remote).await;

        let category_id: (String,) = sqlx::query_as(
            "INSERT INTO categories (name, sort_order, active) VALUES ('Pull Test Category', 1, true) RETURNING id::text",
        )
        .fetch_one(&remote)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active)
             VALUES ('Remote Only Product', 'SKU-REMOTE', $1::uuid, 'pcs', 100, 200, 150, 5, 1, true)",
        )
        .bind(&category_id.0)
        .execute(&remote)
        .await
        .unwrap();

        let applied = do_pull_and_apply(&local, &remote).await.unwrap();

        assert!(applied >= 1);
        let (name,): (String,) = sqlx::query_as("SELECT name FROM products WHERE name = 'Remote Only Product'")
            .fetch_one(&local)
            .await
            .unwrap();
        assert_eq!(name, "Remote Only Product");

        // Same ordering fix as the stock-delta test above: delete the
        // referencing product before the category it points at.
        cleanup_products(&remote).await;
        sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
    }

    // Proves the fractional-stock migration's Rust plumbing (push_stock_delta's
    // f64 bind into Postgres's now-`double precision` stock_qty, and
    // pull_products's ProductPullRow decoding that same column back as f64)
    // round-trips a genuinely fractional value with no precision loss across
    // the real local Postgres -- not just within SQLite (see
    // adjust_stock_round_trips_a_fractional_quantity_exactly in
    // commands/products.rs for the pure-SQLite half of this proof). f64 and
    // Postgres's double precision are both IEEE 754 double-precision, so a
    // simple decimal test value like 2.5 round-trips exactly.
    #[tokio::test]
    async fn push_stock_delta_and_pull_products_round_trip_a_fractional_quantity_exactly() {
        let _guard = categories_test_lock().lock().await;
        let remote = test_remote_pool().await;
        cleanup_products(&remote).await;

        let category_id: (String,) = sqlx::query_as(
            "INSERT INTO categories (name, sort_order, active) VALUES ('Fractional Round Trip Test Category', 1, true) RETURNING id::text",
        )
        .fetch_one(&remote)
        .await
        .unwrap();

        // Opening stock of 10.25 (e.g. "10.25 kg"), so both the pushed delta
        // AND the resulting total are genuinely fractional.
        let product_id: (String,) = sqlx::query_as(
            "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active)
             VALUES ('Fractional Product', 'SKU-FRACTIONAL', $1::uuid, 'kg', 100, 200, 150, 10.25, 1.5, true)
             RETURNING id::text",
        )
        .bind(&category_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();
        let product_id = product_id.0;

        let user_id = insert_test_user(&remote, "stock-sync-fractional-test@example.com").await;

        let movement_id: (String,) = sqlx::query_as(
            "INSERT INTO stock_movements (product_id, kind, qty_delta, note, date, by)
             VALUES ($1::uuid, 'adjustment', 2.5, 'Fractional restock', now(), $2::uuid) RETURNING id::text",
        )
        .bind(&product_id)
        .bind(&user_id)
        .fetch_one(&remote)
        .await
        .unwrap();

        let payload = serde_json::json!({ "productId": product_id, "delta": 2.5, "movementId": movement_id.0 });
        push_stock_delta(&remote, &payload).await.unwrap();

        let (remote_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
            .bind(&product_id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_stock, 12.75, "10.25 + 2.5 = 12.75 exactly in Postgres after push_stock_delta");

        // Now pull that same product down into a fresh local SQLite db and
        // confirm the fractional value survives pull_products's own
        // decode-as-f64 / bind-as-f64 round trip too.
        let local = crate::db::test_helpers::setup_test_db().await;
        let applied = do_pull_and_apply(&local, &remote).await.unwrap();
        assert!(applied >= 1);

        let (local_stock, local_threshold): (f64, f64) =
            sqlx::query_as("SELECT stock_qty, low_stock_threshold FROM products WHERE id = ?")
                .bind(&product_id)
                .fetch_one(&local)
                .await
                .unwrap();
        assert_eq!(local_stock, 12.75, "the fractional stock_qty must survive the Postgres -> SQLite pull exactly");
        assert_eq!(local_threshold, 1.5, "the fractional low_stock_threshold must survive the pull exactly");

        cleanup_products(&remote).await;
        sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
        cleanup_user(&remote, &user_id).await;
    }

    #[tokio::test]
    async fn postgres_stock_value_cents_rounds_half_away_from_zero_like_sqlite() {
        // stock_qty = 2.5, cost_price_cents = 101 -> stock_qty * cost_price_cents
        // = 252.5 exactly, landing precisely on a .5-cent rounding boundary.
        // Postgres's double-precision ROUND() uses round-half-to-even and would
        // produce 252 (the nearest even integer); the fix in
        // migrations/postgres/0005_stock_value_cents_rounding.sql casts through
        // `numeric` first, which rounds half-away-from-zero like SQLite's
        // ROUND() -- producing 253. This proves the two databases' independently
        // generated stock_value_cents columns agree on this boundary case.
        let _guard = categories_test_lock().lock().await;
        let remote = test_remote_pool().await;
        cleanup_products(&remote).await;

        let category_id: (String,) = sqlx::query_as(
            "INSERT INTO categories (name, sort_order, active) VALUES ('Rounding Boundary Test Category', 1, true) RETURNING id::text",
        )
        .fetch_one(&remote)
        .await
        .unwrap();

        let (stock_value_cents,): (i32,) = sqlx::query_as(
            "INSERT INTO products (name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                                    wholesale_price_cents, stock_qty, low_stock_threshold, active)
             VALUES ('Rounding Boundary Product', 'SKU-ROUNDING-BOUNDARY', $1::uuid, 'kg', 101, 200, 150, 2.5, 0, true)
             RETURNING stock_value_cents",
        )
        .bind(&category_id.0)
        .fetch_one(&remote)
        .await
        .unwrap();

        assert_eq!(
            stock_value_cents, 253,
            "252.5 cents must round half-away-from-zero to 253, matching SQLite, not half-to-even to 252"
        );

        cleanup_products(&remote).await;
        sqlx::query("DELETE FROM categories WHERE id = $1::uuid").bind(&category_id.0).execute(&remote).await.unwrap();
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

        // balance_cents is Postgres `integer` (int4), not bigint -- decoding
        // as i64 here mismatches sqlx's strict type check (INT8 vs INT4) and
        // errors at runtime, so this uses i32 rather than the brief's literal
        // i64 (see the task report's Deviations section).
        let (final_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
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

        // Same i32-vs-i64 fix as the concurrent-payment test above --
        // balance_cents is Postgres `integer` (int4).
        let (final_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
            .bind(&customer_id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(final_balance, 7500, "10000 - 2500 applied exactly ONCE despite the delta being pushed twice");

        cleanup_customers(&remote).await;
        sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
    }

    // Regression test for the Task 5 review's Important finding: push_balance_delta's
    // own comment says a payload with both paymentId and saleId present "must
    // fail loudly rather than guess", but the original if/else-if chain just
    // silently preferred paymentId whenever both were present, never detecting
    // that case. This proves a payload carrying BOTH markers is rejected --
    // and, since the rejection happens before any query runs (both `.as_str()`
    // reads happen before the match), no `test_remote_pool()` query setup is
    // needed beyond obtaining the pool itself.
    #[tokio::test]
    async fn push_balance_delta_rejects_a_payload_with_both_payment_id_and_sale_id() {
        let remote = test_remote_pool().await;
        let payload = serde_json::json!({
            "customerId": uuid::Uuid::new_v4().to_string(),
            "delta": 100,
            "paymentId": uuid::Uuid::new_v4().to_string(),
            "saleId": uuid::Uuid::new_v4().to_string(),
        });

        let result = push_balance_delta(&remote, &payload).await;

        assert!(result.is_err(), "a payload carrying both markers must be rejected, not silently resolved to one");
    }

    // Genuine end-to-end regression test for the Task 5 Critical finding:
    // every OTHER test in this module either hand-inserts a `payments` row
    // directly into Postgres (two_devices_receiving_payments_for_the_same_customer_both_land,
    // push_balance_delta_is_idempotent_under_outbox_redelivery above) or calls
    // push_balance_delta directly -- both bypass do_receive_payment entirely,
    // masking the exact gap this test catches. This drives the REAL
    // production path (do_create_customer -> do_receive_payment ->
    // do_drain_and_push, nothing hand-inserted into remote `payments`) and
    // asserts the remote customer's balance_cents actually reflects the
    // payment. Before the fix (do_receive_payment enqueuing a "payments"/
    // "upsert" outbox entry, and do_drain_and_push dispatching it via
    // push_payment_upsert), this reproduced the reviewer's exact failure:
    // remote_balance stayed at 10000 (unchanged) and remote_payments was 0,
    // because push_balance_delta's marking UPDATE on payments.applied_to_balance
    // matched zero rows (no matching payments row ever reached Postgres) --
    // indistinguishable from "already applied on a prior run" -- so the delta
    // was silently skipped and the outbox entry deleted as if it had
    // succeeded.
    #[tokio::test]
    async fn receive_payment_end_to_end_drain_actually_updates_the_remote_balance() {
        let _guard = categories_test_lock().lock().await;
        let local = crate::db::test_helpers::setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_customers(&remote).await;

        let user_id = insert_test_user(&remote, "receive-payment-e2e-test@example.com").await;

        let created = crate::commands::customers::do_create_customer(
            &local, "End To End Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        )
        .await
        .unwrap();

        // Push the customer's own "upsert" entry first so the row exists
        // remotely, then seed both the local and remote balance to 10000 --
        // push_customer_upsert deliberately never carries balance_cents (only
        // balance_delta may ever change it), so this mirrors a customer that
        // already has a running balance of 10000 from prior (already-synced)
        // activity.
        do_drain_and_push(&local, &remote).await.unwrap();
        sqlx::query("UPDATE customers SET balance_cents = 10000 WHERE id = ?").bind(&created.id).execute(&local).await.unwrap();
        sqlx::query("UPDATE customers SET balance_cents = 10000 WHERE id = $1::uuid").bind(&created.id).execute(&remote).await.unwrap();

        // The real production call -- NOT a hand-inserted remote `payments`
        // row -- exercising do_receive_payment's outbox-enqueue fix directly.
        crate::commands::customers::do_receive_payment(
            &local, created.id.clone(), 2500, "cash".to_string(), user_id.clone(),
        )
        .await
        .unwrap();

        let pushed = do_drain_and_push(&local, &remote).await.unwrap();
        assert_eq!(pushed, 3, "the payment's payments upsert, ledger upsert, and balance_delta entries must all drain");

        let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
            .bind(&created.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_balance, 7500, "10000 - 2500 must actually land in Postgres, not stay unapplied at 10000");

        let (remote_payments,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM payments WHERE customer_id = $1::uuid")
            .bind(&created.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_payments, 1, "the payments row itself must reach Postgres, not just its downstream ledger/delta effects");

        cleanup_customers(&remote).await;
        sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
    }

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

    // Regression test for the Task 5 review's other Important finding:
    // push_sale_upsert used to issue the `sales` INSERT and each `sale_lines`
    // INSERT as separate, un-transacted statements against `remote`. This
    // drives the real production path (do_commit_sale -> do_drain_and_push,
    // nothing hand-inserted into remote) with a 2-line sale and asserts BOTH
    // the sale row AND all its sale_lines rows land in Postgres. This does not
    // prove atomicity under a genuine race (not practical in a unit test), but
    // it is a real regression test that the now-multi-statement write still
    // produces a complete result end to end.
    #[tokio::test]
    async fn push_sale_upsert_pushes_the_sale_and_all_its_lines_together() {
        let _guard = categories_test_lock().lock().await;
        let local = crate::db::test_helpers::setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_sales(&remote).await;
        cleanup_products(&remote).await;
        cleanup_customers(&remote).await;

        let user_id = insert_test_user(&remote, "sale-line-integrity-test@example.com").await;

        let category = do_create_category(&local, "Line Integrity Category".to_string(), 1).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "Line Integrity Product".to_string(), "SKU-LINE-INTEGRITY".to_string(), category.id.clone(),
            "pcs".to_string(), 300, 500, 400, 5.0, 0.0, user_id.clone(),
        )
        .await
        .unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &local, "Line Integrity Customer".to_string(), "0771111111".to_string(), None, None,
            "retail".to_string(), None,
        )
        .await
        .unwrap();

        // Push the category/product/customer to Postgres first so the sale's
        // and sale_lines' own foreign keys (customer_id, product_id) resolve
        // when the sale itself is pushed below.
        do_drain_and_push(&local, &remote).await.unwrap();

        let input = crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-LINE-INTEGRITY-1".to_string(),
            sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()),
            customer_name: Some(customer.name.clone()),
            lines: vec![
                crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(),
                    name: product.name.clone(),
                    qty: 2.0,
                    unit_price_cents: 1000,
                    unit_cost_cents: 600,
                    discount_kind: None,
                    discount_value: None,
                },
                crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(),
                    name: product.name.clone(),
                    qty: 1.0,
                    unit_price_cents: 500,
                    unit_cost_cents: 300,
                    discount_kind: None,
                    discount_value: None,
                },
            ],
            invoice_discount_kind: None,
            invoice_discount_value: None,
            subtotal_cents: 2500,
            line_discount_cents: 0,
            invoice_discount_cents: 0,
            discount_total_cents: 0,
            tax_rate_pct: None,
            tax_cents: 0,
            grand_total_cents: 2500,
            paid_cents: 2500,
            balance_cents: 0,
            payment_method: "cash".to_string(),
            status: "paid".to_string(),
            cashier_id: user_id.clone(),
        };

        let committed = crate::commands::sales::do_commit_sale(&local, input).await.unwrap();
        assert_eq!(committed.lines.len(), 2);

        do_drain_and_push(&local, &remote).await.unwrap();

        let (remote_sale_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sales WHERE id = $1::uuid")
            .bind(&committed.sale.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_sale_count, 1, "the sale row itself must reach Postgres");

        let (remote_line_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sale_lines WHERE sale_id = $1::uuid")
            .bind(&committed.sale.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_line_count, 2, "both sale_lines rows must reach Postgres alongside the sale, not zero/partial");

        cleanup_sales(&remote).await;
        cleanup_products(&remote).await;
        cleanup_customers(&remote).await;
        sqlx::query("DELETE FROM users WHERE id = $1::uuid").bind(&user_id).execute(&remote).await.unwrap();
    }

    // Regression test for the exact bug class Phase 2b found (Task 5's
    // Critical finding): if do_commit_sale ever stopped enqueueing the
    // "sales"/"upsert" entry BEFORE the "customers"/"balance_delta" entry,
    // push_balance_delta's marking UPDATE against sales.applied_to_balance
    // would match zero rows (indistinguishable from "already applied"), and
    // the customer's remote balance would silently never update. This proves
    // the full drain-and-push path actually updates the remote balance, not
    // just that the local transaction enqueues the right op names (Task 3's
    // unit test already covers that; this proves the PUSH side too).
    #[tokio::test]
    async fn commit_sale_end_to_end_drain_actually_updates_the_remote_balance() {
        // do_create_product's category_id must resolve to a real remote
        // category row (Postgres products.category_id is uuid, FK'd to
        // categories) -- guard against the dedicated category pull-count
        // tests below racing on the shared categories table, matching
        // push_sale_upsert_pushes_the_sale_and_all_its_lines_together's
        // existing precedent for tests that create a category inline.
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "sale-e2e@example.com").await;

        // Seed a category, customer and product locally AND push them
        // remotely first, via the same drain path a real device would use --
        // do_commit_sale's own preflight checks require the customer and
        // product to already exist locally.
        let category = do_create_category(&local, "E2E Category".to_string(), 1).await.unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &local, "E2E Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "E2E Product".to_string(), "SKU-E2E".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-E2E-1".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("E2E Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "E2E Product".to_string(), qty: 2.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 400, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 400,
            paid_cents: 100, balance_cents: 300, payment_method: "credit".to_string(), status: "partial".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        do_drain_and_push(&local, &remote).await.unwrap();

        let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
            .bind(&customer.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_balance, 300, "remote customer balance must reflect the sale's unpaid portion");

        let (remote_stock,): (f64,) = sqlx::query_as("SELECT stock_qty FROM products WHERE id = $1::uuid")
            .bind(&product.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_stock, 48.0, "50 opening stock - 2 sold = 48 remotely too");

        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Two devices each commit an independent sale for the SAME customer
    // (credit balance) while offline, then both sync -- proves the
    // balance_delta's commutative `+= delta` design (not a full-row upsert)
    // means the two devices' deltas land correctly regardless of push order,
    // exactly mirroring the existing
    // two_devices_receiving_payments_for_the_same_customer_both_land test's
    // structure for payments.
    #[tokio::test]
    async fn two_devices_committing_sales_for_the_same_customer_both_land() {
        // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
        // for why this needs a real remote category row and the shared lock.
        let _guard = categories_test_lock().lock().await;
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "two-device-sale@example.com").await;

        let category = do_create_category(&device_a, "Shared Category".to_string(), 1).await.unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Shared Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Shared Product".to_string(), "SKU-SHARED".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 100.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();
        do_pull_and_apply(&device_b, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-A".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Shared Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Shared Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 0, balance_cents: 200, payment_method: "credit".to_string(), status: "credit".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_b, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-B".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Shared Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Shared Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 0, balance_cents: 200, payment_method: "credit".to_string(), status: "credit".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        // Push B first, then A -- order must not matter for a commutative delta.
        do_drain_and_push(&device_b, &remote).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        let (remote_balance,): (i32,) = sqlx::query_as("SELECT balance_cents FROM customers WHERE id = $1::uuid")
            .bind(&customer.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(remote_balance, 400, "both devices' +200 deltas must land, regardless of push order");

        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Task 5's own review found that nothing anywhere in this plan actually
    // exercises pull_sales -- every push-side test above proves the LOCAL
    // outbox drains correctly, but none proves a SECOND device's
    // pull_and_apply actually brings a remote-only sale (and its lines) down.
    // Mirrors the existing pull_and_apply_brings_a_remote_only_category_into_local_sqlite
    // precedent, extended to also assert the pulled sale's lines round-trip,
    // not just the sale row itself.
    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite() {
        // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
        // for why this needs a real remote category row and the shared lock.
        let _guard = categories_test_lock().lock().await;
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "pull-sales@example.com").await;

        let category = do_create_category(&device_a, "Pull Category".to_string(), 1).await.unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Pull Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Pull Product".to_string(), "SKU-PULL".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-PULL-1".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Pull Customer".to_string()),
            lines: vec![
                crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(), name: "Pull Product".to_string(), qty: 1.0,
                    unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
                },
                crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(), name: "Pull Product".to_string(), qty: 2.0,
                    unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
                },
            ],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 600, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 600,
            paid_cents: 600, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        // device_b never committed or pushed anything -- this is a pure pull.
        let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
        assert!(applied > 0, "pull_and_apply must report at least the pulled sale as applied");

        let (local_sale_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sales WHERE invoice_no = 'INV-PULL-1'")
            .fetch_one(&device_b)
            .await
            .unwrap();
        assert_eq!(local_sale_count, 1, "the remote-only sale must land locally on device_b");

        let (local_line_count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sale_lines WHERE sale_id = (SELECT id FROM sales WHERE invoice_no = 'INV-PULL-1')",
        )
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_line_count, 2, "both of the sale's lines must land locally too, not just the sale row");

        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Task 5: dedicated end-to-end coverage for the summaries aggregate --
    // proves do_commit_sale's summary_delta outbox entry actually survives a
    // real drain-and-push round trip and lands in Postgres' summaries table,
    // not just that the local transaction enqueues the right op name.
    // Mirrors commit_sale_end_to_end_drain_actually_updates_the_remote_balance's
    // structure for the balance_delta case.
    #[tokio::test]
    async fn commit_sale_end_to_end_drain_actually_updates_the_remote_summary() {
        // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
        // for why do_create_product's category_id needs a real remote category
        // row and the shared lock (the brief's literal "cat-1" placeholder
        // would fail Postgres' `invalid input syntax for type uuid` check).
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "summary-e2e@example.com").await;

        let category = do_create_category(&local, "Summary E2E Category".to_string(), 1).await.unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &local, "Summary Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "Summary Product".to_string(), "SKU-SUM-E2E".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-SUM-E2E".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Summary Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Summary Product".to_string(), qty: 2.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 400, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 400,
            paid_cents: 400, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        do_drain_and_push(&local, &remote).await.unwrap();

        let today_key = crate::commands::sales::today_local_date_key();
        let (remote_sales_count, remote_revenue): (i32, i32) =
            sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = $1")
                .bind(&today_key)
                .fetch_one(&remote)
                .await
                .unwrap();
        assert_eq!(remote_sales_count, 1);
        assert_eq!(remote_revenue, 400);

        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Regression test for the final-review Important finding: push_summary_delta
    // used to run its idempotency-marking UPDATE directly against `remote`
    // (auto-committing immediately, BEFORE `remote.begin()` was even called
    // for the three increments), so a failure in any of the three increments
    // left `sales.applied_to_summary` durably `true` in Postgres with none of
    // the increments actually applied -- and a retry would then see
    // `marked_count == 0` and silently no-op forever, permanently losing that
    // sale's contribution. This pushes a real sale row to Postgres (so the
    // marker UPDATE has a matching row to mark), then calls push_summary_delta
    // directly with a payload whose cashierId is a random uuid that was never
    // inserted into `users` -- summary_by_cashier.cashier_id REFERENCES
    // users(id) (migrations/postgres/0008_summaries.sql), so that INSERT fails
    // on its FK constraint, aborting whatever transaction it runs in. Against
    // the OLD code this test fails: the marker commits as its own standalone
    // transaction regardless, so `applied_to_summary` ends up `true` even
    // though the push overall returned Err. Against the FIXED code (marker
    // check moved inside the SAME transaction as the three increments) this
    // test passes: the whole transaction -- marker included -- rolls back
    // together with the failed FK insert.
    #[tokio::test]
    async fn push_summary_delta_rolls_back_the_marker_when_an_increment_fails() {
        let _guard = categories_test_lock().lock().await;
        let local = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "summary-atomicity@example.com").await;

        let category = do_create_category(&local, "Summary Atomicity Category".to_string(), 1).await.unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &local, "Summary Atomicity Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &local, "Summary Atomicity Product".to_string(), "SKU-SUM-ATOMIC".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&local, &remote).await.unwrap();

        let sale = crate::commands::sales::do_commit_sale(&local, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-SUM-ATOMIC".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Summary Atomicity Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Summary Atomicity Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();

        // Push ONLY the sale itself to Postgres -- deliberately NOT via
        // do_drain_and_push, which would also push the (correctly-populated)
        // real summary_delta entry do_commit_sale enqueued and mark
        // applied_to_summary = true via the legitimate path, leaving nothing
        // for this test to exercise.
        let (sale_entity_id, sale_payload_json): (String, String) = sqlx::query_as(
            "SELECT entity_id, payload_json FROM outbox WHERE table_name = 'sales' AND op = 'upsert'",
        )
        .fetch_one(&local)
        .await
        .unwrap();
        let sale_payload: serde_json::Value = serde_json::from_str(&sale_payload_json).unwrap();
        push_sale_upsert(&remote, &sale_entity_id, &sale_payload).await.unwrap();

        let (applied_before,): (bool,) = sqlx::query_as("SELECT applied_to_summary FROM sales WHERE id = $1::uuid")
            .bind(&sale.sale.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert!(!applied_before, "sanity check: the marker must start false before push_summary_delta ever runs");

        let bogus_cashier_id = uuid::Uuid::new_v4().to_string();
        let bogus_payload = serde_json::json!({
            "dateKey": crate::commands::sales::today_local_date_key(), "saleId": sale.sale.id,
            "salesCountDelta": 1, "revenueCentsDelta": 200, "netCentsDelta": 200,
            "costCentsDelta": 100, "profitCentsDelta": 100, "discountCentsDelta": 0, "taxCentsDelta": 0,
            "cashierId": bogus_cashier_id, "cashierCountDelta": 1, "cashierRevenueCentsDelta": 200,
            "products": [],
        });

        let result = push_summary_delta(&remote, &bogus_payload).await;
        assert!(
            result.is_err(),
            "push_summary_delta must fail loudly when summary_by_cashier's FK on a non-existent cashierId is violated"
        );

        let (applied_after,): (bool,) = sqlx::query_as("SELECT applied_to_summary FROM sales WHERE id = $1::uuid")
            .bind(&sale.sale.id)
            .fetch_one(&remote)
            .await
            .unwrap();
        assert!(
            !applied_after,
            "the marker must roll back together with the failed FK insert, not get stuck true while the \
             increments never actually applied -- this is the exact bug the atomicity fix closes"
        );

        let (summary_row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM summaries WHERE date_key = $1")
            .bind(crate::commands::sales::today_local_date_key())
            .fetch_one(&remote)
            .await
            .unwrap();
        assert_eq!(
            summary_row_count, 0,
            "the summaries row insert (which succeeds before the summary_by_cashier FK failure) must also roll back"
        );

        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Two devices each commit an independent sale on the SAME calendar day
    // while offline, then both sync -- proves the summary_delta's commutative
    // `+= delta` design means both devices' contributions land in the shared
    // remote summaries row regardless of push order, mirroring
    // two_devices_committing_sales_for_the_same_customer_both_land's structure
    // for the balance_delta case.
    #[tokio::test]
    async fn two_devices_committing_sales_the_same_day_both_land_in_the_shared_summary() {
        // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
        // for why this needs a real remote category row and the shared lock.
        let _guard = categories_test_lock().lock().await;
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "two-device-summary@example.com").await;

        let category = do_create_category(&device_a, "Shared Summary Category".to_string(), 1).await.unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Shared Summary Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Shared Summary Product".to_string(), "SKU-SUM-SHARED".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 100.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();
        do_pull_and_apply(&device_b, &remote).await.unwrap();

        for (device, invoice_no) in [(&device_a, "INV-SUM-A"), (&device_b, "INV-SUM-B")] {
            crate::commands::sales::do_commit_sale(device, crate::commands::sales::CommitSaleInput {
                invoice_no: invoice_no.to_string(), sale_type: "retail".to_string(),
                customer_id: Some(customer.id.clone()), customer_name: Some("Shared Summary Customer".to_string()),
                lines: vec![crate::commands::sales::CommitSaleLine {
                    product_id: product.id.clone(), name: "Shared Summary Product".to_string(), qty: 1.0,
                    unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
                }],
                invoice_discount_kind: None, invoice_discount_value: None,
                subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
                tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
                paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
                cashier_id: user_id.clone(),
            }).await.unwrap();
        }

        // Push B first, then A -- order must not matter for a commutative delta.
        do_drain_and_push(&device_b, &remote).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        let today_key = crate::commands::sales::today_local_date_key();
        let (remote_sales_count, remote_revenue): (i32, i32) =
            sqlx::query_as("SELECT sales_count, revenue_cents FROM summaries WHERE date_key = $1")
                .bind(&today_key)
                .fetch_one(&remote)
                .await
                .unwrap();
        assert_eq!(remote_sales_count, 2, "both devices' sales must be counted, regardless of push order");
        assert_eq!(remote_revenue, 400);

        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

    // Nothing else in this plan exercises pull_summaries -- every push-side
    // test above proves the LOCAL outbox drains correctly, but none proves a
    // SECOND device's pull_and_apply actually brings a remote-only summary
    // (and its cashier/product breakdowns) down. Mirrors
    // pull_and_apply_brings_a_remote_only_sale_and_its_lines_into_local_sqlite's
    // structure, extended to assert both breakdown tables round-trip too, not
    // just the top-level summaries row.
    #[tokio::test]
    async fn pull_and_apply_brings_a_remote_only_summary_and_its_breakdowns_into_local_sqlite() {
        // See commit_sale_end_to_end_drain_actually_updates_the_remote_balance
        // for why this needs a real remote category row and the shared lock.
        let _guard = categories_test_lock().lock().await;
        let device_a = setup_test_db().await;
        let device_b = setup_test_db().await;
        let remote = test_remote_pool().await;
        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        let user_id = insert_test_user(&remote, "pull-summary@example.com").await;

        let category = do_create_category(&device_a, "Pull Summary Category".to_string(), 1).await.unwrap();
        let customer = crate::commands::customers::do_create_customer(
            &device_a, "Pull Summary Customer".to_string(), "0770000000".to_string(), None, None,
            "retail".to_string(), None,
        ).await.unwrap();
        let product = crate::commands::products::do_create_product(
            &device_a, "Pull Summary Product".to_string(), "SKU-SUM-PULL".to_string(), category.id.clone(), "pcs".to_string(),
            100, 200, 150, 5.0, 50.0, user_id.clone(),
        ).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        crate::commands::sales::do_commit_sale(&device_a, crate::commands::sales::CommitSaleInput {
            invoice_no: "INV-SUM-PULL".to_string(), sale_type: "retail".to_string(),
            customer_id: Some(customer.id.clone()), customer_name: Some("Pull Summary Customer".to_string()),
            lines: vec![crate::commands::sales::CommitSaleLine {
                product_id: product.id.clone(), name: "Pull Summary Product".to_string(), qty: 1.0,
                unit_price_cents: 200, unit_cost_cents: 100, discount_kind: None, discount_value: None,
            }],
            invoice_discount_kind: None, invoice_discount_value: None,
            subtotal_cents: 200, line_discount_cents: 0, invoice_discount_cents: 0, discount_total_cents: 0,
            tax_rate_pct: None, tax_cents: 0, grand_total_cents: 200,
            paid_cents: 200, balance_cents: 0, payment_method: "cash".to_string(), status: "paid".to_string(),
            cashier_id: user_id.clone(),
        }).await.unwrap();
        do_drain_and_push(&device_a, &remote).await.unwrap();

        // device_b never commits or pushes anything -- pure pull.
        let applied = do_pull_and_apply(&device_b, &remote).await.unwrap();
        assert!(applied > 0);

        let today_key = crate::commands::sales::today_local_date_key();
        let (local_sales_count,): (i64,) =
            sqlx::query_as("SELECT sales_count FROM summaries WHERE date_key = ?")
                .bind(&today_key)
                .fetch_one(&device_b)
                .await
                .unwrap();
        assert_eq!(local_sales_count, 1);

        let (local_cashier_count,): (i64,) = sqlx::query_as(
            "SELECT count FROM summary_by_cashier WHERE date_key = ? AND cashier_id = ?",
        )
        .bind(&today_key)
        .bind(&user_id)
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_cashier_count, 1);

        let (local_product_qty,): (f64,) = sqlx::query_as(
            "SELECT qty FROM summary_by_product WHERE date_key = ? AND product_id = ?",
        )
        .bind(&today_key)
        .bind(&product.id)
        .fetch_one(&device_b)
        .await
        .unwrap();
        assert_eq!(local_product_qty, 1.0);

        cleanup_summaries(&remote).await;
        cleanup_sales(&remote).await;
        cleanup_customers(&remote).await;
        cleanup_products(&remote).await;
        cleanup_user(&remote, &user_id).await;
    }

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
