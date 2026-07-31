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
