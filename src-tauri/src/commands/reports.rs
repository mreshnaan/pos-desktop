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
    from_key: String,
    to_key: String,
    max_products: i64,
) -> Result<PeriodSummary, String> {
    do_get_summary_range(pool.inner(), from_key, to_key, max_products).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    async fn insert_summary_row(
        pool: &SqlitePool,
        date_key: &str,
        sales_count: i64,
        revenue_cents: i64,
    ) {
        sqlx::query(
            "INSERT INTO summaries (date_key, sales_count, revenue_cents, net_cents, cost_cents, profit_cents, discount_cents, tax_cents)
             VALUES (?, ?, ?, 0, 0, 0, 0, 0)",
        )
        .bind(date_key)
        .bind(sales_count)
        .bind(revenue_cents)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn insert_cashier_row(pool: &SqlitePool, date_key: &str, cashier_id: &str, count: i64, revenue_cents: i64) {
        sqlx::query("INSERT INTO summary_by_cashier (date_key, cashier_id, count, revenue_cents) VALUES (?, ?, ?, ?)")
            .bind(date_key).bind(cashier_id).bind(count).bind(revenue_cents)
            .execute(pool).await.unwrap();
    }

    async fn insert_product_row(pool: &SqlitePool, date_key: &str, product_id: &str, name: &str, qty: f64, revenue_cents: i64) {
        sqlx::query("INSERT INTO summary_by_product (date_key, product_id, name, qty, revenue_cents) VALUES (?, ?, ?, ?, ?)")
            .bind(date_key).bind(product_id).bind(name).bind(qty).bind(revenue_cents)
            .execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn sums_totals_across_multiple_days() {
        let pool = setup_test_db().await;
        insert_summary_row(&pool, "260801", 2, 1000).await;
        insert_summary_row(&pool, "260802", 3, 1500).await;

        let out = do_get_summary_range(&pool, "260801".to_string(), "260802".to_string(), 10).await.unwrap();

        assert_eq!(out.sales_count, 5);
        assert_eq!(out.revenue_cents, 2500);
    }

    #[tokio::test]
    async fn groups_and_sums_by_cashier_across_days() {
        let pool = setup_test_db().await;
        insert_summary_row(&pool, "260801", 1, 1000).await;
        insert_summary_row(&pool, "260802", 1, 1500).await;
        insert_cashier_row(&pool, "260801", "u1", 1, 1000).await;
        insert_cashier_row(&pool, "260802", "u1", 1, 1500).await;
        insert_cashier_row(&pool, "260802", "u2", 1, 500).await;

        let out = do_get_summary_range(&pool, "260801".to_string(), "260802".to_string(), 10).await.unwrap();

        assert_eq!(out.by_cashier.len(), 2);
        let u1 = out.by_cashier.iter().find(|c| c.cashier_id == "u1").unwrap();
        assert_eq!(u1.count, 2);
        assert_eq!(u1.revenue_cents, 2500);
    }

    #[tokio::test]
    async fn groups_products_across_days_sorted_by_revenue_desc_and_limited() {
        let pool = setup_test_db().await;
        insert_summary_row(&pool, "260801", 1, 3000).await;
        insert_summary_row(&pool, "260802", 1, 3000).await;
        insert_product_row(&pool, "260801", "p1", "Rice", 2.0, 2000).await;
        insert_product_row(&pool, "260802", "p1", "Rice", 1.0, 1000).await;
        insert_product_row(&pool, "260802", "p2", "Cola", 5.0, 1250).await;

        let out = do_get_summary_range(&pool, "260801".to_string(), "260802".to_string(), 1).await.unwrap();

        assert_eq!(out.top_products.len(), 1);
        assert_eq!(out.top_products[0].product_id, "p1");
        assert_eq!(out.top_products[0].name, "Rice");
        assert_eq!(out.top_products[0].qty, 3.0);
        assert_eq!(out.top_products[0].revenue_cents, 3000);
    }

    #[tokio::test]
    async fn returns_zeroed_totals_and_empty_breakdowns_for_a_range_with_no_data() {
        let pool = setup_test_db().await;

        let out = do_get_summary_range(&pool, "990101".to_string(), "990101".to_string(), 10).await.unwrap();

        assert_eq!(out.sales_count, 0);
        assert_eq!(out.revenue_cents, 0);
        assert!(out.by_cashier.is_empty());
        assert!(out.top_products.is_empty());
    }
}
