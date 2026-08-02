use chrono::Utc;
use serde::Serialize;
use sqlx::SqlitePool;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Manager, State};
use crate::auth::{require_admin, SessionState};

const KEEP_BACKUPS: usize = 30;
const KEEP_PRE_RESTORE_SNAPSHOTS: usize = 5;

// do_restore_backup closes the local sqlite pool partway through (to release
// the file handle before the copy/fsync/rename sequence). A failure before
// that close leaves the pool open and the app otherwise perfectly healthy --
// it's safe (and much friendlier) to just report the error back to the
// caller. A failure from the close onward leaves the pool closed with no way
// to recover short of a restart, so that class of failure must still trigger
// restart_app() the way Task 4 intended.
#[derive(Debug)]
pub(crate) enum RestoreError {
    Recoverable(String),
    PoolClosed(String),
}

impl RestoreError {
    fn message(&self) -> &str {
        match self {
            RestoreError::Recoverable(msg) | RestoreError::PoolClosed(msg) => msg,
        }
    }
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message())
    }
}

// Functions below take a plain `&Path`/`&SqlitePool` rather than an
// `AppHandle` so they're testable with `tempfile::tempdir()`; the
// `#[tauri::command]` wrappers resolve the real paths and delegate.

fn app_backup_dir(app_handle: &AppHandle) -> Result<PathBuf, String> {
    let dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("backups");
    ensure_dir(&dir)?;
    Ok(dir)
}

fn ensure_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())
}

fn quote_sqlite_path(path: &Path) -> String {
    path.display().to_string().replace('\'', "''")
}

// Spawns a fresh copy of this same executable, then exits the current
// process -- the swapped-in database file only takes effect on a full
// restart (a still-open connection pool elsewhere in the process, or the
// webview's own in-memory state, would otherwise keep referencing the old
// data). Spawning first and exiting immediately after means the user
// never sees a stale "please restart" notice they could navigate away
// from -- the restart just happens.
fn restart_app() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).spawn();
    }
    std::process::exit(0);
}

// Both "novapos-backup-{timestamp}.sqlite" and "pre-restore-{timestamp}.sqlite"
// filenames embed the exact creation instant already (see do_backup_now /
// do_restore_backup's safety-snapshot naming) -- parsing it from the
// filename is more portable than filesystem metadata.created() (which is
// unsupported on some platforms/filesystems) and keeps this self-consistent
// with how do_backup_now already reports created_at via Utc::now().
fn parse_timestamp_from_filename(filename: &str) -> Option<chrono::DateTime<Utc>> {
    let stem = filename.strip_suffix(".sqlite")?;
    let ts_str = stem
        .strip_prefix("novapos-backup-")
        .or_else(|| stem.strip_prefix("pre-restore-"))?;
    let naive = chrono::NaiveDateTime::parse_from_str(ts_str, "%Y%m%d-%H%M%S%.f").ok()?;
    Some(naive.and_utc())
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub filename: String,
    pub created_at: String,
    pub size_bytes: u64,
}

fn do_prune_old_backups(dir: &Path) -> std::io::Result<()> {
    let all_sqlite_files: Vec<_> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "sqlite"))
        .collect();

    let mut regular: Vec<_> = all_sqlite_files
        .iter()
        .filter(|e| !e.file_name().to_string_lossy().starts_with("pre-restore-"))
        .collect();
    regular.sort_by_key(|e| e.file_name());
    while regular.len() > KEEP_BACKUPS {
        let oldest = regular.remove(0);
        fs::remove_file(oldest.path())?;
    }

    let mut pre_restore: Vec<_> = all_sqlite_files
        .iter()
        .filter(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"))
        .collect();
    pre_restore.sort_by_key(|e| e.file_name());
    while pre_restore.len() > KEEP_PRE_RESTORE_SNAPSHOTS {
        let oldest = pre_restore.remove(0);
        fs::remove_file(oldest.path())?;
    }

    Ok(())
}

pub(crate) async fn do_backup_now(pool: &SqlitePool, dir: &Path) -> Result<BackupInfo, String> {
    ensure_dir(dir)?;
    let timestamp = Utc::now().format("%Y%m%d-%H%M%S%.f").to_string();
    let filename = format!("novapos-backup-{timestamp}.sqlite");
    let path = dir.join(&filename);

    sqlx::query(&format!("VACUUM INTO '{}'", quote_sqlite_path(&path)))
        .execute(pool)
        .await
        .map_err(|e| format!("VACUUM INTO failed: {e}"))?;

    do_prune_old_backups(dir).map_err(|e| format!("prune failed: {e}"))?;

    let metadata = fs::metadata(&path).map_err(|e| format!("metadata failed for {}: {e}", path.display()))?;
    Ok(BackupInfo {
        filename,
        created_at: Utc::now().to_rfc3339(),
        size_bytes: metadata.len(),
    })
}

#[tauri::command]
pub async fn backup_now(
    app_handle: AppHandle,
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
) -> Result<BackupInfo, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    let dir = app_backup_dir(&app_handle)?;
    do_backup_now(pool.inner(), &dir).await
}

pub(crate) fn do_list_backups(dir: &Path) -> Result<Vec<BackupInfo>, String> {
    ensure_dir(dir)?;
    let mut backups = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "sqlite") {
            let metadata = entry.metadata().map_err(|e| e.to_string())?;
            let created_at = parse_timestamp_from_filename(&entry.file_name().to_string_lossy())
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default();
            backups.push(BackupInfo {
                filename: entry.file_name().to_string_lossy().to_string(),
                created_at,
                size_bytes: metadata.len(),
            });
        }
    }
    backups.sort_by(|a, b| b.filename.cmp(&a.filename));
    Ok(backups)
}

#[tauri::command]
pub fn list_backups(app_handle: AppHandle, session: State<'_, SessionState>) -> Result<Vec<BackupInfo>, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_list_backups(&app_backup_dir(&app_handle)?)
}

// Path-traversal-safe: resolves the requested filename strictly within the
// backup directory, rejecting anything that escapes it (e.g. "../../etc").
fn resolve_backup_path(dir: &Path, filename: &str) -> Result<PathBuf, String> {
    let candidate = dir.join(filename);
    let canonical_dir = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    let canonical_candidate =
        fs::canonicalize(&candidate).map_err(|_| "Backup file not found".to_string())?;
    if !canonical_candidate.starts_with(&canonical_dir) {
        return Err("Invalid backup filename".to_string());
    }
    Ok(canonical_candidate)
}

pub(crate) async fn do_restore_backup(
    pool: SqlitePool,
    dir: &Path,
    db_path: &Path,
    filename: &str,
) -> Result<(), RestoreError> {
    let backup_path = resolve_backup_path(dir, filename).map_err(RestoreError::Recoverable)?;

    // Integrity check before touching the live database. Uses
    // SqliteConnectOptions::filename() (not a "sqlite://{path}" string) since
    // canonicalized paths carry Windows' `\\?\` prefix, which a URL string breaks on.
    let backup_pool = SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&backup_path))
        .await
        .map_err(|e| RestoreError::Recoverable(e.to_string()))?;
    let (check,): (String,) = sqlx::query_as("PRAGMA quick_check")
        .fetch_one(&backup_pool)
        .await
        .map_err(|e| RestoreError::Recoverable(e.to_string()))?;
    backup_pool.close().await;
    if check != "ok" {
        return Err(RestoreError::Recoverable(format!("Backup failed integrity check: {check}")));
    }

    // Safety snapshot of the current (pre-restore) database, so a bad
    // restore is itself recoverable. This is a snapshot of the live state as
    // it is right now, outbox included -- it must NOT have its outbox
    // cleared (only the backup being restored INTO the live slot gets that
    // treatment, below).
    let safety_path = dir.join(format!("pre-restore-{}.sqlite", Utc::now().format("%Y%m%d-%H%M%S%.f")));
    sqlx::query(&format!("VACUUM INTO '{}'", quote_sqlite_path(&safety_path)))
        .execute(&pool)
        .await
        .map_err(|e| RestoreError::Recoverable(e.to_string()))?;

    // The swapped-in file only takes effect after the app restarts. Every
    // failure from this point onward leaves the pool closed with no way to
    // recover short of a restart, so it's reported as RestoreError::PoolClosed.
    pool.close().await;

    // Copy to a temp file in the same directory as db_path (same volume, so
    // the rename below is atomic) rather than copying directly over the live
    // file -- a mid-copy failure (disk full, permission error, power loss)
    // would otherwise leave db_path truncated/corrupted with no open pool to
    // recover from. If the copy fails, db_path is untouched; if it succeeds,
    // the rename either fully replaces db_path or doesn't happen at all.
    let tmp_path = db_path.with_extension("tmp");
    // A previous restore attempt killed mid-copy/transaction could leave a
    // stale rollback-journal sidecar for tmp_path behind; remove it so it
    // isn't replayed against the fresh copy made below (see db.rs's note on
    // journal/WAL sidecars being a hazard for this exact file-swap).
    let _ = fs::remove_file(tmp_path.with_extension("tmp-journal"));
    if let Err(e) = fs::copy(&backup_path, &tmp_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(RestoreError::PoolClosed(e.to_string()));
    }

    // Prune old backups only after the file being restored is safely copied
    // out of the backup directory -- pruning before the copy could delete
    // the very file being restored out from under it if the directory holds
    // more than KEEP_BACKUPS entries (e.g. hand-copied-in backups). Pruning
    // is pure housekeeping, so any failure here (e.g. a Windows AV/indexer
    // lock on some unrelated old file) is logged and swallowed rather than
    // failing an otherwise-successful restore -- the already-good tmp_path
    // copy must not be discarded over a prune error.
    if let Err(e) = do_prune_old_backups(dir) {
        eprintln!("failed to prune old backups after restore: {e}");
    }

    // The backup being restored may still have stale outbox rows in it (e.g.
    // entries already drained once before the backup was taken, or entries
    // that were in-flight). The sync orchestrator drains-and-pushes the
    // outbox before it pulls, and the outbox upserts have no updated-at
    // guard, so resurrecting these would silently re-push stale data and
    // overwrite newer server state. Clear the copy's outbox before it ever
    // becomes the live db -- opened the same way the integrity check above
    // opens a one-off connection to a specific sqlite file path.
    let tmp_pool = SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&tmp_path))
        .await
        .map_err(|e| RestoreError::PoolClosed(e.to_string()))?;
    let clear_result = sqlx::query("DELETE FROM outbox").execute(&tmp_pool).await;
    tmp_pool.close().await;
    if let Err(e) = clear_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(RestoreError::PoolClosed(e.to_string()));
    }

    // fs::copy doesn't guarantee the copied bytes are flushed to stable
    // storage -- fs::rename gives ordering (db_path is never partially
    // written) but not durability. Explicitly sync the temp file's contents
    // before the rename so a power loss immediately after doesn't risk
    // losing data that was never actually written to disk.
    // (Opened with .write(true), not File::open's default read-only mode:
    // Windows' FlushFileBuffers -- which sync_all() calls under the hood --
    // requires a handle opened with write access, and fails with "Access is
    // denied" on a read-only one.)
    if let Err(e) = fs::OpenOptions::new().write(true).open(&tmp_path).and_then(|f| f.sync_all()) {
        let _ = fs::remove_file(&tmp_path);
        return Err(RestoreError::PoolClosed(e.to_string()));
    }
    // A rename immediately after closing the SQLite pool has been observed
    // (rarely, non-reproducibly) to fail with a transient Windows "Access is
    // denied" -- plausibly the OS not having fully released the file handle
    // in the instant pool.close() returned. Retrying a few times with a
    // short delay absorbs that class of flake without masking a genuine,
    // persistent failure (which will still fail after all attempts).
    let mut rename_result = fs::rename(&tmp_path, db_path);
    for _ in 0..4 {
        if rename_result.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        rename_result = fs::rename(&tmp_path, db_path);
    }
    if let Err(e) = rename_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(RestoreError::PoolClosed(e.to_string()));
    }

    Ok(())
}

#[tauri::command]
pub async fn restore_backup(
    app_handle: AppHandle,
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
    filename: String,
) -> Result<(), String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    let dir = app_backup_dir(&app_handle)?;
    let db_path = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join(crate::db::LOCAL_DB_FILENAME);
    // State can't be moved out, but SqlitePool is a cheap Arc handle to clone.
    match do_restore_backup(pool.inner().clone(), &dir, &db_path, &filename).await {
        Ok(()) => {
            // Restart unconditionally on success -- the swapped-in file only
            // takes effect after a full restart.
            restart_app();
        }
        Err(RestoreError::PoolClosed(msg)) => {
            eprintln!("restore_backup failed: {msg}");
            // The local pool is already closed with no way to recover short
            // of a restart -- matches today's behavior for this case.
            restart_app();
            return Err(msg); // unreachable -- restart_app() always exits the process first
        }
        Err(RestoreError::Recoverable(msg)) => {
            eprintln!("restore_backup failed: {msg}");
            // The pool is still open and the app is otherwise perfectly
            // healthy (e.g. a corrupt backup rejected by the integrity
            // check) -- just report the error back to the caller instead of
            // silently relaunching the whole app.
            return Err(msg);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_backup_dir(app_handle: AppHandle, session: State<'_, SessionState>) -> Result<String, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    Ok(app_backup_dir(&app_handle)?.display().to_string())
}

// novapos-specific (no equivalent in the reference app, which has no sync
// layer): lets the frontend warn before a restore discards unpushed local
// changes queued in the outbox.
pub(crate) async fn do_get_pending_sync_count(pool: &SqlitePool) -> Result<i64, String> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox")
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(count)
}

#[tauri::command]
pub async fn get_pending_sync_count(
    pool: State<'_, SqlitePool>,
    session: State<'_, SessionState>,
) -> Result<i64, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_get_pending_sync_count(pool.inner()).await
}

#[cfg(test)]
mod tests {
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
        let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
        let live_pool = connect_creating(&db_path).await;
        sqlx::migrate!("./migrations/sqlite").run(&live_pool).await.unwrap();
        crate::commands::categories::do_create_category(&live_pool, "Live Category".to_string(), 0).await.unwrap();

        let backup_dir = tempdir().unwrap();
        let backup_pool = setup_test_db().await;
        crate::commands::categories::do_create_category(&backup_pool, "Backup Category".to_string(), 0).await.unwrap();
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
        let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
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
        let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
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
        let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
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
        let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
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
            std::fs::create_dir(backup_dir.path().join(format!("novapos-backup-0000{i:02}-000000.sqlite"))).unwrap();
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
        let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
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
        let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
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
}
