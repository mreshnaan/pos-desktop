use crate::commands::sync::enqueue_outbox_tx;
use crate::models::{Customer, LedgerEntry};
use crate::pagination::{decode_cursor, encode_cursor};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerFilters {
    #[serde(rename = "type")]
    pub customer_type: Option<String>,
    pub dues_only: Option<bool>,
}

pub(crate) async fn do_list_customers(
    pool: &SqlitePool,
    filters: CustomerFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Customer>, Option<String>), String> {
    const CUSTOMER_COLUMNS: &str =
        "id, name, phone, email, address, type, balance_cents, notes, active, updated_at";
    let fetch_size = page_size + 1;
    let type_clause = if filters.customer_type.is_some() { " AND type = ?" } else { "" };

    let rows: Vec<Customer> = if filters.dues_only.unwrap_or(false) {
        let sql = format!(
            "SELECT {CUSTOMER_COLUMNS} FROM customers WHERE active = 1 AND balance_cents > 0{type_clause}{cursor_clause} \
             ORDER BY balance_cents DESC, id DESC LIMIT ?",
            cursor_clause = if after.is_some() { " AND (balance_cents, id) < (?, ?)" } else { "" },
        );
        let mut query = sqlx::query_as::<_, Customer>(&sql);
        if let Some(t) = &filters.customer_type {
            query = query.bind(t);
        }
        if let Some(a) = &after {
            let cursor = decode_cursor(a)?;
            let sort_value: i64 = cursor.sort_value.parse().map_err(|_| "invalid cursor sort_value".to_string())?;
            query = query.bind(sort_value).bind(cursor.id);
        }
        query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
    } else {
        let sql = format!(
            "SELECT {CUSTOMER_COLUMNS} FROM customers WHERE active = 1{type_clause}{cursor_clause} \
             ORDER BY name COLLATE NOCASE, id LIMIT ?",
            cursor_clause = if after.is_some() { " AND (name COLLATE NOCASE, id) > (? COLLATE NOCASE, ?)" } else { "" },
        );
        let mut query = sqlx::query_as::<_, Customer>(&sql);
        if let Some(t) = &filters.customer_type {
            query = query.bind(t);
        }
        if let Some(a) = &after {
            let cursor = decode_cursor(a)?;
            query = query.bind(cursor.sort_value).bind(cursor.id);
        }
        query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?
    };

    let has_more = (rows.len() as i64) > page_size;
    let mut rows = rows;
    rows.truncate(page_size as usize);

    let next_cursor = if !has_more {
        None
    } else {
        rows.last().map(|last| {
            if filters.dues_only.unwrap_or(false) {
                encode_cursor(last.balance_cents, &last.id)
            } else {
                encode_cursor(&last.name, &last.id)
            }
        })
    };

    Ok((rows, next_cursor))
}

pub(crate) async fn do_search_customers_by_name(pool: &SqlitePool, prefix: String, max: i64) -> Result<Vec<Customer>, String> {
    let like_pattern = format!("{prefix}%");
    sqlx::query_as(
        "SELECT id, name, phone, email, address, type, balance_cents, notes, active, updated_at
         FROM customers WHERE active = 1 AND name LIKE ? COLLATE NOCASE ORDER BY name COLLATE NOCASE LIMIT ?",
    )
    .bind(like_pattern)
    .bind(max)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_list_customers_with_dues(pool: &SqlitePool, max: i64) -> Result<Vec<Customer>, String> {
    sqlx::query_as(
        "SELECT id, name, phone, email, address, type, balance_cents, notes, active, updated_at
         FROM customers WHERE active = 1 AND balance_cents > 0 ORDER BY balance_cents DESC LIMIT ?",
    )
    .bind(max)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_get_total_dues(pool: &SqlitePool) -> Result<i64, String> {
    let (total,): (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(balance_cents), 0) FROM customers WHERE active = 1 AND balance_cents > 0",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(total)
}

pub(crate) async fn do_get_customer(pool: &SqlitePool, id: String) -> Result<Option<Customer>, String> {
    sqlx::query_as(
        "SELECT id, name, phone, email, address, type, balance_cents, notes, active, updated_at
         FROM customers WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

// Mirrors do_list_customers's keyset-pagination shape, ordered by date DESC
// (StatementTab shows newest activity first, matching the real
// ledgerRepo.listForCustomer's `orderBy("date", "desc")`) -- so the keyset
// comparison uses `<` (not `>`) to walk further back in time on each page.
pub(crate) async fn do_list_ledger_for_customer(
    pool: &SqlitePool,
    customer_id: String,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<LedgerEntry>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let rows: Vec<LedgerEntry> = match &after {
        Some(a) => {
            let cursor = decode_cursor(a)?;
            sqlx::query_as(
                "SELECT id, customer_id, kind, ref_id, label, amount_cents, date FROM ledger
                 WHERE customer_id = ? AND (date, id) < (?, ?)
                 ORDER BY date DESC, id DESC LIMIT ?",
            )
            .bind(&customer_id)
            .bind(&cursor.sort_value)
            .bind(&cursor.id)
            .bind(fetch_size)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?
        }
        None => sqlx::query_as(
            "SELECT id, customer_id, kind, ref_id, label, amount_cents, date FROM ledger
             WHERE customer_id = ? ORDER BY date DESC, id DESC LIMIT ?",
        )
        .bind(&customer_id)
        .bind(fetch_size)
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())?,
    };

    let has_more = (rows.len() as i64) > page_size;
    let mut rows = rows;
    rows.truncate(page_size as usize);

    let next_cursor =
        if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.date, &last.id)) };

    Ok((rows, next_cursor))
}

#[tauri::command]
pub async fn list_customers(
    pool: State<'_, SqlitePool>,
    filters: CustomerFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<Customer>, Option<String>), String> {
    do_list_customers(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn search_customers_by_name(pool: State<'_, SqlitePool>, prefix: String, max: i64) -> Result<Vec<Customer>, String> {
    do_search_customers_by_name(pool.inner(), prefix, max).await
}

#[tauri::command]
pub async fn list_customers_with_dues(pool: State<'_, SqlitePool>, max: i64) -> Result<Vec<Customer>, String> {
    do_list_customers_with_dues(pool.inner(), max).await
}

#[tauri::command]
pub async fn get_total_dues(pool: State<'_, SqlitePool>) -> Result<i64, String> {
    do_get_total_dues(pool.inner()).await
}

#[tauri::command]
pub async fn get_customer(pool: State<'_, SqlitePool>, id: String) -> Result<Option<Customer>, String> {
    do_get_customer(pool.inner(), id).await
}

#[tauri::command]
pub async fn list_ledger_for_customer(
    pool: State<'_, SqlitePool>,
    customer_id: String,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<LedgerEntry>, Option<String>), String> {
    do_list_ledger_for_customer(pool.inner(), customer_id, after, page_size).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn do_create_customer(
    pool: &SqlitePool,
    name: String,
    phone: String,
    email: Option<String>,
    address: Option<String>,
    customer_type: String,
    notes: Option<String>,
) -> Result<Customer, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO customers (id, name, phone, email, address, type, balance_cents, notes, active, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, 0, ?, 1, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(&phone)
    .bind(&email)
    .bind(&address)
    .bind(&customer_type)
    .bind(&notes)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": name, "phone": phone, "email": email, "address": address,
        "type": customer_type, "notes": notes, "active": true, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "customers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_customer(pool, id).await?.ok_or_else(|| "customer vanished immediately after insert".to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn do_update_customer(
    pool: &SqlitePool,
    id: String,
    name: String,
    phone: String,
    email: Option<String>,
    address: Option<String>,
    customer_type: String,
    notes: Option<String>,
    active: bool,
) -> Result<Customer, String> {
    do_get_customer(pool, id.clone()).await?.ok_or_else(|| format!("unknown customer {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "UPDATE customers SET name = ?, phone = ?, email = ?, address = ?, type = ?, notes = ?, active = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(&name)
    .bind(&phone)
    .bind(&email)
    .bind(&address)
    .bind(&customer_type)
    .bind(&notes)
    .bind(active)
    .bind(&updated_at)
    .bind(&id)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    // Never carries balance_cents -- only receive_payment's "balance_delta"
    // outbox op may ever change it. See the Phase 2b design spec §4.
    let payload = json!({
        "id": id, "name": name, "phone": phone, "email": email, "address": address,
        "type": customer_type, "notes": notes, "active": active, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "customers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_customer(pool, id).await?.ok_or_else(|| "customer vanished immediately after update".to_string())
}

pub(crate) async fn do_deactivate_customer(pool: &SqlitePool, id: String) -> Result<(), String> {
    let existing = do_get_customer(pool, id.clone()).await?.ok_or_else(|| format!("unknown customer {id}"))?;
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE customers SET active = 0, updated_at = ? WHERE id = ?")
        .bind(&updated_at)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payload = json!({
        "id": id, "name": existing.name, "phone": existing.phone, "email": existing.email,
        "address": existing.address, "type": existing.customer_type, "notes": existing.notes,
        "active": false, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "customers", "upsert", &id, &payload).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn create_customer(
    pool: State<'_, SqlitePool>,
    name: String, phone: String, email: Option<String>, address: Option<String>,
    r#type: String, notes: Option<String>,
) -> Result<Customer, String> {
    do_create_customer(pool.inner(), name, phone, email, address, r#type, notes).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_customer(
    pool: State<'_, SqlitePool>,
    id: String, name: String, phone: String, email: Option<String>, address: Option<String>,
    r#type: String, notes: Option<String>, active: bool,
) -> Result<Customer, String> {
    do_update_customer(pool.inner(), id, name, phone, email, address, r#type, notes, active).await
}

#[tauri::command]
pub async fn deactivate_customer(pool: State<'_, SqlitePool>, id: String) -> Result<(), String> {
    do_deactivate_customer(pool.inner(), id).await
}

pub(crate) async fn do_receive_payment(
    pool: &SqlitePool,
    customer_id: String,
    amount_cents: i64,
    method: String,
    received_by: String,
) -> Result<(), String> {
    do_get_customer(pool, customer_id.clone()).await?.ok_or_else(|| format!("unknown customer {customer_id}"))?;

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query("UPDATE customers SET balance_cents = balance_cents - ? WHERE id = ?")
        .bind(amount_cents)
        .bind(&customer_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    let payment_id = uuid::Uuid::new_v4().to_string();
    let date = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO payments (id, customer_id, amount_cents, method, date, received_by) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&payment_id)
    .bind(&customer_id)
    .bind(amount_cents)
    .bind(&method)
    .bind(&date)
    .bind(&received_by)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    // This phase's do_receive_payment signature has no saleId parameter yet,
    // so there is never a value to send -- following the same Option<String>
    // convention do_create_customer/do_update_customer already use for
    // nullable fields (e.g. email/address), this serializes to JSON null via
    // serde_json's Option handling rather than a hand-rolled sentinel.
    let sale_id: Option<String> = None;

    // Enqueued BEFORE the "balance_delta" entry below (and therefore pushed
    // to Postgres first, since do_drain_and_push pushes in ascending outbox
    // id order): push_balance_delta's idempotency marker
    // (payments.applied_to_balance) only works if a matching payments row
    // already exists remotely, exactly mirroring how do_adjust_stock enqueues
    // its stock_movements upsert before its stock_delta entry. Without this,
    // the payment row never reaches Postgres, push_balance_delta's marking
    // UPDATE matches zero rows, and the balance update is silently skipped
    // while still being deleted from the outbox as if it had succeeded.
    let payment_payload = json!({
        "id": payment_id, "customerId": customer_id, "saleId": sale_id,
        "amountCents": amount_cents, "method": method, "date": date, "receivedBy": received_by,
    });
    enqueue_outbox_tx(&mut tx, "payments", "upsert", &payment_id, &payment_payload)
        .await
        .map_err(|e| e.to_string())?;

    let ledger_id = uuid::Uuid::new_v4().to_string();
    let label = format!("Payment ({method})");
    sqlx::query(
        "INSERT INTO ledger (id, customer_id, kind, ref_id, label, amount_cents, date) VALUES (?, ?, 'payment', ?, ?, ?, ?)",
    )
    .bind(&ledger_id)
    .bind(&customer_id)
    .bind(&payment_id)
    .bind(&label)
    .bind(-amount_cents)
    .bind(&date)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let ledger_payload = json!({
        "id": ledger_id, "customerId": customer_id, "kind": "payment",
        "refId": payment_id, "label": label, "amountCents": -amount_cents, "date": date,
    });
    enqueue_outbox_tx(&mut tx, "ledger", "upsert", &ledger_id, &ledger_payload).await.map_err(|e| e.to_string())?;

    // Delta payload always carries paymentId (the idempotency marker on the
    // remote push side) -- unlike Phase 2a's push_stock_delta, there is no
    // legacy pre-idempotency-fix payload shape to be backward-compatible
    // with, since this marker ships from this command's first commit.
    let delta_payload = json!({ "customerId": customer_id, "delta": -amount_cents, "paymentId": payment_id });
    enqueue_outbox_tx(&mut tx, "customers", "balance_delta", &customer_id, &delta_payload)
        .await
        .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn receive_payment(
    pool: State<'_, SqlitePool>,
    customer_id: String,
    amount_cents: i64,
    method: String,
    received_by: String,
) -> Result<(), String> {
    do_receive_payment(pool.inner(), customer_id, amount_cents, method, received_by).await
}

#[cfg(test)]
#[path = "customers_test.rs"]
mod tests;
