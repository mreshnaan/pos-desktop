#![cfg(test)]

use super::*;
use crate::db::test_helpers::setup_test_db;
use tempfile::tempdir;

#[tokio::test]
async fn backup_now_creates_a_restorable_sqlite_file() {
    let pool = setup_test_db().await;
    let dir = tempdir().unwrap();

    let info = do_backup_now(&pool, dir.path()).await.unwrap();

    let path = dir.path().join(&info.filename);
    assert!(path.exists());
    assert!(info.size_bytes > 0);
}

#[tokio::test]
async fn list_backups_returns_only_sqlite_files_newest_first() {
    let pool = setup_test_db().await;
    let dir = tempdir().unwrap();
    let first = do_backup_now(&pool, dir.path()).await.unwrap();
    // Filenames are timestamp-sorted with sub-second precision, so a
    // second real backup a moment later is guaranteed to sort after it.
    let second = do_backup_now(&pool, dir.path()).await.unwrap();
    std::fs::write(dir.path().join("not-a-backup.txt"), "ignore me").unwrap();

    let backups = do_list_backups(dir.path()).unwrap();

    assert_eq!(backups.len(), 2);
    assert_eq!(backups[0].filename, second.filename, "newest backup must be listed first");
    assert!(backups.iter().any(|b| b.filename == first.filename));
}

#[tokio::test]
async fn prune_keeps_only_the_newest_30_backups() {
    let pool = setup_test_db().await;
    let dir = tempdir().unwrap();
    for _ in 0..35 {
        do_backup_now(&pool, dir.path()).await.unwrap();
    }

    let backups = do_list_backups(dir.path()).unwrap();

    assert_eq!(backups.len(), KEEP_BACKUPS);
}

#[tokio::test]
async fn prune_keeps_pre_restore_safety_snapshots_separately_from_regular_backups() {
    let pool = setup_test_db().await;
    let dir = tempdir().unwrap();
    // A pre-restore snapshot with an OLD timestamp -- if pre-restore
    // pruning shared the same 30-item limit as regular backups, this
    // would be evicted by the 35 regular backups created below. It must
    // survive, since its own limit (5) is independent and only enforced
    // once more than 5 pre-restore snapshots exist.
    std::fs::write(dir.path().join("pre-restore-19990101-000000.sqlite"), "fake").unwrap();
    for _ in 0..35 {
        do_backup_now(&pool, dir.path()).await.unwrap();
    }

    let backups = do_list_backups(dir.path()).unwrap();

    assert!(backups.iter().any(|b| b.filename == "pre-restore-19990101-000000.sqlite"));
    assert_eq!(
        backups.iter().filter(|b| b.filename.starts_with("pre-restore-")).count(),
        1,
        "only 1 pre-restore snapshot exists in this test, so none should have been pruned yet"
    );
}

#[tokio::test]
async fn prune_keeps_only_the_newest_5_pre_restore_snapshots() {
    let pool = setup_test_db().await;
    let dir = tempdir().unwrap();
    for i in 0..8 {
        std::fs::write(dir.path().join(format!("pre-restore-1999010{i}-000000.sqlite")), "fake").unwrap();
    }
    do_backup_now(&pool, dir.path()).await.unwrap();

    let backups = do_list_backups(dir.path()).unwrap();

    let pre_restore_count = backups.iter().filter(|b| b.filename.starts_with("pre-restore-")).count();
    assert_eq!(pre_restore_count, KEEP_PRE_RESTORE_SNAPSHOTS);
}

async fn connect_creating(db_path: &Path) -> SqlitePool {
    use sqlx::sqlite::SqliteConnectOptions;
    use std::str::FromStr;
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))
        .unwrap()
        .create_if_missing(true);
    SqlitePool::connect_with(options).await.unwrap()
}

#[tokio::test]
async fn restore_replaces_the_live_db_file_with_the_backup_contents() {
    let live_dir = tempdir().unwrap();
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
    let live_pool = connect_creating(&db_path).await;
    sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();
    crate::commands::categories::do_create_category(&live_pool, "Live Category".to_string(), 0, None).await.unwrap();

    let backup_dir = tempdir().unwrap();
    let backup_pool = setup_test_db().await;
    crate::commands::categories::do_create_category(&backup_pool, "Backup Category".to_string(), 0, None).await.unwrap();
    let info = do_backup_now(&backup_pool, backup_dir.path()).await.unwrap();

    do_restore_backup(live_pool, backup_dir.path(), &db_path, &info.filename).await.unwrap();

    let restored_pool = SqlitePool::connect(&format!("sqlite://{}", db_path.display())).await.unwrap();
    let categories = crate::commands::categories::do_list_categories(&restored_pool).await.unwrap();
    assert_eq!(categories.len(), 1);
    assert_eq!(categories[0].name, "Backup Category", "the live db must now contain the backup's data, not its own");
}

#[tokio::test]
async fn restore_clears_the_outbox_of_the_restored_backup() {
    let live_dir = tempdir().unwrap();
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
    let live_pool = connect_creating(&db_path).await;
    sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();

    let backup_dir = tempdir().unwrap();
    let backup_pool = setup_test_db().await;
    // Simulate stale outbox rows that were already sitting in the backup
    // at the time it was taken (e.g. drained once before the backup, or
    // in-flight). Restoring must not resurrect these, since they'd get
    // re-pushed on next sync and unconditionally overwrite newer server
    // data (the outbox upserts have no updated-at guard).
    sqlx::query(
        "INSERT INTO outbox (table_name, op, entity_id, payload_json, client_updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind("categories")
    .bind("upsert")
    .bind("some-id")
    .bind("{}")
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&backup_pool)
    .await
    .unwrap();
    let info = do_backup_now(&backup_pool, backup_dir.path()).await.unwrap();

    do_restore_backup(live_pool, backup_dir.path(), &db_path, &info.filename).await.unwrap();

    let restored_pool = SqlitePool::connect(&format!("sqlite://{}", db_path.display())).await.unwrap();
    let count = do_get_pending_sync_count(&restored_pool).await.unwrap();
    assert_eq!(count, 0, "restoring a backup must not resurrect stale outbox rows");
}

#[tokio::test]
async fn restore_does_not_clear_the_pre_restore_safety_snapshots_outbox() {
    let live_dir = tempdir().unwrap();
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
    let live_pool = connect_creating(&db_path).await;
    sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();
    // The live db (about to be replaced) has its own outbox row, which
    // must survive unmodified in the pre-restore safety snapshot -- that
    // snapshot is a record of the current live state, not something being
    // restored into the live slot.
    sqlx::query(
        "INSERT INTO outbox (table_name, op, entity_id, payload_json, client_updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind("categories")
    .bind("upsert")
    .bind("live-id")
    .bind("{}")
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&live_pool)
    .await
    .unwrap();

    let backup_dir = tempdir().unwrap();
    let backup_pool = setup_test_db().await;
    let info = do_backup_now(&backup_pool, backup_dir.path()).await.unwrap();

    do_restore_backup(live_pool, backup_dir.path(), &db_path, &info.filename).await.unwrap();

    let backups = do_list_backups(backup_dir.path()).unwrap();
    let safety_snapshot = backups
        .iter()
        .find(|b| b.filename.starts_with("pre-restore-"))
        .expect("a pre-restore safety snapshot must have been created");
    let safety_pool = SqlitePool::connect(&format!(
        "sqlite://{}",
        backup_dir.path().join(&safety_snapshot.filename).display()
    ))
    .await
    .unwrap();
    let count = do_get_pending_sync_count(&safety_pool).await.unwrap();
    assert_eq!(count, 1, "the pre-restore safety snapshot must preserve its outbox contents unmodified");
}

#[tokio::test]
async fn restore_prunes_old_pre_restore_safety_snapshots() {
    let backup_dir = tempdir().unwrap();
    let backup_pool = setup_test_db().await;
    let info = do_backup_now(&backup_pool, backup_dir.path()).await.unwrap();

    // 8 stale pre-restore snapshots already sitting in the backup dir, as
    // if several prior restores in this session were never pruned (the
    // I2 bug: do_prune_old_backups was only ever called from
    // do_backup_now, never from do_restore_backup).
    for i in 0..8 {
        std::fs::write(backup_dir.path().join(format!("pre-restore-1999010{i}-000000.sqlite")), "fake").unwrap();
    }

    let live_dir = tempdir().unwrap();
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
    let live_pool = connect_creating(&db_path).await;
    sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();

    do_restore_backup(live_pool, backup_dir.path(), &db_path, &info.filename).await.unwrap();

    let backups = do_list_backups(backup_dir.path()).unwrap();
    let pre_restore_snapshots: Vec<_> =
        backups.iter().filter(|b| b.filename.starts_with("pre-restore-")).collect();
    assert_eq!(
        pre_restore_snapshots.len(),
        KEEP_PRE_RESTORE_SNAPSHOTS,
        "do_restore_backup must prune old pre-restore snapshots after creating a new one"
    );
    // The 8 seeded snapshots above are all identifiable by their
    // hardcoded "1999" year. Filenames are timestamp-sorted, so pruning
    // by oldest-first should keep the just-created snapshot (from this
    // very restore) over the stale 1999 ones -- this fails if pruning
    // instead discarded the fresh snapshot while keeping old fakes.
    assert!(
        pre_restore_snapshots.iter().any(|b| !b.filename.contains("1999")),
        "the just-created pre-restore snapshot must survive pruning, not just any 5 snapshots: {:?}",
        pre_restore_snapshots.iter().map(|b| &b.filename).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn restore_succeeds_even_if_pruning_old_backups_fails() {
    let live_dir = tempdir().unwrap();
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
    let live_pool = connect_creating(&db_path).await;
    sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();

    let backup_dir = tempdir().unwrap();
    let backup_pool = setup_test_db().await;
    let info = do_backup_now(&backup_pool, backup_dir.path()).await.unwrap();

    // Force do_prune_old_backups to fail: create enough regular backups
    // to exceed KEEP_BACKUPS, with the oldest one (sorted first
    // alphabetically, since pruning removes oldest-by-filename first)
    // being a directory rather than a file -- fs::remove_file on a
    // directory fails, simulating e.g. a Windows AV/indexer lock on some
    // unrelated old backup file.
    for i in 0..KEEP_BACKUPS {
        let name = format!("{}-backup-0000{i:02}-000000.sqlite", crate::branding::APP_SHORT_NAME);
        std::fs::create_dir(backup_dir.path().join(name)).unwrap();
    }

    let result = do_restore_backup(live_pool, backup_dir.path(), &db_path, &info.filename).await;

    assert!(result.is_ok(), "a prune failure must not fail an otherwise-successful restore: {result:?}");
}

#[tokio::test]
async fn restore_rejects_a_path_traversal_filename() {
    let pool = setup_test_db().await;
    let dir = tempdir().unwrap();
    do_backup_now(&pool, dir.path()).await.unwrap();

    let result = resolve_backup_path(dir.path(), "../../../../etc/passwd");

    assert!(result.is_err());
}

#[tokio::test]
async fn restore_rejects_a_backup_that_fails_integrity_check() {
    let live_dir = tempdir().unwrap();
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
    let live_pool = connect_creating(&db_path).await;
    sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();

    let backup_dir = tempdir().unwrap();
    std::fs::write(backup_dir.path().join("corrupt.sqlite"), b"not a real sqlite file").unwrap();

    let result = do_restore_backup(live_pool, backup_dir.path(), &db_path, "corrupt.sqlite").await;

    // This must be the recoverable variant -- both the backup-pool
    // connect attempt and the quick_check itself run before the local
    // pool is ever closed, so the app is still healthy and
    // restore_backup must NOT restart, just report the error.
    match result {
        Err(RestoreError::Recoverable(_)) => {}
        other => panic!("expected RestoreError::Recoverable, got {other:?}"),
    }
}

#[tokio::test]
async fn restore_reports_a_pool_closed_error_for_failures_after_the_pool_closes() {
    let live_dir = tempdir().unwrap();
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
    let live_pool = connect_creating(&db_path).await;
    sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();

    let backup_dir = tempdir().unwrap();
    // A valid, empty sqlite file -- passes the integrity check (a fresh
    // db is structurally fine) -- but with none of the app's tables,
    // including no outbox table. This forces the outbox-clearing DELETE,
    // which runs after do_restore_backup has already closed the local
    // pool, to fail, exercising the PoolClosed classification.
    let backup_path = backup_dir.path().join("no-outbox-table.sqlite");
    let empty_pool = connect_creating(&backup_path).await;
    empty_pool.close().await;

    let result = do_restore_backup(live_pool, backup_dir.path(), &db_path, "no-outbox-table.sqlite").await;

    match result {
        Err(RestoreError::PoolClosed(_)) => {}
        other => panic!("expected RestoreError::PoolClosed, got {other:?}"),
    }
}

#[tokio::test]
async fn pending_sync_count_reflects_outbox_row_count() {
    let pool = setup_test_db().await;

    assert_eq!(do_get_pending_sync_count(&pool).await.unwrap(), 0);

    // Insert directly rather than going through enqueue_outbox_tx (which
    // takes an open transaction meant to be shared with a real write) --
    // this test only needs a row to exist in the table, not a realistic
    // business-logic call site.
    sqlx::query(
        "INSERT INTO outbox (table_name, op, entity_id, payload_json, client_updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind("categories")
    .bind("upsert")
    .bind("some-id")
    .bind("{}")
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(do_get_pending_sync_count(&pool).await.unwrap(), 1);
}
