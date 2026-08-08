use chrono::Utc;
use serde::Serialize;
use sqlx::SqlitePool;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, State};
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

fn app_backup_dir(_app_handle: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::db::data_dir()
        .map_err(|e| e.to_string())?
        .join(crate::branding::BACKUP_DIR_NAME);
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

// Both "{APP_SHORT_NAME}-backup-{timestamp}.sqlite" and
// "pre-restore-{timestamp}.sqlite" filenames embed the exact creation
// instant already (see do_backup_now / do_restore_backup's safety-snapshot
// naming) -- parsing it from the filename is more portable than filesystem
// metadata.created() (which is unsupported on some platforms/filesystems)
// and keeps this self-consistent with how do_backup_now already reports
// created_at via Utc::now().
fn parse_timestamp_from_filename(filename: &str) -> Option<chrono::DateTime<Utc>> {
    let stem = filename.strip_suffix(".sqlite")?;
    let ts_str = stem
        .strip_prefix(&format!("{}-backup-", crate::branding::APP_SHORT_NAME))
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
    let filename = format!("{}-backup-{timestamp}.sqlite", crate::branding::APP_SHORT_NAME);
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
    let db_path = crate::db::data_dir()
        .map_err(|e| e.to_string())?
        .join(crate::branding::DB_FILENAME);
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
#[path = "backup_test.rs"]
mod tests;
