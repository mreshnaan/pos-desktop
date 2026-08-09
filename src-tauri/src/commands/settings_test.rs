#![cfg(test)]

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

    let saved = do_save_invoicing_settings(
        &pool,
        "template1".to_string(),
        "INV".to_string(),
        "QUO".to_string(),
        14,
        false,
        0.0,
        "LKR".to_string(),
        "#000000".to_string(),
        "sans".to_string(),
        true,
        true,
        true,
        true,
    )
    .await
    .unwrap();
    assert_eq!(saved.prefix, "INV");
    assert!(!saved.tax_enabled);
    assert_eq!(saved.accent_color, "#000000");
    assert_eq!(saved.font_family, "sans");
    assert!(saved.show_business_contact);
    assert!(saved.show_footer_note);
    assert!(saved.show_tax_breakdown);
    assert!(saved.show_cashier_name);
    assert_eq!(saved.template, "template1");
    assert_eq!(saved.quote_prefix, "QUO");
    assert_eq!(saved.quote_validity_days, 14);

    let resaved = do_save_invoicing_settings(
        &pool,
        "template2".to_string(),
        "SHOP".to_string(),
        "EST".to_string(),
        30,
        true,
        15.5,
        "LKR".to_string(),
        "#ff5500".to_string(),
        "serif".to_string(),
        false,
        false,
        false,
        false,
    )
    .await
    .unwrap();
    assert_eq!(resaved.template, "template2");
    assert_eq!(resaved.prefix, "SHOP");
    assert!(resaved.tax_enabled);
    assert_eq!(resaved.tax_rate_pct, 15.5);
    assert_eq!(resaved.accent_color, "#ff5500");
    assert_eq!(resaved.font_family, "serif");
    assert!(!resaved.show_business_contact);
    assert!(!resaved.show_footer_note);
    assert!(!resaved.show_tax_breakdown);
    assert!(!resaved.show_cashier_name);
    assert_eq!(resaved.quote_prefix, "EST");
    assert_eq!(resaved.quote_validity_days, 30);

    let (row_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM invoicing_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(row_count, 1);
}
