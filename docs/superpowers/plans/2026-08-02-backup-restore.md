# Local Backup & Restore Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a local SQLite backup/restore feature to novapos, adapted from the sibling `pool-managemnt` project's proven implementation, scoped to the local sync-cache database file with a novapos-specific warning when unpushed outbox entries would be lost.

**Architecture:** A new `src-tauri/src/commands/backup.rs` provides 5 Tauri commands (`backup_now`, `list_backups`, `restore_backup`, `get_backup_dir`, `get_pending_sync_count`), each requiring an admin session via the existing `require_admin`/`SessionState` machinery. `backup_now`/`restore_backup` use SQLite's `VACUUM INTO` for atomic snapshots; `restore_backup` integrity-checks the target file (`PRAGMA quick_check`) and takes an automatic pre-restore safety snapshot before overwriting the live database. A new `src/features/settings/BackupTab.tsx` (4th tab in the existing `SettingsPage.tsx`) drives these via a new `backupRepo` in `src/data/repositories/backup.ts`, following this codebase's existing direct-`invoke()` repository pattern (not a generated commands client).

**Tech Stack:** Rust (Tauri, sqlx, `tempfile` for tests — already a dependency), React + TanStack Query, existing `cargo test`/Vitest suites.

## Global Constraints

- Backup/restore operates ONLY on the local `novapos.sqlite` file — no remote Postgres backup, no change to the sync/outbox mechanism itself.
- All 5 new commands require an admin session server-side (`require_admin`), not just client-side gating — this is a deliberate improvement over the existing `settings.rs` commands' current (client-only) gating, not a regression to match.
- Restoring must warn (not block) when unpushed outbox entries exist, per the confirmed design.
- After every task, run the affected test suite and confirm it passes before committing. Backend: `cd src-tauri && cargo build --tests && cargo test`. Frontend: `npx tsc --noEmit -p tsconfig.app.json && npm test` from the repo root.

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

Run: `npx tsc --noEmit -p tsconfig.app.json` and `npm test` from the repo root
Expected: no type errors, all existing tests pass. No new frontend tests are required by this plan (this codebase doesn't have component-level tests for every settings tab — `BusinessTab`/`InvoicingTab` don't have dedicated test files either, matching this convention).

- [ ] **Step 5: Commit**

```bash
git add src/data/repositories/backup.ts src/features/settings/BackupTab.tsx src/features/settings/SettingsPage.tsx
git commit -m "feat(frontend): add Backup tab to Settings"
```

---

### Task 3: Address whole-branch review findings

The final whole-branch review (after Tasks 1-2 were each individually approved) found two Important gaps only visible from the cumulative view, plus several Minor hardening items the user asked to fix as well.

**Files:**
- Modify: `src-tauri/src/commands/backup.rs`
- Modify: `src-tauri/src/features/settings/BackupTab.tsx` (path shown as under `src-tauri/` is a typo-guard for the implementer — this file is under `src/features/settings/BackupTab.tsx`, same as Task 2)
- Create: `src/features/settings/BackupTab.test.tsx`

**Interfaces:** None new — this task only changes internals of the existing 5 backend commands and the existing `BackupTab` component; no signature changes visible to other files.

- [ ] **Step 1: Fix the stale pending-sync-count warning (Important #1)**

In `src/features/settings/BackupTab.tsx`, the `pendingSyncQuery` currently inherits the app-wide default `staleTime` (60 seconds, set in `src/app/App.tsx`), so a cached "0" can be shown even after new unsynced changes have accumulated since the last fetch. Force this specific query to always refetch on mount and whenever the confirm dialog opens.

Replace:

```tsx
  const pendingSyncQuery = useQuery({ queryKey: ["pending-sync-count"], queryFn: () => backupRepo.getPendingSyncCount() });
```

with:

```tsx
  const pendingSyncQuery = useQuery({
    queryKey: ["pending-sync-count"],
    queryFn: () => backupRepo.getPendingSyncCount(),
    staleTime: 0,
    refetchOnMount: "always",
  });
```

Then, so the count shown is the count AT THE MOMENT the confirm dialog opens (not just at component mount), refetch it explicitly when a restore is requested. Replace:

```tsx
                    onClick={() => setConfirmFilename(backupInfo.filename)}
```

with:

```tsx
                    onClick={() => {
                      setConfirmFilename(backupInfo.filename);
                      void pendingSyncQuery.refetch();
                    }}
```

- [ ] **Step 2: Force an automatic app restart after a successful restore (Important #2)**

Rather than relying on the user to notice a "close and reopen" message that can be navigated away from, make `restore_backup` restart the app itself once the file swap succeeds — no plugin dependency needed, just relaunch the current executable and exit.

In `src-tauri/src/commands/backup.rs`, add near the top (after the existing `use` lines):

```rust
use std::process::Command;
```

Add a new helper function, right after `quote_sqlite_path`:

```rust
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
```

Update the `restore_backup` command wrapper. Replace:

```rust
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
```

with:

```rust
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
    do_restore_backup(pool.inner().clone(), &dir, &db_path, &filename).await?;
    restart_app();
    Ok(()) // unreachable -- restart_app() always exits the process first
}
```

**Note for the implementer**: `restart_app()` calls `std::process::exit(0)`, which terminates the process immediately and unconditionally — the `Ok(())` after it is unreachable in practice (kept only so the function still type-checks as returning `Result<(), String>`). This means the frontend's `restore.mutate(...)` promise will almost certainly never resolve, because the whole process (including the webview serving the frontend) exits before the IPC response is delivered. This is intentional and is why Step 3 changes the frontend's success-handling copy.

Do NOT add `tauri-plugin-process` or attempt to use a `ProcessExt`/`AppHandle::restart()`-style API for this — the manual `Command::new(exe).spawn()` + `std::process::exit(0)` approach above is deliberately dependency-free and doesn't require verifying an external crate's exact API surface.

- [ ] **Step 3: Update the frontend restore-success copy**

Since restore now restarts the app automatically, the "close and reopen" instruction is stale, and — because the process exits before the promise resolves — the `restore` mutation's `onSuccess` callback may never actually fire in practice. Show a message immediately when the restore is initiated instead of waiting for it to resolve.

In `src/features/settings/BackupTab.tsx`, replace the `restore` mutation:

```tsx
  const restore = useMutation({
    mutationFn: (filename: string) => backupRepo.restoreBackup(filename),
    onSuccess: (_data, filename) => {
      setConfirmFilename(null);
      setRestoredFilename(filename);
    },
  });
```

with:

```tsx
  const restore = useMutation({
    mutationFn: (filename: string) => backupRepo.restoreBackup(filename),
    onMutate: (filename) => {
      // The app restarts automatically once the restore succeeds (see
      // restore_backup/restart_app in backup.rs) -- the whole process,
      // including this webview, exits before the command's response can
      // reach the frontend. Show the "in progress" state as soon as the
      // restore is requested, not on a promise resolution that will
      // usually never arrive.
      setRestoredFilename(filename);
    },
  });
```

And replace the terminal-state JSX:

```tsx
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
```

with:

```tsx
  if (restoredFilename) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Restoring…</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-sm text-muted-foreground">
            Restoring from <span className="font-medium text-foreground">{restoredFilename}</span>. NovaPOS will
            restart automatically in a moment.
          </p>
          {restore.isError && (
            <p className="mt-2 text-sm text-destructive">
              Restore failed: {restore.error.message}. NovaPOS was not restarted.
            </p>
          )}
        </CardContent>
      </Card>
    );
  }
```

(The `restore.isError` branch handles the case where `restore_backup` returns an `Err` before ever reaching `restart_app()` — e.g. a failed integrity check — so the user isn't left staring at a "restarting…" message forever if the restore never actually succeeded.)

- [ ] **Step 4: `fsync` the temp file before renaming (Minor #3)**

In `src-tauri/src/commands/backup.rs`, `do_restore_backup` currently does `fs::copy` then `fs::rename` with no explicit flush — `fs::rename` guarantees ordering (the destination is never partially written) but not durability (a power loss right after the rename could still lose the temp file's data if it was never flushed to disk). Add an explicit sync.

Replace:

```rust
    let tmp_path = db_path.with_extension("tmp");
    if let Err(e) = fs::copy(&backup_path, &tmp_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }
    fs::rename(&tmp_path, db_path).map_err(|e| e.to_string())?;

    Ok(())
```

with:

```rust
    let tmp_path = db_path.with_extension("tmp");
    if let Err(e) = fs::copy(&backup_path, &tmp_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }
    // fs::copy doesn't guarantee the copied bytes are flushed to stable
    // storage -- fs::rename gives ordering (db_path is never partially
    // written) but not durability. Explicitly sync the temp file's contents
    // before the rename so a power loss immediately after doesn't risk
    // losing data that was never actually written to disk.
    if let Err(e) = fs::File::open(&tmp_path).and_then(|f| f.sync_all()) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }
    if let Err(e) = fs::rename(&tmp_path, db_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }

    Ok(())
```

(This also folds in the tmp-file cleanup on rename failure from Minor #8 — see Step 6 below for the retry-with-backoff half of that same finding.)

- [ ] **Step 5: Parse `created_at` from the filename instead of filesystem metadata (Minor #4)**

`do_list_backups` currently uses `metadata.created()`, which falls back to an empty string on failure (rendering as "Invalid Date" in the UI) and is inconsistent with `do_backup_now`, which uses `Utc::now()`. Both `novapos-backup-{timestamp}.sqlite` and `pre-restore-{timestamp}.sqlite` filenames already embed the exact creation instant — parse it from there instead, which is portable and self-consistent.

Add a new helper function in `src-tauri/src/commands/backup.rs`, after `quote_sqlite_path`:

```rust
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
```

In `do_list_backups`, replace:

```rust
            let metadata = entry.metadata().map_err(|e| e.to_string())?;
            let created_at = metadata
                .created()
                .ok()
                .map(|t| chrono::DateTime::<Utc>::from(t).to_rfc3339())
                .unwrap_or_default();
```

with:

```rust
            let metadata = entry.metadata().map_err(|e| e.to_string())?;
            let created_at = parse_timestamp_from_filename(&entry.file_name().to_string_lossy())
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default();
```

- [ ] **Step 6: Retry `fs::rename` on transient failure, and give pre-restore snapshots their own retention limit (Minor #5, #8)**

Two independent small changes in the same area of `src-tauri/src/commands/backup.rs`:

First, add a bounded retry around the rename specifically (the observed failure mode during Task 1's review was a transient Windows `Access is denied` immediately after `pool.close()`, which didn't reproduce across several reruns — a short retry absorbs exactly that class of flake without masking a genuine, persistent failure). Replace the rename block from Step 4 one more time:

```rust
    if let Err(e) = fs::rename(&tmp_path, db_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }
```

with:

```rust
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
        return Err(e.to_string());
    }
```

Second, give `pre-restore-*.sqlite` safety snapshots their own bounded retention (currently they're exempt from pruning entirely, so they accumulate forever — each one is a full database copy). Add a new constant near `KEEP_BACKUPS`:

```rust
const KEEP_PRE_RESTORE_SNAPSHOTS: usize = 5;
```

Replace `do_prune_old_backups`:

```rust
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
```

with:

```rust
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
```

This changes the existing test `prune_ignores_pre_restore_safety_snapshots`'s meaning slightly — it currently proves pre-restore snapshots are NEVER pruned; after this change they're pruned at a much more generous limit (5) than regular backups (30). Update that test to match:

Replace:

```rust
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
```

with:

```rust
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
```

- [ ] **Step 7: Note the WAL/journal-mode coupling (Minor #6)**

Add a comment where the db connection options are configured, so a future change doesn't silently break restore. In `src-tauri/src/db.rs`, find the `SqliteConnectOptions` construction in `init_local_pool` and add a comment directly above the `.create_if_missing(true)`/`.foreign_keys(true)` chain (do not change the actual options — this step is comment-only):

```rust
    // NOTE for anyone adding `.journal_mode(SqliteJournalMode::Wal)` here in
    // the future: commands/backup.rs's restore flow (do_restore_backup)
    // renames a backup file directly over this database's path, which is
    // only safe because SQLite's default rollback-journal mode leaves no
    // sidecar file after a clean close (pool.close() in do_restore_backup
    // guarantees a clean close first). WAL mode instead leaves a persistent
    // `-wal`/`-shm` sidecar that would NOT be replaced by the rename and
    // would be incorrectly replayed onto the restored database on next open,
    // corrupting it. If WAL mode is ever adopted, do_restore_backup must
    // also remove any `-wal`/`-shm` siblings of db_path as part of the swap.
```

- [ ] **Step 8: Add frontend tests for the confirm-dialog warning states**

Create `src/features/settings/BackupTab.test.tsx`. Before writing this, read an existing component test in this codebase that mocks `@tauri-apps/api/core`'s `invoke` (e.g. check `src/app/App.test.tsx` for the exact mocking pattern used — `vi.mock("@tauri-apps/api/core", ...)` or similar) and follow that same setup convention rather than inventing a different one.

At minimum, cover:
- Rendering the component with `listBackups`/`getBackupDir` resolved and `getPendingSyncCount` resolved to a positive number, clicking "Restore" on a backup row, and asserting the dialog shows the "N unsynced change(s)... will be lost" warning text.
- Same setup but with `getPendingSyncCount` resolved to `0` — assert NEITHER warning message renders.
- Same setup but with `getPendingSyncCount` rejected (simulating an error) — assert the "Unable to confirm whether there are unsynced changes" message renders instead of no warning at all.

Wrap the component in a `QueryClientProvider` with a fresh `QueryClient` per test (check how other tests in this codebase that use `@tanstack/react-query` set this up — e.g. grep for `QueryClientProvider` in existing `.test.tsx` files — and match that setup).

- [ ] **Step 9: Full build and test**

Run: `cd src-tauri && cargo build --tests && cargo test`
Expected: builds clean, all tests pass, including the 2 replaced/added pruning tests.

Run: `npx tsc --noEmit -p tsconfig.app.json && npm test` from the repo root
Expected: no type errors, all tests pass including the new `BackupTab.test.tsx`.

- [ ] **Step 10: Commit**

```bash
git add src-tauri/src/commands/backup.rs src-tauri/src/db.rs src/features/settings/BackupTab.tsx src/features/settings/BackupTab.test.tsx
git commit -m "fix: address whole-branch review findings for backup/restore"
```

---

## Final verification

- [ ] Run the full backend suite: `cd src-tauri && cargo build --tests && cargo test`
- [ ] Run the full frontend suite: `npx tsc --noEmit -p tsconfig.app.json && npm test && npm run build`
- [ ] Manual verification (this codebase's convention leaves `#[tauri::command]` wrappers untested-by-design, so end-to-end confirmation is manual, same as the `server-side-auth-enforcement` plan): sign in as admin, open Settings → Backup, click "Back up now", confirm a file appears in the list; click "Restore" on it, confirm the warning dialog appears (with the pending-sync-count line if applicable, refetched fresh at dialog-open time), confirm restoring, and confirm the app actually restarts automatically rather than requiring a manual close/reopen.
