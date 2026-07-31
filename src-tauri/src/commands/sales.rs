use crate::models::{Sale, SaleLine, SaleWithLines};
use serde::Deserialize;
use sqlx::SqlitePool;
use std::collections::HashMap;
use tauri::State;

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SaleFilters {
    pub status: Option<String>,
    pub customer_id: Option<String>,
    pub cashier_id: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct PageCursor {
    sort_value: String,
    id: String,
}

fn encode_cursor(sort_value: impl ToString, id: &str) -> String {
    serde_json::to_string(&PageCursor { sort_value: sort_value.to_string(), id: id.to_string() })
        .expect("PageCursor always serializes")
}

fn decode_cursor(after: &str) -> Result<PageCursor, String> {
    serde_json::from_str(after).map_err(|e| format!("invalid pagination cursor: {e}"))
}

const SALE_COLUMNS: &str = "id, invoice_no, type, customer_id, customer_name, \
    invoice_discount_kind, invoice_discount_value, subtotal_cents, line_discount_cents, \
    invoice_discount_cents, discount_total_cents, tax_rate_pct, tax_cents, grand_total_cents, \
    paid_cents, balance_cents, payment_method, status, cashier_id, date";

// Fetches every sale_lines row for the given sale ids in one query and groups
// them in Rust -- avoids an N+1 query per page (page sizes are small, ~25,
// so this is 2 queries total per page, not 1 + N).
async fn lines_for_sales(pool: &SqlitePool, sale_ids: &[String]) -> Result<HashMap<String, Vec<SaleLine>>, String> {
    if sale_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders = sale_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents, discount_kind, discount_value \
         FROM sale_lines WHERE sale_id IN ({placeholders})"
    );
    let mut query = sqlx::query_as::<_, SaleLine>(&sql);
    for id in sale_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await.map_err(|e| e.to_string())?;
    let mut by_sale: HashMap<String, Vec<SaleLine>> = HashMap::new();
    for row in rows {
        by_sale.entry(row.sale_id.clone()).or_default().push(row);
    }
    Ok(by_sale)
}

fn attach_lines(sales: Vec<Sale>, mut lines_by_sale: HashMap<String, Vec<SaleLine>>) -> Vec<SaleWithLines> {
    sales
        .into_iter()
        .map(|sale| {
            let lines = lines_by_sale.remove(&sale.id).unwrap_or_default();
            SaleWithLines { sale, lines }
        })
        .collect()
}

pub(crate) async fn do_list_sales(
    pool: &SqlitePool,
    filters: SaleFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<SaleWithLines>, Option<String>), String> {
    let fetch_size = page_size + 1;
    let mut clauses = String::new();
    if filters.status.is_some() {
        clauses.push_str(" AND status = ?");
    }
    if filters.customer_id.is_some() {
        clauses.push_str(" AND customer_id = ?");
    }
    if filters.cashier_id.is_some() {
        clauses.push_str(" AND cashier_id = ?");
    }
    if filters.date_from.is_some() {
        clauses.push_str(" AND date >= ?");
    }
    if filters.date_to.is_some() {
        clauses.push_str(" AND date <= ?");
    }
    let cursor_clause = if after.is_some() { " AND (date, id) < (?, ?)" } else { "" };
    let sql = format!(
        "SELECT {SALE_COLUMNS} FROM sales WHERE 1=1{clauses}{cursor_clause} ORDER BY date DESC, id DESC LIMIT ?"
    );

    let mut query = sqlx::query_as::<_, Sale>(&sql);
    if let Some(v) = &filters.status {
        query = query.bind(v);
    }
    if let Some(v) = &filters.customer_id {
        query = query.bind(v);
    }
    if let Some(v) = &filters.cashier_id {
        query = query.bind(v);
    }
    if let Some(v) = &filters.date_from {
        query = query.bind(v);
    }
    if let Some(v) = &filters.date_to {
        query = query.bind(v);
    }
    if let Some(a) = &after {
        let cursor = decode_cursor(a)?;
        query = query.bind(cursor.sort_value).bind(cursor.id);
    }
    let mut rows = query.bind(fetch_size).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let has_more = (rows.len() as i64) > page_size;
    rows.truncate(page_size as usize);
    let next_cursor = if !has_more { None } else { rows.last().map(|last| encode_cursor(&last.date, &last.id)) };

    let sale_ids: Vec<String> = rows.iter().map(|s| s.id.clone()).collect();
    let lines_by_sale = lines_for_sales(pool, &sale_ids).await?;
    Ok((attach_lines(rows, lines_by_sale), next_cursor))
}

pub(crate) async fn do_search_sales_by_invoice_no(
    pool: &SqlitePool,
    prefix: String,
    max: i64,
    cashier_id: Option<String>,
) -> Result<Vec<SaleWithLines>, String> {
    let like_pattern = format!("{prefix}%");
    let cashier_clause = if cashier_id.is_some() { " AND cashier_id = ?" } else { "" };
    let sql = format!(
        "SELECT {SALE_COLUMNS} FROM sales WHERE invoice_no LIKE ?{cashier_clause} ORDER BY date DESC LIMIT ?"
    );
    let mut query = sqlx::query_as::<_, Sale>(&sql).bind(like_pattern);
    if let Some(c) = &cashier_id {
        query = query.bind(c);
    }
    let rows = query.bind(max).fetch_all(pool).await.map_err(|e| e.to_string())?;

    let sale_ids: Vec<String> = rows.iter().map(|s| s.id.clone()).collect();
    let lines_by_sale = lines_for_sales(pool, &sale_ids).await?;
    Ok(attach_lines(rows, lines_by_sale))
}

pub(crate) async fn do_get_sale(pool: &SqlitePool, id: String) -> Result<Option<SaleWithLines>, String> {
    let sql = format!("SELECT {SALE_COLUMNS} FROM sales WHERE id = ?");
    let sale: Option<Sale> = sqlx::query_as(&sql).bind(&id).fetch_optional(pool).await.map_err(|e| e.to_string())?;
    match sale {
        None => Ok(None),
        Some(sale) => {
            let lines_by_sale = lines_for_sales(pool, &[id]).await?;
            Ok(Some(attach_lines(vec![sale], lines_by_sale).into_iter().next().unwrap()))
        }
    }
}

#[tauri::command]
pub async fn list_sales(
    pool: State<'_, SqlitePool>,
    filters: SaleFilters,
    after: Option<String>,
    page_size: i64,
) -> Result<(Vec<SaleWithLines>, Option<String>), String> {
    do_list_sales(pool.inner(), filters, after, page_size).await
}

#[tauri::command]
pub async fn search_sales_by_invoice_no(
    pool: State<'_, SqlitePool>,
    prefix: String,
    max: i64,
    cashier_id: Option<String>,
) -> Result<Vec<SaleWithLines>, String> {
    do_search_sales_by_invoice_no(pool.inner(), prefix, max, cashier_id).await
}

#[tauri::command]
pub async fn get_sale(pool: State<'_, SqlitePool>, id: String) -> Result<Option<SaleWithLines>, String> {
    do_get_sale(pool.inner(), id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;
    use uuid::Uuid;

    async fn insert_test_sale(pool: &SqlitePool, invoice_no: &str, status: &str, date: &str) -> String {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO sales (id, invoice_no, type, subtotal_cents, line_discount_cents,
                                 invoice_discount_cents, discount_total_cents, tax_cents, grand_total_cents,
                                 paid_cents, balance_cents, payment_method, status, cashier_id, date)
             VALUES (?, ?, 'retail', 1000, 0, 0, 0, 0, 1000, 1000, 0, 'cash', ?, 'user-1', ?)",
        )
        .bind(&id)
        .bind(invoice_no)
        .bind(status)
        .bind(date)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    async fn insert_test_line(pool: &SqlitePool, sale_id: &str, product_id: &str, qty: f64) {
        sqlx::query(
            "INSERT INTO sale_lines (id, sale_id, product_id, name, qty, unit_price_cents, unit_cost_cents)
             VALUES (?, ?, ?, 'Test Line', ?, 500, 300)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(sale_id)
        .bind(product_id)
        .bind(qty)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn lists_sales_newest_first_with_pagination() {
        let pool = setup_test_db().await;
        insert_test_sale(&pool, "INV-1", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_sale(&pool, "INV-2", "paid", "2026-02-01T00:00:00Z").await;

        let (page1, cursor) = do_list_sales(&pool, SaleFilters::default(), None, 1).await.unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].sale.invoice_no, "INV-2");
        assert!(cursor.is_some());

        let (page2, cursor2) = do_list_sales(&pool, SaleFilters::default(), cursor, 1).await.unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].sale.invoice_no, "INV-1");
        assert!(cursor2.is_none());
    }

    #[tokio::test]
    async fn get_sale_assembles_its_lines() {
        let pool = setup_test_db().await;
        let sale_id = insert_test_sale(&pool, "INV-LINES", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_line(&pool, &sale_id, "prod-1", 2.0).await;
        insert_test_line(&pool, &sale_id, "prod-2", 1.5).await;

        let found = do_get_sale(&pool, sale_id).await.unwrap().unwrap();

        assert_eq!(found.lines.len(), 2);
    }

    #[tokio::test]
    async fn get_sale_returns_none_for_an_unknown_id() {
        let pool = setup_test_db().await;
        let found = do_get_sale(&pool, Uuid::new_v4().to_string()).await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn search_by_invoice_no_matches_a_prefix() {
        let pool = setup_test_db().await;
        insert_test_sale(&pool, "INV-260101-A001", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_sale(&pool, "INV-260102-A001", "paid", "2026-01-02T00:00:00Z").await;

        let results = do_search_sales_by_invoice_no(&pool, "INV-260101".to_string(), 10, None).await.unwrap();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].sale.invoice_no, "INV-260101-A001");
    }

    #[tokio::test]
    async fn filters_by_status() {
        let pool = setup_test_db().await;
        insert_test_sale(&pool, "INV-PAID", "paid", "2026-01-01T00:00:00Z").await;
        insert_test_sale(&pool, "INV-CREDIT", "credit", "2026-01-02T00:00:00Z").await;

        let filters = SaleFilters { status: Some("credit".to_string()), ..Default::default() };
        let (page, _) = do_list_sales(&pool, filters, None, 10).await.unwrap();

        assert_eq!(page.len(), 1);
        assert_eq!(page[0].sale.invoice_no, "INV-CREDIT");
    }
}
