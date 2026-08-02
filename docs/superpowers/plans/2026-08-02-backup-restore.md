# Local Backup & Restore Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a local SQLite backup/restore feature to novapos, adapted from the sibling `pool-managemnt` project's proven implementation, scoped to the local sync-cache database file with a novapos-specific warning when unpushed outbox entries would be lost.

**Architecture:** A new `src-tauri/src/commands/backup.rs` provides 5 Tauri commands (`backup_now`, `list_backups`, `restore_backup`, `get_backup_dir`, `get_pending_sync_count`), each requiring an admin session via the existing `require_admin`/`SessionState` machinery. `backup_now`/`restore_backup` use SQLite's `VACUUM INTO` for atomic snapshots; `restore_backup` integrity-checks the target file (`PRAGMA quick_check`) and takes an automatic pre-restore safety snapshot before overwriting the live database. A new `src/features/settings/BackupTab.tsx` (4th tab in the existing `SettingsPage.tsx`) drives these via a new `backupRepo` in `src/data/repositories/backup.ts`, following this codebase's existing direct-`invoke()` repository pattern (not a generated commands client).

**Tech Stack:** Rust (Tauri, sqlx, `tempfile` for tests — already a dependency), React + TanStack Query, existing `cargo test`/Vitest suites.

## Global Constraints

- Backup/restore operates ONLY on the local `novapos.sqlite` file — no remote Postgres backup, no change to the sync/outbox mechanism itself.
- All 5 new commands require an admin session server-side (`require_admin`), not just client-side gating — this is a deliberate improvement over the existing `settings.rs` commands' current (client-only) gating, not a regression to match.
- Restoring must warn (not block) when unpushed outbox entries exist, per the confirmed design.
- After every task, run the affected test suite and confirm it passes before committing. Backend: `cd src-tauri && cargo build --tests && cargo test`. Frontend: `npx tsc --noEmit && npm test` from the repo root.

---

### Task 1: Backend — `commands/backup.rs`

**Files:**
- Create: `src-tauri/src/commands/backup.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces: `#[tauri::command] backup_now`, `list_backups`, `restore_backup`, `get_backup_dir`, `get_pending_sync_count`, each requiring an admin session. Response shape (camelCase over the wire, matching this codebase's `#[serde(rename_all = "camelCase")]` convention used throughout, e.g. `CashierSummary`/`ProductSummary` in `models.rs`): `BackupInfo { filename: String, createdAt: String, sizeBytes: u64 }`.
- Consumes: `crate::auth::{require_admin, SessionState}` (existing, from the `server-side-auth-enforcement` work), `crate::db::LOCAL_DB_FILENAME` (existing constant, currently `"novapos.sqlite"`).

- [ ] **Step 1: Write the failing tests**

Create `src-tauri/src/commands/backup.rs` with the full module scaffold, test-first:

```rust
use chrono::Utc;
use serde::Serialize;
use sqlx::SqlitePool;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use crate::auth::{require_admin, SessionState};

const KEEP_BACKUPS: usize = 30;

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

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub filename: String,
    pub created_at: String,
    pub size_bytes: u64,
}

fn do_prune_old_backups(dir: &Path) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "sqlite"))
        .filter(|e| !e.file_name().to_string_lossy().starts_with("pre-restore-"))
        .collect();
    entries.sort_by_key(|e| e.file_name());
    while entries.len() > KEEP_BACKUPS {
        let oldest = entries.remove(0);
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
            let created_at = metadata
                .created()
                .ok()
                .map(|t| chrono::DateTime::<Utc>::from(t).to_rfc3339())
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
) -> Result<(), String> {
    let backup_path = resolve_backup_path(dir, filename)?;

    // Integrity check before touching the live database. Uses
    // SqliteConnectOptions::filename() (not a "sqlite://{path}" string) since
    // canonicalized paths carry Windows' `\\?\` prefix, which a URL string breaks on.
    let backup_pool = SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&backup_path))
        .await
        .map_err(|e| e.to_string())?;
    let (check,): (String,) = sqlx::query_as("PRAGMA quick_check")
        .fetch_one(&backup_pool)
        .await
        .map_err(|e| e.to_string())?;
    backup_pool.close().await;
    if check != "ok" {
        return Err(format!("Backup failed integrity check: {check}"));
    }

    // Safety snapshot of the current (pre-restore) database, so a bad
    // restore is itself recoverable.
    let safety_path = dir.join(format!("pre-restore-{}.sqlite", Utc::now().format("%Y%m%d-%H%M%S%.f")));
    sqlx::query(&format!("VACUUM INTO '{}'", quote_sqlite_path(&safety_path)))
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

    // The swapped-in file only takes effect after the app restarts.
    pool.close().await;
    fs::copy(&backup_path, db_path).map_err(|e| e.to_string())?;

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
    do_restore_backup(pool.inner().clone(), &dir, &db_path, &filename).await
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
    async fn prune_ignores_pre_restore_safety_snapshots() {
        let pool = setup_test_db().await;
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("pre-restore-19990101-000000.sqlite"), "fake").unwrap();
        for _ in 0..35 {
            do_backup_now(&pool, dir.path()).await.unwrap();
        }

        let backups = do_list_backups(dir.path()).unwrap();

        assert!(backups.iter().any(|b| b.filename == "pre-restore-19990101-000000.sqlite"));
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

        assert!(result.is_err());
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
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd src-tauri && cargo test commands::backup`
Expected: compile error or failures — the module doesn't exist as a registered command yet, and the last test needs finishing per the note above before it can even compile.

- [ ] **Step 3: Register the module**

In `src-tauri/src/commands/mod.rs`, add (alphabetically, first in the list):

```rust
pub mod backup;
```

- [ ] **Step 4: Register the 5 commands in `lib.rs`**

In `src-tauri/src/lib.rs`'s `tauri::generate_handler![...]` list, add (grouping with the other early entries, right after the `auth::*` lines is fine, or alphabetically — match whichever the existing list's ordering more closely resembles when you look at it):

```rust
            commands::backup::backup_now,
            commands::backup::list_backups,
            commands::backup::restore_backup,
            commands::backup::get_backup_dir,
            commands::backup::get_pending_sync_count,
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test commands::backup`
Expected: all tests pass, including the finished `pending_sync_count_reflects_outbox_row_count`.

- [ ] **Step 6: Full build and test**

Run: `cd src-tauri && cargo build --tests && cargo test`
Expected: builds clean, all tests pass (existing suite unaffected — this is purely additive).

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/commands/backup.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(backend): add local backup/restore commands"
```

---

### Task 2: Frontend — `backupRepo` and `BackupTab`

**Files:**
- Create: `src/data/repositories/backup.ts`
- Create: `src/features/settings/BackupTab.tsx`
- Modify: `src/features/settings/SettingsPage.tsx`

**Interfaces:**
- Consumes: `backup_now`, `list_backups`, `restore_backup`, `get_backup_dir`, `get_pending_sync_count` (Task 1).
- Produces: `backupRepo` with methods `backupNow()`, `listBackups()`, `restoreBackup(filename)`, `getBackupDir()`, `getPendingSyncCount()`, all returning the camelCase `BackupInfo`/primitive shapes Tauri's serde layer produces directly (no row-shape adapter needed here, unlike `settingsRepo`'s `BusinessSettingsRustRow`/`toBusiness`, since `BackupInfo`'s fields have no `null`-vs-`undefined` mismatch to bridge).

- [ ] **Step 1: Create the repository**

Create `src/data/repositories/backup.ts`:

```typescript
import { invoke } from "@tauri-apps/api/core";

export interface BackupInfo {
  filename: string;
  createdAt: string;
  sizeBytes: number;
}

export const backupRepo = {
  async backupNow(): Promise<BackupInfo> {
    return invoke<BackupInfo>("backup_now");
  },
  async listBackups(): Promise<BackupInfo[]> {
    return invoke<BackupInfo[]>("list_backups");
  },
  async restoreBackup(filename: string): Promise<void> {
    await invoke<void>("restore_backup", { filename });
  },
  async getBackupDir(): Promise<string> {
    return invoke<string>("get_backup_dir");
  },
  async getPendingSyncCount(): Promise<number> {
    return invoke<number>("get_pending_sync_count");
  },
};
```

- [ ] **Step 2: Create `BackupTab.tsx`**

Create `src/features/settings/BackupTab.tsx`:

```tsx
import { useState } from "react";
import { useQuery, useQueryClient, useMutation } from "@tanstack/react-query";
import { backupRepo, type BackupInfo } from "@/data/repositories/backup";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "@/components/ui/dialog";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function BackupTab() {
  const qc = useQueryClient();
  const [restoredFilename, setRestoredFilename] = useState<string | null>(null);
  const [confirmFilename, setConfirmFilename] = useState<string | null>(null);

  const backupsQuery = useQuery({ queryKey: ["backups"], queryFn: () => backupRepo.listBackups() });
  const dirQuery = useQuery({ queryKey: ["backup-dir"], queryFn: () => backupRepo.getBackupDir() });
  const pendingSyncQuery = useQuery({ queryKey: ["pending-sync-count"], queryFn: () => backupRepo.getPendingSyncCount() });

  const backup = useMutation({
    mutationFn: () => backupRepo.backupNow(),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["backups"] }),
  });

  const restore = useMutation({
    mutationFn: (filename: string) => backupRepo.restoreBackup(filename),
    onSuccess: (_data, filename) => {
      setConfirmFilename(null);
      setRestoredFilename(filename);
    },
  });

  if (restoredFilename) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Restore complete</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-sm text-muted-foreground">
            Restored from <span className="font-medium text-foreground">{restoredFilename}</span>. Close and
            reopen NovaPOS for the restored data to take effect.
          </p>
        </CardContent>
      </Card>
    );
  }

  const pendingSyncCount = pendingSyncQuery.data ?? 0;

  return (
    <div className="flex flex-col gap-6">
      <Card>
        <CardHeader>
          <CardTitle>Backup</CardTitle>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          {dirQuery.data && (
            <p className="text-sm text-muted-foreground">Backups are stored at {dirQuery.data}</p>
          )}
          <Button type="button" disabled={backup.isPending || restore.isPending} onClick={() => backup.mutate()} className="self-start">
            Back up now
          </Button>
          {backup.isSuccess && <p className="text-sm text-muted-foreground">Backup created: {backup.data.filename}</p>}
          {backup.error && <p className="text-sm text-destructive">Backup failed: {backup.error.message}</p>}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Restore</CardTitle>
        </CardHeader>
        <CardContent>
          {backupsQuery.isLoading ? (
            <p className="text-sm text-muted-foreground">Loading…</p>
          ) : !backupsQuery.data || backupsQuery.data.length === 0 ? (
            <p className="text-sm text-muted-foreground">No backups yet.</p>
          ) : (
            <div className="flex flex-col gap-2">
              {backupsQuery.data.map((backupInfo: BackupInfo) => (
                <div key={backupInfo.filename} className="flex items-center justify-between rounded-lg border p-2">
                  <div>
                    <p className="text-sm font-medium">{backupInfo.filename}</p>
                    <p className="text-xs text-muted-foreground">
                      {new Date(backupInfo.createdAt).toLocaleString()} · {formatBytes(backupInfo.sizeBytes)}
                    </p>
                  </div>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={backup.isPending || restore.isPending}
                    onClick={() => setConfirmFilename(backupInfo.filename)}
                  >
                    Restore
                  </Button>
                </div>
              ))}
            </div>
          )}
          {restore.error && <p className="mt-2 text-sm text-destructive">Restore failed: {restore.error.message}</p>}
        </CardContent>
      </Card>

      <Dialog open={confirmFilename !== null} onOpenChange={(open) => !open && setConfirmFilename(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Restore from {confirmFilename}?</DialogTitle>
          </DialogHeader>
          <p className="text-sm text-muted-foreground">
            This replaces the current local database with the selected backup. NovaPOS must be closed and reopened
            afterward.
          </p>
          {pendingSyncCount > 0 && (
            <p className="text-sm text-destructive">
              {pendingSyncCount} unsynced change{pendingSyncCount === 1 ? "" : "s"} on this device will be lost.
            </p>
          )}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => setConfirmFilename(null)} disabled={restore.isPending}>
              Cancel
            </Button>
            <Button
              type="button"
              disabled={restore.isPending}
              onClick={() => confirmFilename && restore.mutate(confirmFilename)}
            >
              Confirm restore
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
```

Before finalizing this file, check `src/components/ui/dialog.tsx` exports a `DialogFooter` component (some shadcn setups include it, some don't) — if it's missing, either add it following the same pattern as `DialogHeader` in that file, or replace the `DialogFooter` wrapper with a plain `<div className="flex justify-end gap-2">` around the two buttons instead. Also confirm `Dialog`'s `open`/`onOpenChange` prop usage matches how `CustomerDetailDialog.tsx` already uses it (`<Dialog open={open} onOpenChange={(o) => !o && onClose()}>`) — the sketch above follows that same convention.

- [ ] **Step 3: Wire the tab into `SettingsPage.tsx`**

Update `src/features/settings/SettingsPage.tsx`:

```tsx
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { BusinessTab } from "./BusinessTab";
import { InvoicingTab } from "./InvoicingTab";
import { UsersTab } from "./UsersTab";
import { BackupTab } from "./BackupTab";

export default function SettingsPage() {
  return (
    <div className="max-w-2xl space-y-4">
      <h1 className="text-xl font-bold">Settings</h1>
      <Tabs defaultValue="business">
        <TabsList>
          <TabsTrigger value="business">Business</TabsTrigger>
          <TabsTrigger value="invoicing">Invoicing</TabsTrigger>
          <TabsTrigger value="users">Users</TabsTrigger>
          <TabsTrigger value="backup">Backup</TabsTrigger>
        </TabsList>
        <TabsContent value="business">
          <BusinessTab />
        </TabsContent>
        <TabsContent value="invoicing">
          <InvoicingTab />
        </TabsContent>
        <TabsContent value="users">
          <UsersTab />
        </TabsContent>
        <TabsContent value="backup">
          <BackupTab />
        </TabsContent>
      </Tabs>
    </div>
  );
}
```

- [ ] **Step 4: Run the frontend build and tests**

Run: `npx tsc --noEmit` and `npm test` from the repo root
Expected: no type errors, all existing tests pass. No new frontend tests are required by this plan (this codebase doesn't have component-level tests for every settings tab — `BusinessTab`/`InvoicingTab` don't have dedicated test files either, matching this convention).

- [ ] **Step 5: Commit**

```bash
git add src/data/repositories/backup.ts src/features/settings/BackupTab.tsx src/features/settings/SettingsPage.tsx
git commit -m "feat(frontend): add Backup tab to Settings"
```

---

## Final verification

- [ ] Run the full backend suite: `cd src-tauri && cargo build --tests && cargo test`
- [ ] Run the full frontend suite: `npx tsc --noEmit && npm test && npm run build`
- [ ] Manual verification (this codebase's convention leaves `#[tauri::command]` wrappers untested-by-design, so end-to-end confirmation is manual, same as the `server-side-auth-enforcement` plan): sign in as admin, open Settings → Backup, click "Back up now", confirm a file appears in the list; click "Restore" on it, confirm the warning dialog appears (with the pending-sync-count line if applicable), confirm restoring, and confirm the "Restore complete — close and reopen NovaPOS" state appears.
