use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Sqlite, SqlitePool, Transaction};
use tauri::State;

mod categories;
mod customers;
mod payments;
mod products;
mod purchases;
mod quotations;
mod sales;
mod settings;
mod summaries;
mod suppliers;
mod users;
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
#[path = "quotations_test.rs"]
mod quotations_test;
#[cfg(test)]
#[path = "sales_test.rs"]
mod sales_test;
#[cfg(test)]
#[path = "settings_test.rs"]
mod settings_test;
#[cfg(test)]
#[path = "summaries_test.rs"]
mod summaries_test;
#[cfg(test)]
#[path = "suppliers_test.rs"]
mod suppliers_test;
#[cfg(test)]
#[path = "users_test.rs"]
mod users_test;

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
            ("quotations", "upsert") => quotations::push_quotation_upsert(remote, &entry.entity_id, &payload).await,
            ("quotations", "convert") => quotations::push_quotation_convert(remote, &payload).await,
            ("summaries", "summary_delta") => summaries::push_summary_delta(remote, &payload).await,
            ("suppliers", "upsert") => suppliers::push_supplier_upsert(remote, &entry.entity_id, &payload).await,
            ("purchases", "upsert") => purchases::push_purchase_upsert(remote, &entry.entity_id, &payload).await,
            ("users", "upsert") => users::push_users_upsert(remote, &entry.entity_id, &payload).await,
            ("business_settings", "upsert") => settings::push_business_settings_upsert(remote, &entry.entity_id, &payload).await,
            ("invoicing_settings", "upsert") => settings::push_invoicing_settings_upsert(remote, &entry.entity_id, &payload).await,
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
    total_applied += quotations::pull_quotations(local, remote).await?;
    total_applied += summaries::pull_summaries(local, remote).await?;
    total_applied += suppliers::pull_suppliers(local, remote).await?;
    total_applied += purchases::pull_purchases(local, remote).await?;
    total_applied += users::pull_users(local, remote).await?;
    total_applied += settings::pull_business_settings(local, remote).await?;
    total_applied += settings::pull_invoicing_settings(local, remote).await?;
    Ok(total_applied)
}

#[tauri::command]
pub async fn drain_and_push(local: State<'_, SqlitePool>, remote: State<'_, crate::db::RemotePool>) -> Result<usize, String> {
    let pool = remote.0.lock().unwrap().clone();
    let Some(pool) = pool else { return Ok(0) };
    do_drain_and_push(local.inner(), &pool).await
}

#[tauri::command]
pub async fn pull_and_apply(local: State<'_, SqlitePool>, remote: State<'_, crate::db::RemotePool>) -> Result<usize, String> {
    let pool = remote.0.lock().unwrap().clone();
    let Some(pool) = pool else { return Ok(0) };
    do_pull_and_apply(local.inner(), &pool).await
}
