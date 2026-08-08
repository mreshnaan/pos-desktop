#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn creates_and_lists_active_categories_ordered_by_sort_order() {
    let pool = setup_test_db().await;
    do_create_category(&pool, "Drinks".to_string(), 2, None).await.unwrap();
    do_create_category(&pool, "Grocery".to_string(), 1, None).await.unwrap();

    let rows = do_list_categories(&pool).await.unwrap();

    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["Grocery", "Drinks"]);
}

#[tokio::test]
async fn deactivate_excludes_a_category_from_list() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "Temp".to_string(), 1, None).await.unwrap();

    do_deactivate_category(&pool, created.id).await.unwrap();

    assert_eq!(do_list_categories(&pool).await.unwrap().len(), 0);
}

#[tokio::test]
async fn update_changes_fields_and_bumps_updated_at() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "Old Name".to_string(), 1, None).await.unwrap();

    let updated = do_update_category(&pool, created.id.clone(), "New Name".to_string(), 5, true, None).await.unwrap();

    assert_eq!(updated.name, "New Name");
    assert_eq!(updated.sort_order, 5);
    assert_ne!(updated.updated_at, created.updated_at);
}

#[tokio::test]
async fn create_update_and_deactivate_each_enqueue_exactly_one_outbox_entry() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "A".to_string(), 1, None).await.unwrap();
    do_update_category(&pool, created.id.clone(), "B".to_string(), 1, true, None).await.unwrap();
    do_deactivate_category(&pool, created.id).await.unwrap();

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'categories'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
}

#[tokio::test]
async fn create_accepts_a_top_level_category_as_the_parent() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();

    let lenovo = do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    assert_eq!(lenovo.parent_id, Some(laptop.id));
}

#[tokio::test]
async fn create_rejects_a_sub_category_as_a_parent() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    let lenovo = do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let result = do_create_category(&pool, "ThinkPad".to_string(), 1, Some(lenovo.id)).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_rejects_an_unknown_parent_id() {
    let pool = setup_test_db().await;

    let result = do_create_category(&pool, "Lenovo".to_string(), 1, Some("does-not-exist".to_string())).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_rejects_a_duplicate_name_among_siblings() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let result = do_create_category(&pool, "Lenovo".to_string(), 2, Some(laptop.id)).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn create_allows_the_same_name_under_different_parents() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    let desktop = do_create_category(&pool, "Desktop".to_string(), 2, None).await.unwrap();
    do_create_category(&pool, "Standard".to_string(), 1, Some(laptop.id)).await.unwrap();

    let result = do_create_category(&pool, "Standard".to_string(), 1, Some(desktop.id)).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn create_rejects_a_duplicate_top_level_name() {
    let pool = setup_test_db().await;
    do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();

    let result = do_create_category(&pool, "laptop".to_string(), 2, None).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn deactivate_is_blocked_while_active_children_exist() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let result = do_deactivate_category(&pool, laptop.id).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn deactivate_succeeds_once_children_are_removed() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    let lenovo = do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();
    do_deactivate_category(&pool, lenovo.id).await.unwrap();

    let result = do_deactivate_category(&pool, laptop.id).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn update_rejects_a_category_becoming_its_own_parent() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();

    let result = do_update_category(&pool, laptop.id.clone(), "Laptop".to_string(), 1, true, Some(laptop.id)).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn update_rejects_assigning_a_parent_to_a_category_that_has_active_children() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();
    let desktop = do_create_category(&pool, "Desktop".to_string(), 2, None).await.unwrap();

    let result = do_update_category(&pool, laptop.id, "Laptop".to_string(), 1, true, Some(desktop.id)).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn update_rejects_setting_active_false_while_active_children_exist() {
    let pool = setup_test_db().await;
    let laptop = do_create_category(&pool, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&pool, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let result = do_update_category(&pool, laptop.id, "Laptop".to_string(), 1, false, None).await;

    assert!(result.is_err());
}
