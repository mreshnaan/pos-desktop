#![cfg(test)]

use super::settings::*;
use super::test_support::*;
use super::{do_drain_and_push, do_pull_and_apply};
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn drain_and_push_sends_pending_business_settings_to_postgres_and_clears_the_outbox() {
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_business_settings(&remote).await;
    crate::commands::settings::do_save_business_settings(
        &local, "Acme Shop".to_string(), None, None, None, None,
    )
    .await
    .unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 1);
    let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM business_settings WHERE name = 'Acme Shop'")
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_count, 1);

    cleanup_business_settings(&remote).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_business_settings_row_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_business_settings(&remote).await;

    sqlx::query("INSERT INTO business_settings (id, name, address) VALUES ('business', 'Remote Only Shop', '5 Remote Ave')")
        .execute(&remote)
        .await
        .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM business_settings WHERE id = 'business'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Remote Only Shop");

    cleanup_business_settings(&remote).await;
}

#[tokio::test]
async fn drain_and_push_sends_pending_invoicing_settings_to_postgres_and_clears_the_outbox() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_invoicing_settings(&remote).await;
    crate::commands::settings::do_save_invoicing_settings(
        &local, "template3".to_string(), "SHOP".to_string(), true, 15.0, "LKR".to_string(),
        "#000000".to_string(), "sans".to_string(), true, true, true, true,
    )
    .await
    .unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 1);
    let (prefix,): (String,) = sqlx::query_as("SELECT prefix FROM invoicing_settings WHERE id = 'invoicing'")
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(prefix, "SHOP");

    cleanup_invoicing_settings(&remote).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_invoicing_settings_row_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_invoicing_settings(&remote).await;

    sqlx::query("INSERT INTO invoicing_settings (id, template, prefix, tax_enabled, tax_rate_pct, currency) VALUES ('invoicing', 'template1', 'REMOTE', true, 8.5, 'LKR')")
        .execute(&remote)
        .await
        .unwrap();

    let applied = do_pull_and_apply(&local, &remote).await.unwrap();

    assert!(applied >= 1);
    let (prefix,): (String,) = sqlx::query_as("SELECT prefix FROM invoicing_settings WHERE id = 'invoicing'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(prefix, "REMOTE");

    cleanup_invoicing_settings(&remote).await;
}

#[tokio::test]
async fn push_invoicing_settings_upsert_writes_the_new_style_fields() {
    let _guard = categories_test_lock().lock().await;
    let remote = test_remote_pool().await;
    cleanup_invoicing_settings(&remote).await;

    let payload = serde_json::json!({
        "template": "template2", "prefix": "INV", "taxEnabled": true, "taxRatePct": 10.0,
        "currency": "LKR", "accentColor": "#ff5500", "fontFamily": "serif",
        "showBusinessContact": false, "showFooterNote": false,
        "showTaxBreakdown": false, "showCashierName": false,
        "updatedAt": "2026-01-01T00:00:00Z",
    });

    push_invoicing_settings_upsert(&remote, "invoicing", &payload).await.unwrap();

    let (accent_color, font_family, show_business_contact, show_cashier_name): (String, String, bool, bool) =
        sqlx::query_as("SELECT accent_color, font_family, show_business_contact, show_cashier_name FROM invoicing_settings WHERE id = 'invoicing'")
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(accent_color, "#ff5500");
    assert_eq!(font_family, "serif");
    assert!(!show_business_contact);
    assert!(!show_cashier_name);

    cleanup_invoicing_settings(&remote).await;
}
