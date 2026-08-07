# Self-Contained Install Layout, Industrial-Style Installer, and Branding Centralization — Design

## Context

novapos currently ships with Tauri's default behavior: the local SQLite database and backups live in `app_handle.path().app_data_dir()` (on Windows, the Roaming AppData folder tied to the app's bundle identifier), and the Windows installer uses Tauri's default NSIS settings with no custom install-mode, install-location UX, or uninstall behavior. The app's own name (`"NovaPOS"`, `"novapos.sqlite"`, `"novapos-backup-"`) is hardcoded as string literals scattered across `src-tauri/src/db.rs`, `src-tauri/src/commands/backup.rs`, and several frontend components.

This came up while comparing novapos against a related project (pool-management) for its backup/restore and install-flow differences. That comparison surfaced that pool-management already centralizes its backup-filename prefix via a `branding::APP_SHORT_NAME` Rust constant — a pattern worth adopting here too, but pool-management's installer/data-location approach is not itself the target design (it has no first-run flow at all, and its backup/restore is less defensive than novapos's own — see `.superpowers/sdd/progress.md` history for that comparison's full findings). The actual requirements below come directly from the user, who wants:

1. A "real" Windows installer experience — like a game/Steam install: an admin prompt once at setup (not hidden AppData obscurity), a visible/choosable install location.
2. The backup folder (and, per the resolved design below, the live database too) to live inside that install folder — self-contained, not scattered into AppData.
3. An uninstaller with a checkbox to optionally delete all app data.
4. A single place to change the app's name/branding, separately for the Rust backend and the frontend (they can't share one literal file across languages).

## Goals

1. Centralize app branding (display name, short name for filenames, db filename, backup subfolder name) into one Rust constants file (new) and reuse the existing `src/config/branding.ts` on the frontend, each the single source of truth for its runtime.
2. Move the live SQLite database and its backups out of AppData into a `data/` folder next to the running executable, resolved at runtime (not hardcoded to any specific drive/path), so the install location the user chooses is authoritative.
3. Configure the Windows installer (NSIS) for a per-machine install with a visible/choosable install directory, granting the `data/` subfolder write access to normal users post-install so the app never needs to run elevated.
4. Add an uninstaller checkbox, unchecked by default, that optionally deletes the `data/` folder (database + backups) on uninstall.
5. Update all code, tests, and e2e tooling that currently assume `app_data_dir()` to use the new exe-relative path instead.

## Non-goals

- No macOS/Linux installer changes — this app is Windows-only in practice today (no evidence of macOS/Linux build/signing config beyond Tauri's defaults); the design below is Windows/NSIS-specific. If cross-platform installers are ever needed, the exe-relative data path still works unchanged (it's not Windows-specific), only the installer-side ACL-granting and uninstall-checkbox mechanics are NSIS/Windows-specific.
- No external (TOML/JSON) branding config file read at runtime or build time — confirmed with the user this is unnecessary; a single Rust constants file and a single TypeScript constants file are sufficient, since these are compile-time-baked values, not something an already-running app needs to react to.
- No changes to how `DATABASE_URL`/remote Postgres configuration works — that remains exactly as implemented by the local-first-auth work (`remote_config.rs`, `FirstRunSetup.tsx`).
- No changes to the actual backup/restore *logic* (atomic rename, outbox clearing, integrity check, etc.) — only *where* the files live changes. `do_backup_now`/`do_restore_backup`'s internals are untouched.
- No white-labeling / multi-brand build support — branding centralization here is about maintainability (one place to rename), not about producing multiple differently-branded builds from one codebase.

## Design

### 1. Branding centralization

**`src-tauri/src/branding.rs`** (new file):
```rust
pub const APP_NAME: &str = "NovaPOS";
pub const APP_SHORT_NAME: &str = "novapos";
pub const DB_FILENAME: &str = "novapos.sqlite";
pub const DATA_DIR_NAME: &str = "data";
pub const BACKUP_DIR_NAME: &str = "backups";
```

Every current hardcoded use switches to this module:
- `db.rs:6`'s `pub const LOCAL_DB_FILENAME: &str = "novapos.sqlite";` is removed; every reference (`db.rs`'s own usage, `backup.rs`'s two usages, and `backup_test.rs`'s several test-setup usages — the plan should grep `LOCAL_DB_FILENAME` fresh rather than trust a specific count here) switches to `crate::branding::DB_FILENAME`. A re-export alias is unnecessary since all references are within `src-tauri/src`, straightforward to update directly.
- `backup.rs`'s `format!("novapos-backup-{timestamp}.sqlite", ...)` and `format!("pre-restore-{timestamp}.sqlite", ...)` become `format!("{}-backup-{timestamp}.sqlite", crate::branding::APP_SHORT_NAME)` (the `pre-restore-` prefix is not brand-specific, stays literal).
- `tauri.conf.json`'s `productName`/window `title` stay as-is — Tauri requires these as static JSON, they cannot import a Rust constant. They are the one place branding still needs a manual second edit on a rename; this is an accepted, unavoidable exception (documented in the module doc comment on `branding.rs`).

**Frontend — no new file needed.** `src/config/branding.ts` already exists (from the earlier sidebar-nav-theming work) with exactly this shape:
```typescript
export interface Branding {
  appName: string;
  appShortName: string;
  logo: LogoConfig;
}
export const branding: Branding = { appName: "NovaPOS", appShortName: "NP", logo: { type: "placeholder" } };
```
`appShortName` here already means something else (2-letter logo-placeholder initials, not a filename prefix) — it is not reused for anything filename-related. The only change needed is replacing hardcoded `"NovaPOS"` string literals with `branding.appName`: `BackupTab.tsx:65` and `:141` (both "NovaPOS will restart automatically..."). `Logo.test.tsx:18` and `App.test.tsx:69` already assert the *rendered* text "NovaPOS" (which itself already flows from `branding.appName` via whatever component renders the app title/logo) — those tests are unaffected since they test output, not the literal string's location in source.

### 2. Self-contained data layout

New layout, everything under the directory containing the running executable:
```
<InstallDir>/
  NovaPOS.exe
  data/
    novapos.sqlite
    backups/
      novapos-backup-<timestamp>.sqlite
      pre-restore-<timestamp>.sqlite
```

Resolved via `std::env::current_exe()?.parent()`, not any hardcoded path — this makes the design correct regardless of which folder the installer (or a user with the "browse" option) ultimately puts the app in, and also means dev builds (`cargo run`/`npm run tauri dev`) naturally get a `data/` folder next to `target/debug/novapos-desktop.exe`, which is fine for local development (already gitignored territory, same as today's `.sqlite` files are not committed).

**Code changes:**
- `db.rs`: `init_local_pool` replaces its `app_handle.path().app_data_dir()` call with a new helper, `fn data_dir() -> std::io::Result<PathBuf>` (in `branding.rs` or `db.rs` — implementer's call, likely `db.rs` since it's the primary consumer and `backup.rs` already imports from `db.rs`), returning `current_exe()?.parent().expect(...).join(branding::DATA_DIR_NAME)`. `app_handle` is still needed for other `AppHandle`-dependent calls in the same function, so the signature doesn't change, only what it does internally.
- `backup.rs`'s `app_backup_dir` similarly stops taking its directory from `app_handle.path().app_data_dir()` and instead joins `db::data_dir()?.join(branding::BACKUP_DIR_NAME)`.
- `backup.rs`'s `restore_backup` command (the `#[tauri::command]` wrapper, not `do_restore_backup`) currently re-derives `db_path` via its own `app_handle.path().app_data_dir()... .join(LOCAL_DB_FILENAME)` call (line 331-335) — this becomes `db::data_dir()?.join(branding::DB_FILENAME)`, same as `init_local_pool`'s resolution, so both are guaranteed to agree on the live db's location (today they already independently compute the same AppData path; after this change they call the same new helper instead of duplicating the join logic twice).
- Tests are unaffected in shape — `db.rs`'s and `backup.rs`'s existing tests already parameterize the directory explicitly (`tempdir()`), they don't call `data_dir()` at all. One new test is added: `data_dir_resolves_next_to_the_running_test_binary` (or similar), asserting `db::data_dir()` returns `current_exe()`'s parent joined with `branding::DATA_DIR_NAME` — this is the one piece of new path-resolution logic that isn't already covered by the existing tempdir-based tests.

### 3. Windows installer (NSIS)

`tauri.conf.json`'s `bundle` section gains a `windows.nsis` block, verified against the installed `@tauri-apps/cli`'s own `config.schema.json` (`definitions.NsisConfig`/`definitions.NSISInstallerMode`) rather than assumed:
```jsonc
"bundle": {
  "active": true,
  "targets": "all",
  "icon": [...],
  "windows": {
    "nsis": {
      "installMode": "perMachine",
      "installerHooks": "installer/hooks.nsh"
    }
  }
}
```
`installMode: "perMachine"` is a real, exact enum value (confirmed in the schema, alongside `"currentUser"` and `"both"`) — it makes NSIS show the standard "this will install for all users of this computer" UAC-elevated flow, with its normal install-directory browse page (defaulting to `%ProgramFiles%\NovaPOS`, user-changeable) — this is what delivers the "like a game/Steam install" experience the user asked for. Installer metadata is saved under `HKLM` in this mode (per the schema's own doc comment), consistent with a machine-wide install.

`installerHooks` is a real config field: a path to one `.nsh` file containing up to 4 named macros — `NSIS_HOOK_PREINSTALL`, `NSIS_HOOK_POSTINSTALL`, `NSIS_HOOK_PREUNINSTALL`, `NSIS_HOOK_POSTUNINSTALL` — that Tauri's own installer/uninstaller script calls at those fixed points. This is a hook mechanism, not a way to add new wizard pages, which matters for the uninstall-data-prompt design below.

New file `src-tauri/installer/hooks.nsh`:
- `NSIS_HOOK_POSTINSTALL`: after Tauri's own file-copy/registry/shortcut steps, creates `$INSTDIR\data` if it doesn't exist and runs an NSIS ACL call (the `AccessControl` plugin's `AccessControl::GrantOnFile`, or equivalent) granting the `Users` group modify/write access to that one subfolder specifically — not the whole install directory, keeping the elevation-free write surface as narrow as possible.
- `NSIS_HOOK_PREUNINSTALL`: **correction from the version presented during brainstorming** — a literal checkbox on its own uninstall page is not achievable through `installerHooks` alone, since it only injects macro bodies at the 4 fixed points above, not new wizard pages (that would require overriding Tauri's entire NSIS `template`, a much heavier and harder-to-maintain-across-Tauri-upgrades approach). The buildable equivalent within the hook mechanism is a `MessageBox MB_YESNO|MB_DEFBUTTON2` confirmation ("Also delete all NovaPOS data (database and backups)? This cannot be undone.") shown before file removal — `MB_DEFBUTTON2` makes "No" the default-focused button, matching the agreed "unchecked/preserve by default" behavior. If `IDYES`, the hook additionally `RMDir /r "$INSTDIR\data"`; Tauri's own uninstall step then removes the rest of the install directory (including `data` if it wasn't already removed, so a "No" answer correctly leaves it behind since the rest of the uninstall never touches that subfolder — needs confirming during implementation that Tauri's default uninstall step doesn't itself blanket-`RMDir` the full `$INSTDIR` in a way that would remove `data` regardless of the hook's answer; if it does, the fix is deleting everything else first via the same hook and leaving `$INSTDIR\data` as the last surviving folder when the answer was "No"). If this dialog-based confirmation is judged too weak a substitute for a literal checkbox, the fallback is a full custom `template` override — flagged here as a decision point for the plan, not decided unilaterally in this spec.

### 4. Testing

- Backend: the new `data_dir()` helper gets the one new unit test described in §2. All existing `db.rs`/`backup.rs` tests continue passing unchanged since they don't go through `data_dir()`.
- `branding.rs`/`branding.ts` are simple constant modules — no dedicated test needed beyond a compile check (nothing to assert beyond "the constant has this value," which every call site's existing tests already exercise indirectly by using the resulting filenames/strings).
- NSIS installer behavior (the ACL grant, the uninstall checkbox, the perMachine UAC prompt) is **not unit-testable** — `cargo test`/`vitest` cannot drive an actual installer GUI. This becomes an explicit manual verification step in the implementation plan: build the installer, run it on a clean VM or user account, confirm (a) the admin prompt appears once at install, (b) the app subsequently runs and writes backups without any elevation prompt, (c) uninstalling with the box unchecked leaves `data/` behind and checking it removes `data/`.
- `e2e/global-setup.ts`'s `wipeE2eAppData()` (currently hardcoded to `%APPDATA%/%LOCALAPPDATA%\com.novapos.desktop.e2e`) is updated to wipe the new exe-relative `data/` folder next to the e2e test build's binary instead — the e2e build already runs from a known, fixed location (`target/debug/novapos-desktop.exe` via `tauri build --debug --no-bundle`), so this is a straightforward path-construction change, not a new capability.
- Full verification bar (backend `cargo test`, frontend `npx vitest run`, `npm run build`, `npm run test:e2e`) re-run after implementation, matching this project's established bar for every prior feature branch.

## Open Questions Resolved During Brainstorming

| Question | Decision |
|---|---|
| Per-user vs per-machine install | Per-machine (`installMode: "perMachine"`), with the install directory's `data` subfolder ACL-granted to `Users` so the app runs unelevated day-to-day. |
| Uninstall checkbox default | Unchecked — data survives uninstall unless explicitly opted into deletion. |
| Branding centralization scope | Both backend (`branding.rs`) and frontend (`branding.ts`) — a rename should never require hunting through UI strings. |
| Config format | Compiled-in Rust/TypeScript constants, not an externally-read TOML/JSON file — no real near-term white-labeling need to justify the extra build-time complexity. |
| Does the live database move too, or just backups | Both move — a single self-contained `data/` tree, so the uninstall-delete-data checkbox has one clear target instead of two. |
