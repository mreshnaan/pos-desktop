use sqlx::{PgPool, SqlitePool};

const SUMMARIES_CURSOR_KEY: &str = "summaries_last_pulled_date_key";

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
pub(super) async fn push_summary_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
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
pub(super) async fn pull_summaries(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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
