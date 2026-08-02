#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn creates_and_lists_active_categories_ordered_by_sort_order() {
    let pool = setup_test_db().await;
    do_create_category(&pool, "Drinks".to_string(), 2).await.unwrap();
    do_create_category(&pool, "Grocery".to_string(), 1).await.unwrap();

    let rows = do_list_categories(&pool).await.unwrap();

    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["Grocery", "Drinks"]);
}

#[tokio::test]
async fn deactivate_excludes_a_category_from_list() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "Temp".to_string(), 1).await.unwrap();

    do_deactivate_category(&pool, created.id).await.unwrap();

    assert_eq!(do_list_categories(&pool).await.unwrap().len(), 0);
}

#[tokio::test]
async fn update_changes_fields_and_bumps_updated_at() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "Old Name".to_string(), 1).await.unwrap();

    let updated = do_update_category(&pool, created.id.clone(), "New Name".to_string(), 5, true).await.unwrap();

    assert_eq!(updated.name, "New Name");
    assert_eq!(updated.sort_order, 5);
    assert_ne!(updated.updated_at, created.updated_at);
}

#[tokio::test]
async fn create_update_and_deactivate_each_enqueue_exactly_one_outbox_entry() {
    let pool = setup_test_db().await;
    let created = do_create_category(&pool, "A".to_string(), 1).await.unwrap();
    do_update_category(&pool, created.id.clone(), "B".to_string(), 1, true).await.unwrap();
    do_deactivate_category(&pool, created.id).await.unwrap();

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox WHERE table_name = 'categories'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
}
