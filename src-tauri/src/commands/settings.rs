use crate::auth::{require_admin, SessionState};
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
        "SELECT template, prefix, quote_prefix, quote_validity_days, tax_enabled, tax_rate_pct, currency,
                accent_color, font_family, show_business_contact, show_footer_note,
                show_tax_breakdown, show_cashier_name
         FROM invoicing_settings WHERE id = ?",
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
    quote_prefix: String,
    quote_validity_days: i32,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
    accent_color: String,
    font_family: String,
    show_business_contact: bool,
    show_footer_note: bool,
    show_tax_breakdown: bool,
    show_cashier_name: bool,
) -> Result<InvoicingSettings, String> {
    let updated_at = chrono::Utc::now().to_rfc3339();

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO invoicing_settings
           (id, template, prefix, quote_prefix, quote_validity_days, tax_enabled, tax_rate_pct, currency,
            accent_color, font_family, show_business_contact, show_footer_note,
            show_tax_breakdown, show_cashier_name, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
           quote_prefix = excluded.quote_prefix, quote_validity_days = excluded.quote_validity_days,
           tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
           currency = excluded.currency, accent_color = excluded.accent_color,
           font_family = excluded.font_family, show_business_contact = excluded.show_business_contact,
           show_footer_note = excluded.show_footer_note, show_tax_breakdown = excluded.show_tax_breakdown,
           show_cashier_name = excluded.show_cashier_name, updated_at = excluded.updated_at",
    )
    .bind(INVOICING_SETTINGS_ID)
    .bind(&template)
    .bind(&prefix)
    .bind(&quote_prefix)
    .bind(quote_validity_days)
    .bind(tax_enabled)
    .bind(tax_rate_pct)
    .bind(&currency)
    .bind(&accent_color)
    .bind(&font_family)
    .bind(show_business_contact)
    .bind(show_footer_note)
    .bind(show_tax_breakdown)
    .bind(show_cashier_name)
    .bind(&updated_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let payload = json!({
        "template": template, "prefix": prefix,
        "quotePrefix": quote_prefix, "quoteValidityDays": quote_validity_days,
        "taxEnabled": tax_enabled,
        "taxRatePct": tax_rate_pct, "currency": currency, "accentColor": accent_color,
        "fontFamily": font_family, "showBusinessContact": show_business_contact,
        "showFooterNote": show_footer_note, "showTaxBreakdown": show_tax_breakdown,
        "showCashierName": show_cashier_name, "updatedAt": updated_at,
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
    session: State<'_, SessionState>,
    name: String,
    address: Option<String>,
    phone: Option<String>,
    logo_data_url: Option<String>,
    footer_note: Option<String>,
) -> Result<BusinessSettings, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_save_business_settings(pool.inner(), name, address, phone, logo_data_url, footer_note).await
}

#[tauri::command]
pub async fn get_invoicing_settings(pool: State<'_, SqlitePool>) -> Result<Option<InvoicingSettings>, String> {
    do_get_invoicing_settings(pool.inner()).await
}

#[tauri::command]
pub async fn save_invoicing_settings(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    template: String,
    prefix: String,
    quote_prefix: String,
    quote_validity_days: i32,
    tax_enabled: bool,
    tax_rate_pct: f64,
    currency: String,
    accent_color: String,
    font_family: String,
    show_business_contact: bool,
    show_footer_note: bool,
    show_tax_breakdown: bool,
    show_cashier_name: bool,
) -> Result<InvoicingSettings, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_save_invoicing_settings(
        pool.inner(), template, prefix, quote_prefix, quote_validity_days, tax_enabled, tax_rate_pct, currency,
        accent_color, font_family, show_business_contact, show_footer_note,
        show_tax_breakdown, show_cashier_name,
    )
    .await
}

#[cfg(test)]
#[path = "settings_test.rs"]
mod tests;
