#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn creates_and_lists_a_supplier() {
    let pool = setup_test_db().await;
    let created = do_create_supplier(&pool, "Acme Traders".to_string(), Some("0771234567".to_string()), None).await.unwrap();
    assert_eq!(created.active, true);

    let (page, cursor) = do_list_suppliers(&pool, None, 10).await.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].name, "Acme Traders");
    assert!(cursor.is_none());
}

#[tokio::test]
async fn search_by_name_matches_a_case_insensitive_prefix() {
    let pool = setup_test_db().await;
    do_create_supplier(&pool, "Blue Distributors".to_string(), None, None).await.unwrap();
    do_create_supplier(&pool, "Red Distributors".to_string(), None, None).await.unwrap();

    let results = do_search_suppliers_by_name(&pool, "blue".to_string(), 10).await.unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].name, "Blue Distributors");
}

#[tokio::test]
async fn update_never_loses_fields_and_deactivate_preserves_them() {
    let pool = setup_test_db().await;
    let created = do_create_supplier(&pool, "Original".to_string(), Some("111".to_string()), None).await.unwrap();

    let updated = do_update_supplier(&pool, created.id.clone(), "Renamed".to_string(), Some("222".to_string()), Some("New Address".to_string()), true).await.unwrap();
    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.address, Some("New Address".to_string()));

    do_deactivate_supplier(&pool, created.id.clone()).await.unwrap();
    let after = do_get_supplier(&pool, created.id).await.unwrap().unwrap();
    assert_eq!(after.name, "Renamed", "deactivate must preserve all other fields");
    assert!(!after.active);
}

#[tokio::test]
async fn update_rejects_an_unknown_id() {
    let pool = setup_test_db().await;
    let result = do_update_supplier(&pool, uuid::Uuid::new_v4().to_string(), "Ghost".to_string(), None, None, true).await;
    assert!(result.is_err());
}
