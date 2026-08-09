use super::epoch_utc;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, SqlitePool};

const BUSINESS_SETTINGS_CURSOR_KEY: &str = "business_settings_last_pulled_at";
const INVOICING_SETTINGS_CURSOR_KEY: &str = "invoicing_settings_last_pulled_at";

pub(super) async fn push_business_settings_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let name = payload["name"].as_str().ok_or_else(|| "business_settings payload missing name".to_string())?;
    let address = payload["address"].as_str();
    let phone = payload["phone"].as_str();
    let logo_data_url = payload["logoDataUrl"].as_str();
    let footer_note = payload["footerNote"].as_str();
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "business_settings payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO business_settings (id, name, address, phone, logo_data_url, footer_note, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7::timestamptz)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, address = excluded.address,
           phone = excluded.phone, logo_data_url = excluded.logo_data_url,
           footer_note = excluded.footer_note, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(name)
    .bind(address)
    .bind(phone)
    .bind(logo_data_url)
    .bind(footer_note)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) async fn push_invoicing_settings_upsert(remote: &PgPool, entity_id: &str, payload: &serde_json::Value) -> Result<(), String> {
    let template = payload["template"].as_str().ok_or_else(|| "invoicing_settings payload missing template".to_string())?;
    let prefix = payload["prefix"].as_str().ok_or_else(|| "invoicing_settings payload missing prefix".to_string())?;
    let quote_prefix = payload["quotePrefix"].as_str().ok_or_else(|| "invoicing_settings payload missing quotePrefix".to_string())?;
    let quote_validity_days = payload["quoteValidityDays"].as_i64().ok_or_else(|| "invoicing_settings payload missing quoteValidityDays".to_string())?;
    let tax_enabled = payload["taxEnabled"].as_bool().ok_or_else(|| "invoicing_settings payload missing taxEnabled".to_string())?;
    let tax_rate_pct = payload["taxRatePct"].as_f64().ok_or_else(|| "invoicing_settings payload missing taxRatePct".to_string())?;
    let currency = payload["currency"].as_str().ok_or_else(|| "invoicing_settings payload missing currency".to_string())?;
    let accent_color = payload["accentColor"].as_str().ok_or_else(|| "invoicing_settings payload missing accentColor".to_string())?;
    let font_family = payload["fontFamily"].as_str().ok_or_else(|| "invoicing_settings payload missing fontFamily".to_string())?;
    let show_business_contact = payload["showBusinessContact"].as_bool().ok_or_else(|| "invoicing_settings payload missing showBusinessContact".to_string())?;
    let show_footer_note = payload["showFooterNote"].as_bool().ok_or_else(|| "invoicing_settings payload missing showFooterNote".to_string())?;
    let show_tax_breakdown = payload["showTaxBreakdown"].as_bool().ok_or_else(|| "invoicing_settings payload missing showTaxBreakdown".to_string())?;
    let show_cashier_name = payload["showCashierName"].as_bool().ok_or_else(|| "invoicing_settings payload missing showCashierName".to_string())?;
    let updated_at = payload["updatedAt"].as_str().ok_or_else(|| "invoicing_settings payload missing updatedAt".to_string())?;

    sqlx::query(
        "INSERT INTO invoicing_settings
           (id, template, prefix, quote_prefix, quote_validity_days, tax_enabled, tax_rate_pct, currency,
            accent_color, font_family, show_business_contact, show_footer_note,
            show_tax_breakdown, show_cashier_name, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15::timestamptz)
         ON CONFLICT (id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
           quote_prefix = excluded.quote_prefix, quote_validity_days = excluded.quote_validity_days,
           tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
           currency = excluded.currency, accent_color = excluded.accent_color,
           font_family = excluded.font_family, show_business_contact = excluded.show_business_contact,
           show_footer_note = excluded.show_footer_note, show_tax_breakdown = excluded.show_tax_breakdown,
           show_cashier_name = excluded.show_cashier_name, updated_at = excluded.updated_at",
    )
    .bind(entity_id)
    .bind(template)
    .bind(prefix)
    .bind(quote_prefix)
    .bind(quote_validity_days as i32)
    .bind(tax_enabled)
    .bind(tax_rate_pct)
    .bind(currency)
    .bind(accent_color)
    .bind(font_family)
    .bind(show_business_contact)
    .bind(show_footer_note)
    .bind(show_tax_breakdown)
    .bind(show_cashier_name)
    .bind(updated_at)
    .execute(remote)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct BusinessSettingsPullRow {
    name: String,
    address: Option<String>,
    phone: Option<String>,
    logo_data_url: Option<String>,
    footer_note: Option<String>,
    updated_at: DateTime<Utc>,
}

pub(super) async fn pull_business_settings(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(BUSINESS_SETTINGS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_business_settings: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<BusinessSettingsPullRow> = sqlx::query_as(
        "SELECT name, address, phone, logo_data_url, footer_note, updated_at
         FROM business_settings WHERE id = 'business' AND updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.updated_at > latest {
            latest = row.updated_at;
        }

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM business_settings WHERE id = 'business'")
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_business_settings: local row has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal"
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO business_settings (id, name, address, phone, logo_data_url, footer_note, updated_at) VALUES ('business', ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, address = excluded.address,
               phone = excluded.phone, logo_data_url = excluded.logo_data_url,
               footer_note = excluded.footer_note, updated_at = excluded.updated_at",
        )
        .bind(&row.name)
        .bind(&row.address)
        .bind(&row.phone)
        .bind(&row.logo_data_url)
        .bind(&row.footer_note)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(BUSINESS_SETTINGS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}

#[derive(Debug, sqlx::FromRow)]
struct InvoicingSettingsPullRow {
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
    updated_at: DateTime<Utc>,
}

pub(super) async fn pull_invoicing_settings(local: &SqlitePool, remote: &PgPool) -> Result<usize, String> {
    let cursor: Option<(String,)> = sqlx::query_as("SELECT value FROM sync_state WHERE key = ?")
        .bind(INVOICING_SETTINGS_CURSOR_KEY)
        .fetch_optional(local)
        .await
        .map_err(|e| e.to_string())?;
    let since: DateTime<Utc> = match cursor {
        Some((v,)) => DateTime::parse_from_rfc3339(&v).map(|dt| dt.with_timezone(&Utc)).unwrap_or_else(|e| {
            eprintln!("pull_invoicing_settings: stored sync cursor {v:?} failed to parse ({e}), falling back to a full resync");
            epoch_utc()
        }),
        None => epoch_utc(),
    };

    let rows: Vec<InvoicingSettingsPullRow> = sqlx::query_as(
        "SELECT template, prefix, quote_prefix, quote_validity_days, tax_enabled, tax_rate_pct, currency,
                accent_color, font_family, show_business_contact, show_footer_note,
                show_tax_breakdown, show_cashier_name, updated_at
         FROM invoicing_settings WHERE id = 'invoicing' AND updated_at > $1 ORDER BY updated_at",
    )
    .bind(since)
    .fetch_all(remote)
    .await
    .map_err(|e| e.to_string())?;

    let mut applied = 0usize;
    let mut latest = since;
    for row in &rows {
        if row.updated_at > latest {
            latest = row.updated_at;
        }

        let existing: Option<(String,)> = sqlx::query_as("SELECT updated_at FROM invoicing_settings WHERE id = 'invoicing'")
            .fetch_optional(local)
            .await
            .map_err(|e| e.to_string())?;

        let is_newer = match existing {
            None => true,
            Some((existing_str,)) => match DateTime::parse_from_rfc3339(&existing_str) {
                Ok(dt) => row.updated_at > dt.with_timezone(&Utc),
                Err(e) => {
                    eprintln!(
                        "pull_invoicing_settings: local row has unparseable updated_at {existing_str:?} ({e}), letting the remote row win to self-heal"
                    );
                    true
                }
            },
        };
        if !is_newer {
            continue;
        }

        sqlx::query(
            "INSERT INTO invoicing_settings
               (id, template, prefix, quote_prefix, quote_validity_days, tax_enabled, tax_rate_pct, currency,
                accent_color, font_family, show_business_contact, show_footer_note,
                show_tax_breakdown, show_cashier_name, updated_at)
             VALUES ('invoicing', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET template = excluded.template, prefix = excluded.prefix,
               quote_prefix = excluded.quote_prefix, quote_validity_days = excluded.quote_validity_days,
               tax_enabled = excluded.tax_enabled, tax_rate_pct = excluded.tax_rate_pct,
               currency = excluded.currency, accent_color = excluded.accent_color,
               font_family = excluded.font_family, show_business_contact = excluded.show_business_contact,
               show_footer_note = excluded.show_footer_note, show_tax_breakdown = excluded.show_tax_breakdown,
               show_cashier_name = excluded.show_cashier_name, updated_at = excluded.updated_at",
        )
        .bind(&row.template)
        .bind(&row.prefix)
        .bind(&row.quote_prefix)
        .bind(row.quote_validity_days)
        .bind(row.tax_enabled)
        .bind(row.tax_rate_pct)
        .bind(&row.currency)
        .bind(&row.accent_color)
        .bind(&row.font_family)
        .bind(row.show_business_contact)
        .bind(row.show_footer_note)
        .bind(row.show_tax_breakdown)
        .bind(row.show_cashier_name)
        .bind(row.updated_at.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

        applied += 1;
    }

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(INVOICING_SETTINGS_CURSOR_KEY)
        .bind(latest.to_rfc3339())
        .execute(local)
        .await
        .map_err(|e| e.to_string())?;

    Ok(applied)
}
