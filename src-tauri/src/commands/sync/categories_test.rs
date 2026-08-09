#![cfg(test)]

use super::*;
use super::categories::*;
use super::test_support::*;
use crate::commands::categories::do_create_category;
use crate::db::test_helpers::setup_test_db;

#[tokio::test]
async fn drain_and_push_sends_a_pending_category_to_postgres_and_clears_the_outbox() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;
    do_create_category(&local, "Beverages".to_string(), 1, None).await.unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 1);
    let (remaining,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox").fetch_one(&local).await.unwrap();
    assert_eq!(remaining, 0);
    let (remote_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM categories WHERE name = 'Beverages'")
        .fetch_one(&remote)
        .await
        .unwrap();
    assert_eq!(remote_count, 1);
    cleanup_categories(&remote).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_only_category_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;
    sqlx::query("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3)")
        .bind("Snacks")
        .bind(3)
        .bind(true)
        .execute(&remote)
        .await
        .unwrap();

    let applied = pull_categories(&local, &remote).await.unwrap();

    assert_eq!(applied, 1);
    let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE name = 'Snacks'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Snacks");
    cleanup_categories(&remote).await;
}

// Regression test for CRITICAL FIX 1: do_deactivate_category used to enqueue
// a partial payload ({id, active, updatedAt} -- no name/sortOrder), and
// do_drain_and_push used to silently default missing fields to "" / 0 via
// .unwrap_or_default(), so deactivating a category would wipe its name and
// sort_order in the shared Postgres row. This asserts a create-then-deactivate
// round trip preserves name/sort_order in Postgres and only flips `active`.
#[tokio::test]
async fn deactivate_then_drain_preserves_name_and_sort_order_in_postgres() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;

    let created = do_create_category(&local, "Frozen Foods".to_string(), 7, None).await.unwrap();
    do_drain_and_push(&local, &remote).await.unwrap();

    crate::commands::categories::do_deactivate_category(&local, created.id.clone()).await.unwrap();
    do_drain_and_push(&local, &remote).await.unwrap();

    let (name, sort_order, active): (String, i32, bool) = sqlx::query_as(
        "SELECT name, sort_order, active FROM categories WHERE id = $1::uuid",
    )
    .bind(&created.id)
    .fetch_one(&remote)
    .await
    .unwrap();

    assert_eq!(name, "Frozen Foods", "name must survive a deactivate, not get wiped to empty string");
    assert_eq!(sort_order, 7, "sort_order must survive a deactivate, not get wiped to zero");
    assert!(!active, "active must be flipped to false by the deactivate");

    cleanup_categories(&remote).await;
}

// Regression test for CRITICAL FIX 2: do_pull_and_apply used to compare
// Postgres's `updated_at::text` (Postgres's own text rendering, e.g.
// "2026-07-30 12:53:59.229378+00") against locally-stored RFC3339 text
// (e.g. "2026-07-30T12:53:58.207273500+00:00") as plain STRINGS in the
// SQLite upsert's WHERE guard. Because ' ' (0x20) sorts before 'T' (0x54),
// a remote row on the same calendar date always lost that string
// comparison regardless of which was chronologically newer -- so a
// genuinely newer remote update was silently dropped and the row's local
// copy never got updated (with no error and no retry, since the cursor
// still advanced). This test makes a remote update strictly newer (by a
// full second, via a raw SQL bump) than the local copy and asserts it
// wins.
#[tokio::test]
async fn pull_and_apply_lets_a_genuinely_newer_remote_update_win() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;

    let created = do_create_category(&local, "Original Name".to_string(), 1, None).await.unwrap();
    do_drain_and_push(&local, &remote).await.unwrap();

    // Bump the remote row's updated_at strictly into the future (a full
    // second ahead) and change its name, so this is unambiguously the
    // "genuinely newer" remote update the last-write-wins logic must
    // accept.
    sqlx::query("UPDATE categories SET name = $1, updated_at = updated_at + interval '1 second' WHERE id = $2::uuid")
        .bind("Updated From Postgres")
        .bind(&created.id)
        .execute(&remote)
        .await
        .unwrap();

    let applied = pull_categories(&local, &remote).await.unwrap();

    assert_eq!(applied, 1, "the genuinely newer remote row must be counted as applied");
    let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE id = ?")
        .bind(&created.id)
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(
        name, "Updated From Postgres",
        "a remote update that is genuinely newer (by real timestamp comparison) must win locally, \
         even when its Postgres-formatted timestamp text would lexically compare as NOT newer"
    );

    cleanup_categories(&remote).await;
}

// Regression test found live, after Critical Fix 2 landed: an app instance
// that had run the OLD (pre-fix) code at some point can have a
// `sync_state` cursor stored in Postgres's own text format (e.g.
// "2026-07-30 12:26:31.828006+00") rather than RFC3339, since the old
// code round-tripped whatever text format it happened to fetch. The new
// strict `DateTime::parse_from_rfc3339` correctly rejects that as
// unparseable -- but doing so as a hard `Err` broke sync permanently on
// every single tick for any install that had ever run the old code, since
// the malformed value never gets overwritten by a failing call. This
// asserts a malformed stored cursor is treated as "unknown, do a full
// resync" instead.
#[tokio::test]
async fn pull_and_apply_recovers_from_a_malformed_stored_cursor_instead_of_failing_forever() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;

    sqlx::query("INSERT INTO sync_state (key, value) VALUES (?, ?)")
        .bind(SYNC_CURSOR_KEY)
        .bind("2026-07-30 12:26:31.828006+00") // Postgres's own text format, not RFC3339
        .execute(&local)
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3)")
        .bind("Recovered")
        .bind(1)
        .bind(true)
        .execute(&remote)
        .await
        .unwrap();

    let applied = pull_categories(&local, &remote).await.unwrap();

    assert_eq!(applied, 1, "a malformed cursor must trigger a full resync, not an error");
    let (name,): (String,) = sqlx::query_as("SELECT name FROM categories WHERE name = 'Recovered'")
        .fetch_one(&local)
        .await
        .unwrap();
    assert_eq!(name, "Recovered");

    cleanup_categories(&remote).await;
}

// Regression test found by an independent re-review: the cursor fix
// above closed one instance of "unparseable stored timestamp hard-fails
// sync forever", but a LOCAL ROW's own `updated_at` (not just the
// cursor) can carry the same pre-Critical-Fix-2 legacy format -- every
// fresh local INSERT performed by the OLD do_pull_and_apply wrote
// whatever raw text it fetched from Postgres, not RFC3339. This asserts
// pulling a remote update for a row whose LOCAL copy has a malformed
// updated_at self-heals (the remote row wins and gets rewritten in
// RFC3339) instead of hard-failing.
#[tokio::test]
async fn pull_and_apply_recovers_from_a_malformed_local_row_timestamp_instead_of_failing_forever() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;

    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO categories (id, name, sort_order, active, updated_at) VALUES (?, ?, ?, ?, ?)")
        .bind(&id)
        .bind("Poisoned Local Row")
        .bind(1)
        .bind(true)
        .bind("2026-07-30 12:26:31.828006+00") // Postgres's own text format, not RFC3339
        .execute(&local)
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories (id, name, sort_order, active) VALUES ($1::uuid, $2, $3, $4)")
        .bind(&id)
        .bind("Healed From Remote")
        .bind(2)
        .bind(true)
        .execute(&remote)
        .await
        .unwrap();

    let applied = pull_categories(&local, &remote).await.unwrap();

    assert_eq!(applied, 1, "a malformed local row timestamp must let the remote row win, not error");
    let (name, updated_at): (String, String) =
        sqlx::query_as("SELECT name, updated_at FROM categories WHERE id = ?")
            .bind(&id)
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(name, "Healed From Remote");
    assert!(
        chrono::DateTime::parse_from_rfc3339(&updated_at).is_ok(),
        "the row's updated_at must be rewritten in valid RFC3339 after self-healing, got {updated_at:?}"
    );

    cleanup_categories(&remote).await;
}

#[tokio::test]
async fn drain_and_push_preserves_the_parent_child_relationship() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;
    let laptop = do_create_category(&local, "Laptop".to_string(), 1, None).await.unwrap();
    do_create_category(&local, "Lenovo".to_string(), 1, Some(laptop.id.clone())).await.unwrap();

    let pushed = do_drain_and_push(&local, &remote).await.unwrap();

    assert_eq!(pushed, 2);
    let (remote_parent_id,): (Option<String>,) =
        sqlx::query_as("SELECT parent_id::text FROM categories WHERE name = 'Lenovo'")
            .fetch_one(&remote)
            .await
            .unwrap();
    assert_eq!(remote_parent_id, Some(laptop.id));
    cleanup_categories(&remote).await;
}

#[tokio::test]
async fn pull_and_apply_brings_a_remote_parent_child_pair_into_local_sqlite() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;
    let (parent_id,): (uuid::Uuid,) =
        sqlx::query_as("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3) RETURNING id")
            .bind("Laptop")
            .bind(1)
            .bind(true)
            .fetch_one(&remote)
            .await
            .unwrap();
    sqlx::query("INSERT INTO categories (name, sort_order, active, parent_id) VALUES ($1, $2, $3, $4)")
        .bind("Lenovo")
        .bind(1)
        .bind(true)
        .bind(parent_id)
        .execute(&remote)
        .await
        .unwrap();

    let applied = pull_categories(&local, &remote).await.unwrap();

    assert_eq!(applied, 2);
    let (local_parent_id,): (Option<String>,) =
        sqlx::query_as("SELECT parent_id FROM categories WHERE name = 'Lenovo'")
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(local_parent_id, Some(parent_id.to_string()));
    cleanup_categories(&remote).await;
}

#[tokio::test]
async fn pull_and_apply_handles_a_child_row_that_sorts_before_its_parent_by_updated_at() {
    let _guard = categories_test_lock().lock().await;
    let local = setup_test_db().await;
    let remote = test_remote_pool().await;
    cleanup_categories(&remote).await;

    let (parent_id,): (uuid::Uuid,) =
        sqlx::query_as("INSERT INTO categories (name, sort_order, active) VALUES ($1, $2, $3) RETURNING id")
            .bind("Laptop")
            .bind(1)
            .bind(true)
            .fetch_one(&remote)
            .await
            .unwrap();
    sqlx::query("INSERT INTO categories (name, sort_order, active, parent_id) VALUES ($1, $2, $3, $4)")
        .bind("Lenovo")
        .bind(1)
        .bind(true)
        .bind(parent_id)
        .execute(&remote)
        .await
        .unwrap();
    // Simulate the parent being touched again after its child (e.g. the
    // parent deactivated after its child, per the active-children guard) --
    // its updated_at now sorts later than the child's.
    sqlx::query("UPDATE categories SET updated_at = now() + interval '1 second' WHERE id = $1")
        .bind(parent_id)
        .execute(&remote)
        .await
        .unwrap();

    let applied = pull_categories(&local, &remote).await.unwrap();

    assert_eq!(applied, 2);
    let (local_parent_id,): (Option<String>,) =
        sqlx::query_as("SELECT parent_id FROM categories WHERE name = 'Lenovo'")
            .fetch_one(&local)
            .await
            .unwrap();
    assert_eq!(local_parent_id, Some(parent_id.to_string()));
    cleanup_categories(&remote).await;
}
