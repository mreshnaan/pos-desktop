# Self-Contained Install Layout, Industrial-Style Installer, and Branding Centralization Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move novapos's live SQLite database and backups out of AppData into a `data/` folder next to the running executable, configure a per-machine NSIS installer with a visible install location and an opt-in uninstall data-deletion prompt, and centralize app-name/filename branding into one Rust constants file (new) plus the existing frontend `src/config/branding.ts`.

**Architecture:** A new `crate::branding` module holds the app's name/filename constants; a new `db::data_dir()` helper resolves `current_exe()?.parent().join(branding::DATA_DIR_NAME)` and replaces every `app_handle.path().app_data_dir()` call in `db.rs`/`backup.rs`; `tauri.conf.json` gains an NSIS `perMachine` install-mode block plus a custom `.nsh` hook script that grants the `data` subfolder write access to normal users post-install and prompts to delete it on uninstall.

**Tech Stack:** Rust (Tauri v2, sqlx/SQLite), TypeScript/React, NSIS (Tauri's Windows installer backend).

## Global Constraints

- Defaults must not change any *behavior* of backup/restore logic itself (atomic rename, outbox clearing, integrity check) — only *where* the files live. `do_backup_now`/`do_restore_backup`'s internals are untouched (spec Non-goals).
- The live database and backups both move into the same `data/` tree — not backups-only (spec, resolved during brainstorming).
- Branding centralization covers both Rust (`branding.rs`, new) and the frontend (reuse the existing `src/config/branding.ts` — do NOT create a new frontend file, and do NOT repurpose its existing `appShortName` field, which already means something unrelated: 2-letter logo-placeholder initials, not a filename prefix).
- No external (TOML/JSON) branding config read at runtime or build time — compiled-in Rust/TypeScript constants only (spec Non-goals).
- NSIS `installMode` must be the literal string `"perMachine"` (verified against the installed `@tauri-apps/cli`'s `config.schema.json` — `"currentUser" | "perMachine" | "both"` are the only valid values).
- The uninstall data-prompt must default to **not** deleting data (a `MessageBox` with `MB_DEFBUTTON2` making "No" the focused default) — not a literal checkbox widget, since Tauri's `installerHooks` mechanism only injects macro bodies at 4 fixed points (`NSIS_HOOK_PREINSTALL`/`POSTINSTALL`/`PREUNINSTALL`/`POSTUNINSTALL`), not new wizard pages.
- NSIS/installer behavior (ACL grant, uninstall prompt, UAC flow) is not unit-testable — it is verified manually per Task 4's documented steps, not skipped silently.

---

### Task 1: Backend branding module and filename centralization

**Files:**
- Create: `src-tauri/src/branding.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod branding;`)
- Modify: `src-tauri/src/db.rs:6,36` (remove `LOCAL_DB_FILENAME`, use `branding::DB_FILENAME`)
- Modify: `src-tauri/src/commands/backup.rs:131,229,335` (filename `format!`/`.join()` calls)
- Modify: `src-tauri/src/commands/backup_test.rs:100,121,155,210,239,276,298` (7 usages of `crate::db::LOCAL_DB_FILENAME`)

**Interfaces:**
- Produces: `crate::branding::APP_NAME: &str`, `crate::branding::APP_SHORT_NAME: &str`, `crate::branding::DB_FILENAME: &str`, `crate::branding::DATA_DIR_NAME: &str`, `crate::branding::BACKUP_DIR_NAME: &str`. Task 2 consumes `DATA_DIR_NAME`, `DB_FILENAME`, `BACKUP_DIR_NAME`.

This is a pure rename/centralization — no behavior changes, so there's no new test to write first. Instead: confirm the full suite is green before touching anything, make the change everywhere at once (Rust requires the whole crate to compile — a partial rename won't build), then confirm the full suite is still green after.

- [ ] **Step 1: Confirm the baseline is green**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass (this project's tests are occasionally flaky under parallel execution against shared Postgres state — `--test-threads=1` avoids that; see `docs/superpowers/specs/2026-08-07-invoice-template-customization-design.md`'s prior art if any of the `categories_test`/`auth::tests` module fails and needs a rerun).

- [ ] **Step 2: Create the branding module**

```rust
// src-tauri/src/branding.rs
// Single source of truth for the app's identity on the backend -- the
// frontend has its own equivalent at src/config/branding.ts (a TypeScript
// file can't import this one, so the two are kept in sync by hand on a
// rename; see that file's own header comment).
//
// tauri.conf.json's `productName`/window `title` are the one place that
// still needs a second manual edit on a rename: Tauri requires them as
// static JSON, so they can't reference a Rust constant.

pub const APP_NAME: &str = "NovaPOS";
pub const APP_SHORT_NAME: &str = "novapos";
pub const DB_FILENAME: &str = "novapos.sqlite";
pub const DATA_DIR_NAME: &str = "data";
pub const BACKUP_DIR_NAME: &str = "backups";
```

- [ ] **Step 3: Register the module**

In `src-tauri/src/lib.rs`, add `pub mod branding;` alongside the existing `pub mod auth;` (line 1) — `pub` because `backup.rs`/`db.rs` reference it via `crate::branding::...` from a sibling module, matching how `crate::auth::...` is already used elsewhere in this crate.

- [ ] **Step 4: Wire `db.rs` to the new module**

In `src-tauri/src/db.rs`, remove line 6 (`pub const LOCAL_DB_FILENAME: &str = "novapos.sqlite";`) entirely. Change line 36 from:
```rust
    let db_path = data_dir.join(LOCAL_DB_FILENAME);
```
to:
```rust
    let db_path = data_dir.join(crate::branding::DB_FILENAME);
```

- [ ] **Step 5: Wire `backup.rs` to the new module**

In `src-tauri/src/commands/backup.rs`, line 131 currently reads:
```rust
    let filename = format!("novapos-backup-{timestamp}.sqlite");
```
Change to:
```rust
    let filename = format!("{}-backup-{timestamp}.sqlite", crate::branding::APP_SHORT_NAME);
```
Line 229 (the `pre-restore-` filename) is unaffected — that prefix is not brand-specific, stays a literal string.

Line 335 currently reads:
```rust
        .join(crate::db::LOCAL_DB_FILENAME);
```
Change to:
```rust
        .join(crate::branding::DB_FILENAME);
```

- [ ] **Step 6: Wire `backup_test.rs` to the new module**

In `src-tauri/src/commands/backup_test.rs`, replace every occurrence of `crate::db::LOCAL_DB_FILENAME` with `crate::branding::DB_FILENAME` — 7 occurrences, at (as of this plan's writing) lines 100, 121, 155, 210, 239, 276, 298. Each is the same pattern:
```rust
    let db_path = live_dir.path().join(crate::db::LOCAL_DB_FILENAME);
```
becomes:
```rust
    let db_path = live_dir.path().join(crate::branding::DB_FILENAME);
```

- [ ] **Step 7: Confirm the suite is still green**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass, same count as Step 1 — this step changed *how* filenames are constructed, not *what* they produce (`APP_SHORT_NAME` is `"novapos"`, identical to the literal it replaces), so no test's assertions should need updating.

- [ ] **Step 8: Commit**

```bash
git add src-tauri/src/branding.rs src-tauri/src/lib.rs src-tauri/src/db.rs src-tauri/src/commands/backup.rs src-tauri/src/commands/backup_test.rs
git commit -m "refactor(desktop): centralize backend branding/filename constants into branding.rs"
```

---

### Task 2: Self-contained data directory resolution

**Files:**
- Modify: `src-tauri/src/db.rs` (new `data_dir()` helper, wire `init_local_pool`)
- Modify: `src-tauri/src/commands/backup.rs:44-52,331-335` (`app_backup_dir`, `restore_backup`)
- Modify: `src-tauri/src/db.rs` (new test in the existing `#[cfg(test)] mod tests` block)
- Modify: `e2e/global-setup.ts:70-87` (`wipeE2eAppData` → wipe the new exe-relative path)

**Interfaces:**
- Consumes: `crate::branding::DATA_DIR_NAME`, `crate::branding::DB_FILENAME`, `crate::branding::BACKUP_DIR_NAME` (Task 1).
- Produces: `pub(crate) fn data_dir() -> std::io::Result<PathBuf>` in `db.rs`, consumed by `backup.rs`'s `app_backup_dir` and `restore_backup`.

- [ ] **Step 1: Write the failing test**

Add to `src-tauri/src/db.rs`'s existing `#[cfg(test)] mod tests` block (after `remote_database_url_round_trips_through_local_sqlite`, before the closing `}` of the module):
```rust
    #[test]
    fn data_dir_resolves_next_to_the_running_executable() {
        let expected = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(crate::branding::DATA_DIR_NAME);

        let actual = super::data_dir().unwrap();

        assert_eq!(actual, expected);
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd src-tauri && cargo test --lib data_dir_resolves_next_to_the_running_executable`
Expected: FAIL with `cannot find function \`data_dir\` in module \`db\`` (or similar — the function doesn't exist yet)

- [ ] **Step 3: Implement `data_dir()`**

In `src-tauri/src/db.rs`, change line 3's:
```rust
use std::str::FromStr;
```
to:
```rust
use std::path::PathBuf;
use std::str::FromStr;
```
Then add this function above `init_local_pool`:
```rust
// Resolves next to the running executable, not any hardcoded path -- this
// is what makes the install location the NSIS installer's directory-choice
// page (Task 4) picks actually authoritative: wherever the app ends up
// installed, its data lives right beside it, self-contained.
pub(crate) fn data_dir() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let exe_dir = exe.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "running executable has no parent directory")
    })?;
    Ok(exe_dir.join(crate::branding::DATA_DIR_NAME))
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cd src-tauri && cargo test --lib data_dir_resolves_next_to_the_running_executable`
Expected: PASS

- [ ] **Step 5: Wire `init_local_pool` to use it**

In `src-tauri/src/db.rs`'s `init_local_pool`, replace:
```rust
pub async fn init_local_pool(app_handle: &AppHandle) -> Result<SqlitePool, sqlx::Error> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .expect("resolvable app data dir");
    std::fs::create_dir_all(&data_dir).expect("create app data dir");

    let db_path = data_dir.join(crate::branding::DB_FILENAME);
```
with:
```rust
pub async fn init_local_pool(_app_handle: &AppHandle) -> Result<SqlitePool, sqlx::Error> {
    let data_dir = data_dir().expect("resolvable data dir");
    std::fs::create_dir_all(&data_dir).expect("create data dir");

    let db_path = data_dir.join(crate::branding::DB_FILENAME);
```
The `app_handle` parameter is prefixed `_` rather than removed: `lib.rs`'s call site passes it positionally today, and leaving the parameter (unused) avoids a signature-ripple into `lib.rs`'s setup code for a change that's purely about where the *data* lives, not the app's initialization flow. (If `cargo build` reports the parameter is now genuinely dead code with no other reason to keep the `AppHandle` type there, that's fine — Rust's `_`-prefix convention is exactly for "intentionally unused parameter," not a build warning to chase away.)

This removes the only call to `.path()` in `db.rs`, so its `Manager` trait import becomes unused. Change line 4's:
```rust
use tauri::{AppHandle, Manager};
```
to:
```rust
use tauri::AppHandle;
```
(`AppHandle` itself is still used as the parameter's type.)

- [ ] **Step 6: Wire `backup.rs`'s `app_backup_dir` to use it**

In `src-tauri/src/commands/backup.rs`, replace:
```rust
fn app_backup_dir(app_handle: &AppHandle) -> Result<PathBuf, String> {
    let dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("backups");
    ensure_dir(&dir)?;
    Ok(dir)
}
```
with:
```rust
fn app_backup_dir(_app_handle: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::db::data_dir()
        .map_err(|e| e.to_string())?
        .join(crate::branding::BACKUP_DIR_NAME);
    ensure_dir(&dir)?;
    Ok(dir)
}
```
Same `_app_handle` rationale as Step 5 — every call site (`backup_now`, `list_backups`, `restore_backup`, `get_backup_dir`) already has an `AppHandle` in scope from its own `#[tauri::command]` signature and passes it positionally; changing those call sites is unnecessary churn for this task.

- [ ] **Step 7: Wire `restore_backup`'s `db_path` resolution to use it**

In `src-tauri/src/commands/backup.rs`'s `restore_backup` command, replace:
```rust
    let db_path = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join(crate::branding::DB_FILENAME);
```
with:
```rust
    let db_path = crate::db::data_dir()
        .map_err(|e| e.to_string())?
        .join(crate::branding::DB_FILENAME);
```

Steps 6-7 together remove the only two `.path()` calls in `backup.rs`, so its `Manager` trait import (line 7) also becomes unused. Change:
```rust
use tauri::{AppHandle, Manager, State};
```
to:
```rust
use tauri::{AppHandle, State};
```

- [ ] **Step 8: Run the full backend suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass, same count as Task 1's Step 7 plus the one new `data_dir_resolves_next_to_the_running_executable` test — every other test already parameterizes its own directory via `tempdir()` and never calls `data_dir()`, so none of their assertions change.

- [ ] **Step 9: Update the e2e harness's data-wipe target**

In `e2e/global-setup.ts`, replace the `wipeE2eAppData` function:
```typescript
// tauri.e2e.conf.json's isolated bundle id keeps this from ever touching the
// real dev app's local SQLite file / AppData folder.
//
// Called right after killTree() kills the app process -- on Windows,
// taskkill /F can return before the OS has fully released the process's
// open file handles (e.g. novapos.sqlite, WebView2's BrowserMetrics file),
// so an immediate rmSync can fail with EBUSY/EPERM. Retry with backoff
// instead of failing the whole run over a transient lock.
async function wipeE2eAppData(): Promise<void> {
  const roaming = process.env.APPDATA;
  const local = process.env.LOCALAPPDATA;
  for (const base of [roaming, local]) {
    if (!base) continue;
    const dir = path.join(base, "com.novapos.desktop.e2e");
    if (!existsSync(dir)) continue;
    for (let attempt = 1; attempt <= 5; attempt++) {
      try {
        rmSync(dir, { recursive: true, force: true });
        break;
      } catch (e) {
        if (attempt === 5) throw e;
        await new Promise((r) => setTimeout(r, 200 * attempt));
      }
    }
  }
}
```
with:
```typescript
// The app's data now lives next to its own executable (db::data_dir()),
// not AppData -- this wipes that directory for the e2e build specifically,
// so a stale local run's data never leaks into the next one.
//
// Called right after killTree() kills the app process -- on Windows,
// taskkill /F can return before the OS has fully released the process's
// open file handles (e.g. novapos.sqlite, WebView2's BrowserMetrics file),
// so an immediate rmSync can fail with EBUSY/EPERM. Retry with backoff
// instead of failing the whole run over a transient lock.
async function wipeE2eAppData(exePath: string): Promise<void> {
  const dir = path.join(path.dirname(exePath), "data");
  if (!existsSync(dir)) return;
  for (let attempt = 1; attempt <= 5; attempt++) {
    try {
      rmSync(dir, { recursive: true, force: true });
      break;
    } catch (e) {
      if (attempt === 5) throw e;
      await new Promise((r) => setTimeout(r, 200 * attempt));
    }
  }
}
```
`wipeE2eAppData` now takes `exePath` as a parameter (it previously closed over nothing but `process.env`; now it needs to know where the exe lives). Update both call sites in the same file's `globalSetup` function — the one before the build (currently `await wipeE2eAppData();` around line 121) and the one in the returned teardown function (currently `await wipeE2eAppData();` around line 147) — to `await wipeE2eAppData(exePath);` (the `exePath` const is already in scope at both call sites, defined at the top of `globalSetup`).

- [ ] **Step 10: Run the e2e suite to confirm the new data path works end-to-end**

Run: `npm run test:e2e -- --reporter=list`
Expected: all 11 specs pass. This is the first real exercise of the new `data_dir()` path in the actual built app (unit tests only exercise the path-resolution logic in isolation) — a failure here (e.g. permission error creating `data/` next to `target/debug/novapos-desktop.exe`, or a stale AppData-era assumption elsewhere) means something in this task's wiring is wrong, not a pre-existing flake.

- [ ] **Step 11: Commit**

```bash
git add src-tauri/src/db.rs src-tauri/src/commands/backup.rs e2e/global-setup.ts
git commit -m "feat(desktop): move local db/backups from AppData to a data/ folder next to the executable"
```

---

### Task 3: Frontend branding usage in BackupTab

**Files:**
- Modify: `src/features/settings/BackupTab.tsx:1,65,141`

**Interfaces:**
- Consumes: `branding.appName: string` from the existing `src/config/branding.ts` (`export const branding: Branding`).

- [ ] **Step 1: Import the existing branding config**

In `src/features/settings/BackupTab.tsx`, add to the top imports:
```typescript
import { branding } from "@/config/branding";
```

- [ ] **Step 2: Replace the hardcoded name in the "Restoring…" card**

Line 65 currently reads:
```tsx
            Restoring from <span className="font-medium text-foreground">{restoredFilename}</span>. NovaPOS will
            restart automatically in a moment.
```
Change to:
```tsx
            Restoring from <span className="font-medium text-foreground">{restoredFilename}</span>. {branding.appName} will
            restart automatically in a moment.
```

- [ ] **Step 3: Replace the hardcoded name in the confirm dialog**

Line 141 currently reads:
```tsx
            This replaces the current local database with the selected backup. NovaPOS will restart automatically
            afterward.
```
Change to:
```tsx
            This replaces the current local database with the selected backup. {branding.appName} will restart automatically
            afterward.
```

- [ ] **Step 4: Run the frontend test suite**

Run: `npx vitest run src/features/settings/BackupTab.test.tsx`
Expected: PASS — the existing test file has no assertion on the literal string "NovaPOS" (confirmed by inspection), only on the surrounding UI behavior, so this substitution needs no test changes.

- [ ] **Step 5: Commit**

```bash
git add src/features/settings/BackupTab.tsx
git commit -m "refactor(desktop): use the shared branding config for BackupTab's app-name text"
```

---

### Task 4: NSIS installer — per-machine install, data-folder ACL, uninstall data prompt

**Files:**
- Create: `src-tauri/installer/hooks.nsh`
- Modify: `src-tauri/tauri.conf.json:27-31` (`bundle.windows.nsis`)

**Interfaces:**
- Consumes: none from earlier tasks (this task is installer/build-config only, not application code).
- Produces: none consumed by later tasks — this is the last task in the plan.

This task's changes are not exercisable by `cargo test`/`vitest` — NSIS installer/uninstaller behavior only exists once a real installer `.exe` is built and run. Steps below build the real installer and end with a manual verification checklist instead of an automated test.

- [ ] **Step 1: Add the NSIS config block**

In `src-tauri/tauri.conf.json`, change:
```json
  "bundle": {
    "active": true,
    "targets": "all",
    "icon": ["icons/32x32.png", "icons/128x128.png", "icons/128x128@2x.png", "icons/icon.ico"]
  }
```
to:
```json
  "bundle": {
    "active": true,
    "targets": "all",
    "icon": ["icons/32x32.png", "icons/128x128.png", "icons/128x128@2x.png", "icons/icon.ico"],
    "windows": {
      "nsis": {
        "installMode": "perMachine",
        "installerHooks": "installer/hooks.nsh"
      }
    }
  }
```

- [ ] **Step 2: Write the install/uninstall hook script**

Create `src-tauri/installer/hooks.nsh`:
```nsis
; Post-install: grant the data subfolder write access to normal users, so
; the app never needs to run elevated day-to-day even though installing
; per-machine (Program Files-style) required admin once, at setup.
!macro NSIS_HOOK_POSTINSTALL
  CreateDirectory "$INSTDIR\data"
  AccessControl::GrantOnFile "$INSTDIR\data" "(BU)" "GenericRead + GenericWrite + AddFile + AppendData"
  Pop $0
!macroend

; Pre-uninstall: ask before deleting local data. Defaults to "No" (data
; survives uninstall) via MB_DEFBUTTON2 -- matches the app's other backup
; safety defaults (e.g. the restore-confirmation dialog defaults to
; Cancel-focused, not Confirm-focused).
!macro NSIS_HOOK_PREUNINSTALL
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Also delete all $(^Name) data (database and backups)? This cannot be undone." IDNO +2
  RMDir /r "$INSTDIR\data"
!macroend
```
(`(BU)` is the well-known SID for the "Users" built-in group; `AccessControl::GrantOnFile` is the NSIS `AccessControl` plugin bundled with Tauri's NSIS toolchain.)

- [ ] **Step 3: Build the real installer**

Run: `npm run tauri build`
Expected: build succeeds and produces an NSIS installer under `src-tauri/target/release/bundle/nsis/*.exe`. If the build fails referencing the `AccessControl` plugin or `hooks.nsh` syntax, consult Tauri's NSIS bundler docs for the exact plugin invocation syntax for the Tauri/NSIS version actually installed in this repo (`npx tauri info` shows the resolved versions) — the macro/plugin *names* above are correct, but exact NSIS scripting syntax (e.g. plugin call conventions) can be version-sensitive and is worth a quick real-build check before trusting it blind.

- [ ] **Step 4: Manual verification checklist**

Run the built installer on this machine (or a clean VM/user account if available) and confirm, in order:
1. The installer prompts for administrator elevation once, during setup (not before, not never).
2. The install-location page shows a visible, changeable path (defaulting under `Program Files`), not a hidden AppData path.
3. After install, launch the app **without** running it as administrator — confirm it starts normally, and that clicking "Back up now" in Settings → Backup succeeds (proves the ACL grant from Step 2's `NSIS_HOOK_POSTINSTALL` actually took effect for a normal, unelevated process).
4. Confirm `$INSTDIR\data\novapos.sqlite` and `$INSTDIR\data\backups\` exist and contain the expected files.
5. Uninstall via "Add or Remove Programs." When the "Also delete all NovaPOS data" prompt appears, answer **No** — confirm `$INSTDIR\data` still exists afterward (or, if the rest of `$INSTDIR` is fully removed by Tauri's own uninstall step, confirm at least the `data` subfolder specifically survives — if it does NOT survive a "No" answer, Tauri's default uninstall step is blanket-removing `$INSTDIR` regardless of this hook's answer, and `NSIS_HOOK_PREUNINSTALL` needs to also handle removing everything else itself so `data` is the only thing left standing when the answer is "No" — treat this as a real finding to fix, not a spec deviation to shrug off).
6. Reinstall, then uninstall again, this time answering **Yes** — confirm `$INSTDIR\data` is gone afterward.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/tauri.conf.json src-tauri/installer/hooks.nsh
git commit -m "feat(desktop): configure a per-machine NSIS installer with a Users-writable data folder and an uninstall data-deletion prompt"
```
