use crate::auth::{require_admin, SessionState};
use crate::models::{CashierSummary, PeriodSummary, ProductSummary};
use sqlx::SqlitePool;
use tauri::State;

pub(crate) async fn do_get_summary_range(
    pool: &SqlitePool,
    from_key: String,
    to_key: String,
    max_products: i64,
) -> Result<PeriodSummary, String> {
    #[derive(sqlx::FromRow)]
    struct TotalsRow {
        sales_count: i64,
        revenue_cents: i64,
        net_cents: i64,
        cost_cents: i64,
        profit_cents: i64,
        discount_cents: i64,
        tax_cents: i64,
    }
    let totals: TotalsRow = sqlx::query_as(
        "SELECT COALESCE(SUM(sales_count),0) AS sales_count, COALESCE(SUM(revenue_cents),0) AS revenue_cents,
                COALESCE(SUM(net_cents),0) AS net_cents, COALESCE(SUM(cost_cents),0) AS cost_cents,
                COALESCE(SUM(profit_cents),0) AS profit_cents, COALESCE(SUM(discount_cents),0) AS discount_cents,
                COALESCE(SUM(tax_cents),0) AS tax_cents
         FROM summaries WHERE date_key >= ? AND date_key <= ?",
    )
    .bind(&from_key)
    .bind(&to_key)
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())?;

    let by_cashier: Vec<CashierSummary> = sqlx::query_as::<_, (String, i64, i64)>(
        "SELECT cashier_id, SUM(count), SUM(revenue_cents) FROM summary_by_cashier
         WHERE date_key >= ? AND date_key <= ? GROUP BY cashier_id",
    )
    .bind(&from_key)
    .bind(&to_key)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?
    .into_iter()
    .map(|(cashier_id, count, revenue_cents)| CashierSummary { cashier_id, count, revenue_cents })
    .collect();

    // FIRST_VALUE(name) ordered by date_key picks the earliest-seen name for a
    // product across the range, matching the old frontend mergeSummaries()'s
    // behavior of keeping the first-seen name when merging a Map across days.
    let top_products: Vec<ProductSummary> = sqlx::query_as::<_, (String, String, f64, i64)>(
        "SELECT product_id, name, qty, revenue_cents FROM (
           SELECT product_id,
                  FIRST_VALUE(name) OVER (PARTITION BY product_id ORDER BY date_key ASC) AS name,
                  SUM(qty) OVER (PARTITION BY product_id) AS qty,
                  SUM(revenue_cents) OVER (PARTITION BY product_id) AS revenue_cents,
                  ROW_NUMBER() OVER (PARTITION BY product_id ORDER BY date_key ASC) AS rn
           FROM summary_by_product WHERE date_key >= ? AND date_key <= ?
         ) WHERE rn = 1
         ORDER BY revenue_cents DESC LIMIT ?",
    )
    .bind(&from_key)
    .bind(&to_key)
    .bind(max_products)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?
    .into_iter()
    .map(|(product_id, name, qty, revenue_cents)| ProductSummary { product_id, name, qty, revenue_cents })
    .collect();

    Ok(PeriodSummary {
        sales_count: totals.sales_count,
        revenue_cents: totals.revenue_cents,
        net_cents: totals.net_cents,
        cost_cents: totals.cost_cents,
        profit_cents: totals.profit_cents,
        discount_cents: totals.discount_cents,
        tax_cents: totals.tax_cents,
        top_products,
        by_cashier,
    })
}

#[tauri::command]
pub async fn get_summary_range(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    from_key: String,
    to_key: String,
    max_products: i64,
) -> Result<PeriodSummary, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_get_summary_range(pool.inner(), from_key, to_key, max_products).await
}

#[cfg(test)]
#[path = "reports_test.rs"]
mod tests;
