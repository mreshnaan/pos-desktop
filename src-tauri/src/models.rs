use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub id: String,
    pub name: String,
    pub sku: String,
    pub category_id: String,
    pub unit: String,
    pub cost_price_cents: i64,
    pub retail_price_cents: i64,
    pub wholesale_price_cents: i64,
    pub stock_qty: f64,
    pub low_stock_threshold: f64,
    pub stock_value_cents: i64,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub email: Option<String>,
    pub address: Option<String>,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub customer_type: String,
    pub balance_cents: i64,
    pub notes: Option<String>,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LedgerEntry {
    pub id: String,
    pub customer_id: String,
    pub kind: String,
    pub ref_id: String,
    pub label: String,
    pub amount_cents: i64,
    pub date: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Sale {
    pub id: String,
    pub invoice_no: String,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub sale_type: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub invoice_discount_kind: Option<String>,
    pub invoice_discount_value: Option<f64>,
    pub subtotal_cents: i64,
    pub line_discount_cents: i64,
    pub invoice_discount_cents: i64,
    pub discount_total_cents: i64,
    pub tax_rate_pct: Option<f64>,
    pub tax_cents: i64,
    pub grand_total_cents: i64,
    pub paid_cents: i64,
    pub balance_cents: i64,
    pub payment_method: String,
    pub status: String,
    pub cashier_id: String,
    pub date: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SaleLine {
    pub id: String,
    pub sale_id: String,
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_price_cents: i64,
    pub unit_cost_cents: i64,
    pub discount_kind: Option<String>,
    pub discount_value: Option<f64>,
}

// Not a #[derive(FromRow)] type -- sale_lines is a separate table, assembled
// onto its parent Sale in Rust (see do_get_sale/do_list_sales below), not
// read directly off one flat SQL row. #[serde(flatten)] merges Sale's own
// fields with `lines` into one JSON object on the wire, matching the real
// Firestore SaleDoc's shape exactly (lines embedded alongside the sale's own
// fields, not nested under a `sale` key) -- see src/data/schemas.ts's
// saleSchema.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SaleWithLines {
    #[serde(flatten)]
    pub sale: Sale,
    pub lines: Vec<SaleLine>,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub code: String,
    pub claimed_at: String,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CashierSummary {
    pub cashier_id: String,
    pub count: i64,
    pub revenue_cents: i64,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProductSummary {
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub revenue_cents: i64,
}

// Assembled in Rust from three tables (summaries + summary_by_cashier +
// summary_by_product), not a single FromRow -- mirrors SaleWithLines's own
// "not derived from one flat SQL row" shape. `byCashier`/`products` are
// arrays here (not the nested Record<id, ...> maps the TS DailySummaryDoc
// type uses) -- the TS repo layer (Task 6) converts array -> Record when
// building the DailySummaryDoc the real mergeSummaries()/DashboardPage.tsx
// already expect.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DailySummary {
    pub date_key: String,
    pub sales_count: i64,
    pub revenue_cents: i64,
    pub net_cents: i64,
    pub cost_cents: i64,
    pub profit_cents: i64,
    pub discount_cents: i64,
    pub tax_cents: i64,
    pub by_cashier: Vec<CashierSummary>,
    pub products: Vec<ProductSummary>,
}

// The backend-computed equivalent of the frontend's old mergeSummaries()
// reduce over N days of DailySummary rows -- SUM/GROUP BY does the same
// work in SQL instead of the frontend re-deriving it from raw per-day rows.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PeriodSummary {
    pub sales_count: i64,
    pub revenue_cents: i64,
    pub net_cents: i64,
    pub cost_cents: i64,
    pub profit_cents: i64,
    pub discount_cents: i64,
    pub tax_cents: i64,
    pub top_products: Vec<ProductSummary>,
    pub by_cashier: Vec<CashierSummary>,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Supplier {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Purchase {
    pub id: String,
    pub supplier_id: Option<String>,
    pub supplier_name: Option<String>,
    pub total_cents: i64,
    pub date: String,
    pub created_by: String,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseLine {
    pub id: String,
    pub purchase_id: String,
    pub product_id: String,
    pub name: String,
    pub qty: f64,
    pub unit_cost_cents: i64,
}

// Not a #[derive(FromRow)] type -- purchase_lines is a separate table,
// assembled onto its parent Purchase in Rust, not read off one flat SQL row.
// Mirrors SaleWithLines exactly.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseWithLines {
    #[serde(flatten)]
    pub purchase: Purchase,
    pub lines: Vec<PurchaseLine>,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub name: String,
    pub role: String,
    pub active: bool,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BusinessSettings {
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub logo_data_url: Option<String>,
    pub footer_note: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InvoicingSettings {
    pub template: String,
    pub prefix: String,
    pub tax_enabled: bool,
    pub tax_rate_pct: f64,
    pub currency: String,
}
