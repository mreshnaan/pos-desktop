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
