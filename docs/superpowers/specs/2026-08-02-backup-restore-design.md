# Local backup & restore — design

## Context

Requested: a "Backup & Restore" feature matching the one already built and
working in the sibling `pool-managemnt` project
(`C:\Users\mresh\Desktop\pool-managemnt\apps\desktop`), which lets an admin
snapshot the local SQLite database to a file and restore from a previous
snapshot, all from within the app.

Investigation of the reference implementation
(`src-tauri/src/commands/backup.rs`, `src/components/views/BackupSettingsView.tsx`,
`e2e/specs/11-backup-restore.spec.ts`) found a solid, well-tested pattern:
`VACUUM INTO` for atomic, consistent snapshots; a `PRAGMA quick_check`
integrity check before ever touching the live database; a "pre-restore"
safety snapshot taken automatically so a bad restore is itself recoverable;
path-traversal-safe filename resolution (a requested filename must resolve
strictly inside the backup directory); pruning to the newest 30 backups
(the pre-restore safety snapshots are exempt from pruning); and full test
coverage on every `do_*` function.

**Key architectural difference from the reference app**: pool-management is
local-only SQLite — backing up its one database file backs up all the
business data. novapos's local SQLite (`novapos.sqlite`) is a **sync
cache/outbox**, not the source of truth — the real shared data lives in
remote Postgres, and local writes queue in an `outbox` table until pushed.
Confirmed with the user: backup/restore here is explicitly scoped to the
**local device's SQLite file only** (matching the reference pattern
exactly), not a full business-data backup — but this means a restore can
discard local outbox entries that were never pushed to Postgres, which the
reference app has no equivalent risk for. Confirmed handling: **warn, but
allow** — surface a "N unsynced changes will be lost" warning before
restore proceeds, don't block it.

Also confirmed: the new commands get real server-side `require_admin`
enforcement from day one (using the `SessionState` machinery added in the
`server-side-auth-enforcement` work), rather than matching the weaker
client-side-only gating the existing `settings.rs` commands currently have.
And the feature lives as a 4th tab inside the existing `SettingsPage.tsx`
(alongside Business/Invoicing/Users), not a new standalone top-level nav
item — matching novapos's existing convention.

## Goals

1. An admin can create a timestamped snapshot of the local `novapos.sqlite`
   file from within the app, and see a list of existing snapshots (name,
   created-at, size).
2. An admin can restore the local database from any listed snapshot, with
   an integrity check before restoring and an automatic pre-restore safety
   snapshot so a bad restore is itself recoverable.
3. If unpushed outbox entries exist, restoring warns the user how many
   would be lost, but does not block the action.
4. All 5 new commands (`backup_now`, `list_backups`, `restore_backup`,
   `get_backup_dir`, `get_pending_sync_count`) require an admin session
   server-side, not just client-side gating.
5. Old snapshots are pruned automatically (keep newest 30), except
   pre-restore safety snapshots, which are never auto-pruned.

## Non-goals

- No remote/Postgres-level backup — explicitly scoped to the local SQLite
  file only, per the user's choice.
- No change to the sync/outbox mechanism itself, or to what happens on the
  next `pull_and_apply` after a restore (a restored file's old sync
  cursors naturally trigger re-pulling anything newer from Postgres — this
  is already correct, self-healing behavior of the existing sync design,
  nothing new to build).
- No automated/scheduled backups — manual "Back up now" only, matching the
  reference app.
- No e2e test in this spec — the user chose to sequence e2e test
  infrastructure as a separate, later piece of work. This feature ships
  with the same backend unit-test coverage the reference app has; an e2e
  spec for it can be added once that infrastructure exists.

## Design

### Backend: `src-tauri/src/commands/backup.rs` (new file)

Directly adapted from the reference implementation:

```rust
use chrono::Utc;
use serde::Serialize;
use sqlx::SqlitePool;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use crate::auth::{require_admin, SessionState};

const KEEP_BACKUPS: usize = 30;

fn app_backup_dir(app_handle: &AppHandle) -> Result<PathBuf, String> { /* app_data_dir().join("backups") */ }
fn ensure_dir(dir: &Path) -> Result<(), String> { /* fs::create_dir_all */ }
fn quote_sqlite_path(path: &Path) -> String { /* escape ' for VACUUM INTO */ }

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct BackupInfo {
    pub filename: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "sizeBytes")]
    pub size_bytes: u64,
}

fn do_prune_old_backups(dir: &Path) -> std::io::Result<()> { /* keep newest KEEP_BACKUPS, skip "pre-restore-" prefix */ }

pub(crate) async fn do_backup_now(pool: &SqlitePool, dir: &Path) -> Result<BackupInfo, String> {
    // filename: "novapos-backup-{timestamp}.sqlite" (no branding module in
    // this project, unlike the reference app -- hardcode the "novapos" prefix)
    // VACUUM INTO, then prune, then stat the file for size/timestamp
}

#[tauri::command]
pub async fn backup_now(app_handle: AppHandle, pool: State<'_, SqlitePool>, session: State<'_, SessionState>) -> Result<BackupInfo, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    let dir = app_backup_dir(&app_handle)?;
    do_backup_now(pool.inner(), &dir).await
}

pub(crate) fn do_list_backups(dir: &Path) -> Result<Vec<BackupInfo>, String> { /* same as reference */ }

#[tauri::command]
pub fn list_backups(app_handle: AppHandle, session: State<'_, SessionState>) -> Result<Vec<BackupInfo>, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_list_backups(&app_backup_dir(&app_handle)?)
}

fn resolve_backup_path(dir: &Path, filename: &str) -> Result<PathBuf, String> { /* same path-traversal-safe resolution as reference */ }

pub(crate) async fn do_restore_backup(pool: SqlitePool, dir: &Path, db_path: &Path, filename: &str) -> Result<(), String> {
    // same as reference: resolve path, integrity check via PRAGMA quick_check,
    // pre-restore safety snapshot via VACUUM INTO, pool.close(), fs::copy
}

#[tauri::command]
pub async fn restore_backup(app_handle: AppHandle, pool: State<'_, SqlitePool>, session: State<'_, SessionState>, filename: String) -> Result<(), String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    let dir = app_backup_dir(&app_handle)?;
    let db_path = app_handle.path().app_data_dir().map_err(|e| e.to_string())?.join(crate::db::LOCAL_DB_FILENAME);
    do_restore_backup(pool.inner().clone(), &dir, &db_path, &filename).await
}

#[tauri::command]
pub fn get_backup_dir(app_handle: AppHandle, session: State<'_, SessionState>) -> Result<String, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    Ok(app_backup_dir(&app_handle)?.display().to_string())
}

// New, novapos-specific: lets the frontend warn before a restore discards
// unpushed local changes.
pub(crate) async fn do_get_pending_sync_count(pool: &SqlitePool) -> Result<i64, String> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox")
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(count)
}

#[tauri::command]
pub async fn get_pending_sync_count(pool: State<'_, SqlitePool>, session: State<'_, SessionState>) -> Result<i64, String> {
    require_admin(session.0.lock().unwrap().as_ref())?;
    do_get_pending_sync_count(pool.inner()).await
}
```

Registration: `pub mod backup;` in `commands/mod.rs`; all 5 commands added
to `lib.rs`'s `generate_handler!` list.

### Frontend: `src/features/settings/BackupTab.tsx` (new file)

Same React Query shape as the reference `BackupSettingsView.tsx`
(`useQuery` for `listBackups`/`getBackupDir`/`get_pending_sync_count`,
`useMutation` for `backupNow`/`restoreBackup`), with one addition: before
calling `restore.mutate(filename)`, if `pendingSyncCount > 0`, show a
confirmation step ("N unsynced change(s) on this device will be lost if
you restore. Continue?") and only proceed on explicit confirm. After a
successful restore, same "Restore complete — close and reopen NovaPOS"
terminal state as the reference app (the pool is closed by `restore_backup`,
so the app is unusable until a real restart).

`SettingsPage.tsx` gains a 4th tab:

```tsx
<TabsTrigger value="backup">Backup</TabsTrigger>
...
<TabsContent value="backup">
  <BackupTab />
</TabsContent>
```

### Testing approach

Same test suite shape as the reference app's `backup.rs` (all against a
`tempfile::tempdir()` and `setup_test_db()`, no Tauri test harness needed
since every `do_*` function takes plain `&Path`/`&SqlitePool` arguments):

- `backup_now_creates_a_restorable_sqlite_file`
- `list_backups_returns_only_sqlite_files_newest_first`
- `prune_keeps_only_the_newest_30_backups`
- `prune_ignores_pre_restore_safety_snapshots`
- `restore_replaces_the_live_db_file_with_the_backup_contents`
- `restore_rejects_a_path_traversal_filename`
- `restore_rejects_a_backup_that_fails_integrity_check`
- New for novapos: `pending_sync_count_reflects_outbox_row_count` (insert
  N outbox rows, assert the count matches; zero rows → zero count)

No automated test for the 5 `#[tauri::command]` wrappers themselves,
consistent with this codebase's established convention (wrappers are
thin/trusted plumbing; `do_*` functions carry the real coverage) — same
convention the `server-side-auth-enforcement` work followed for
`require_admin`'s call sites.
