use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const LEDGER_CURSOR_KEY: &str = "ledger_last_pulled_at";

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
pub(super) async fn push_payment_upsert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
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
pub(super) async fn push_balance_delta(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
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
pub(super) async fn push_ledger_upsert(remote: &PgPool, payload: &serde_json::Value) -> Result<(), String> {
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
pub(super) async fn pull_ledger(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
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
