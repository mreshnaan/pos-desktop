use crate::commands::sync::enqueue_outbox_tx;
use crate::models::{BusinessSettings, InvoicingSettings};
use serde_json::json;
use sqlx::SqlitePool;
use tauri::State;

const BUSINESS_SETTINGS_ID: &str = "business";
const INVOICING_SETTINGS_ID: &str = "invoicing";

pub(crate) async fn do_get_business_settings(pool: &SqlitePool) -> Result<Option<BusinessSettings>, String> {
    sqlx::query_as(
        "SELECT name, address, phone, logo_data_url, footer_note FROM business_settings WHERE id = ?",
    )
    .bind(BUSINESS_SETTINGS_ID)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_save_business_settings(
    pool: &SqlitePool,
    name: String,
    address: Option<String>,
    phone: Option<String>,
    logo_data_url: Option<String>,
    footer_note: Option<String>,
) -> Result<BusinessSettings, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO business_settings (id, name, address, phone, logo_data_url, footer_note, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, address = excluded.address,
           phone = excluded.phone, logo_data_url = excluded.logo_data_url,
           footer_note = excluded.footer_note, updated_at = excluded.updated_at",
    )
    .bind(BUSINESS_SETTINGS_ID)
    .bind(&name)
    .bind(&address)
    .bind(&phone)
    .bind(&logo_data_url)
    .bind(&footer_note)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "name": name, "address": address, "phone": phone,
        "logoDataUrl": logo_data_url, "footerNote": footer_note, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "business_settings", "upsert", BUSINESS_SETTINGS_ID, &payload)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_business_settings(pool)
        .await?
        .ok_or_else(|| "business settings vanished immediately after save".to_string())
}

pub(crate) async fn do_get_invoicing_settings(pool: &SqlitePool) -> Result<Option<InvoicingSettings>, String> {
    sqlx::query_as(
        "SELECT template, prefix, tax_enabled, tax_rate_pct, currency FROM invoicing_settings WHERE id = ?",
    )
    .bind(INVOICING_SETTINGS_ID)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())
}

pub(crate) async fn do_save_invoicing_settings(
    pool: &SqlitePool,
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
) -> Result<InvoicingSettings, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO invoicing_settings (id, template, prefix, tax_enabled, tax_rate_pct, currency, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
           tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
           currency = excluded.currency, updated_at = excluded.updated_at",
    )
    .bind(INVOICING_SETTINGS_ID)
    .bind(&template)
    .bind(&prefix)
    .bind(tax_enabled)
    .bind(tax_rate_pct)
    .bind(&currency)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "template": template, "prefix": prefix, "taxEnabled": tax_enabled,
        "taxRatePct": tax_rate_pct, "currency": currency, "updatedAt": updated_at,
    });
    enqueue_outbox_tx(&mut tx, "invoicing_settings", "upsert", INVOICING_SETTINGS_ID, &payload)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    do_get_invoicing_settings(pool)
        .await?
        .ok_or_else(|| "invoicing settings vanished immediately after save".to_string())
}

#[tauri::command]
pub async fn get_business_settings(pool: State<'_, SqlitePool>) -> Result<Option<BusinessSettings>, String> {
    do_get_business_settings(pool.inner()).await
}

#[tauri::command]
pub async fn save_business_settings(
    pool: State<'_, SqlitePool>,
    name: String,
    address: Option<String>,
    phone: Option<String>,
    logo_data_url: Option<String>,
    footer_note: Option<String>,
) -> Result<BusinessSettings, String> {
    do_save_business_settings(pool.inner(), name, address, phone, logo_data_url, footer_note).await
}

#[tauri::command]
pub async fn get_invoicing_settings(pool: State<'_, SqlitePool>) -> Result<Option<InvoicingSettings>, String> {
    do_get_invoicing_settings(pool.inner()).await
}

#[tauri::command]
pub async fn save_invoicing_settings(
    pool: State<'_, SqlitePool>,
    template: String,
    prefix: String,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
) -> Result<InvoicingSettings, String> {
    do_save_invoicing_settings(pool.inner(), template, prefix, tax_enabled, tax_rate_pct, currency).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_helpers::setup_test_db;

    #[tokio::test]
    async fn get_business_settings_returns_none_when_never_saved() {
        let pool = setup_test_db().await;
        let result = do_get_business_settings(&pool).await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn save_business_settings_round_trips_and_a_second_save_overwrites_in_place() {
        let pool = setup_test_db().await;

        let saved = do_save_business_settings(
            &pool,
            "My Shop".to_string(),
            Some("123 Main St".to_string()),
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(saved.name, "My Shop");
        assert_eq!(saved.address, Some("123 Main St".to_string()));

        let fetched = do_get_business_settings(&pool).await.unwrap().unwrap();
        assert_eq!(fetched.name, "My Shop");

        let resaved = do_save_business_settings(
            &pool,
            "Renamed Shop".to_string(),
            None,
            Some("077".to_string()),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(resaved.name, "Renamed Shop");
        assert_eq!(resaved.phone, Some("077".to_string()));
        assert_eq!(resaved.address, None, "a full save replaces every field, not a partial merge");

        let (row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM business_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row_count, 1, "a second save must overwrite the singleton row, not insert a second one");
    }

    #[tokio::test]
    async fn get_invoicing_settings_returns_none_when_never_saved() {
        let pool = setup_test_db().await;
        let result = do_get_invoicing_settings(&pool).await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn save_invoicing_settings_round_trips_and_a_second_save_overwrites_in_place() {
        let pool = setup_test_db().await;

        let saved = do_save_invoicing_settings(&pool, "classic".to_string(), "INV".to_string(), false, 0.0, "LKR".to_string())
            .await
            .unwrap();
        assert_eq!(saved.prefix, "INV");
        assert!(!saved.tax_enabled);

        let resaved = do_save_invoicing_settings(&pool, "modern".to_string(), "SHOP".to_string(), true, 15.5, "LKR".to_string())
            .await
            .unwrap();
        assert_eq!(resaved.template, "modern");
        assert_eq!(resaved.prefix, "SHOP");
        assert!(resaved.tax_enabled);
        assert_eq!(resaved.tax_rate_pct, 15.5);

        let (row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM invoicing_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row_count, 1);
    }
}
