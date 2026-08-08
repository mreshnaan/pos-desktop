import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, createCategory, removeCategory } from "../helpers";

// Runs last -- restore_backup force-restarts the whole app process
// (restart_app() in backup.rs), which would break any spec after this one.
//
// This app's local SQLite is a sync cache/outbox, not the source of truth
// (docs/superpowers/specs/2026-08-02-backup-restore-design.md's Non-goals):
// restoring an older local snapshot only rolls back the LOCAL file, and its
// now-stale sync cursor makes the very next pull_and_apply re-fetch
// anything newer from Postgres -- explicitly documented as correct,
// self-healing behavior, not a bug. The sync orchestrator (App.tsx) starts
// polling on app mount, before login, so that pull typically completes
// within the first second or two after restart -- long before this test's
// own reconnect+login+navigate steps finish. So a category removed (and
// synced) BEFORE a restore does NOT durably reappear after that restore;
// it comes back correct (removed) once sync self-heals it. That's the
// actual data-integrity invariant this test asserts, not "restore brings
// back everything it captured" (which would be true only for local writes
// that were never pushed to Postgres at all).
// The local db/backups now live under target/debug/data (Task 2 of
// docs/superpowers/plans/2026-08-08-self-contained-install-and-branding.md),
// inside Cargo's build output tree rather than a small, dedicated AppData
// folder. On a disk-space-constrained dev machine (see
// docs/.../project_rust_build_environment.md) this measurably slows real
// file I/O here -- 0/5 runs of this spec passed within the default 45s
// budget after that change, vs a clean pass at the old location, even
// though the actual backup/restore code path is otherwise unchanged and
// covered by a passing unit test. Give this one spec (the heaviest real
// disk I/O of the suite: a real VACUUM INTO, a real file-swap restore, and
// a real process restart) more headroom than the suite default.
test.setTimeout(90_000);
test("an admin can back up the database and then restore from that backup", async () => {
  const page = await connectToApp();
  await login(page);

  // Data created before the backup, still active when it's taken.
  const categoryName = `E2E Backup Category ${Date.now()}`;
  await createCategory(page, categoryName);

  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Backup" }).click();

  await page.getByRole("button", { name: "Back up now" }).click();
  await expect(page.getByText(/Backup created: novapos-backup-/)).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText(/novapos-backup-.*\.sqlite/).first()).toBeVisible();

  // Remove the category AFTER the backup, so it's active in the snapshot
  // but gone in the current (soon-to-be-remote) state.
  await removeCategory(page, categoryName);

  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Backup" }).click();

  // Wait for the removal to actually reach Postgres before restoring --
  // BackupTab's own "N unsynced changes will be lost" warning (driven by
  // get_pending_sync_count, i.e. the local outbox row count) is the app's
  // own signal for this. Clicking Restore each attempt re-triggers that
  // query's refetch; Cancel and retry if it's still nonzero.
  await expect(async () => {
    await page.getByRole("button", { name: "Restore", exact: true }).first().click();
    const dialog = page.getByRole("dialog", { name: /Restore from/ });
    await expect(dialog).toBeVisible();
    const stillPending = await dialog.getByText(/unsynced change/).isVisible();
    if (stillPending) {
      await dialog.getByRole("button", { name: "Cancel" }).click();
      await expect(dialog).not.toBeVisible();
      throw new Error("outbox not yet drained");
    }
  }).toPass({ timeout: 40_000, intervals: [1_000] });

  await page.getByRole("button", { name: "Confirm restore" }).click();

  // CardTitle (src/components/ui/card.tsx) renders a plain <div>, not a
  // semantic heading element, so this can't use getByRole("heading", ...).
  await expect(page.getByText("Restoring…", { exact: true })).toBeVisible({ timeout: 10_000 });

  // The app process exits and relaunches itself (restart_app()) -- wait for
  // the CDP endpoint to drop and come back, then reconnect.
  // 127.0.0.1, not "localhost" -- see helpers.ts's CDP_URL comment: this
  // machine resolves "localhost" to ::1 first, which WebView2's CDP server
  // never binds.
  await expect(async () => {
    const res = await fetch("http://127.0.0.1:9222/json/version").catch(() => null);
    expect(res?.ok).toBeTruthy();
  }).toPass({ timeout: 30_000, intervals: [500] });

  // The /json/version HTTP check above can pass against a transient CDP
  // state (the old process winding down or the new one not fully ready for
  // a WebSocket upgrade yet) even though the specific browser session id it
  // returns is already gone by the time connectOverCDP tries to use it --
  // a real TOCTOU race, confirmed by an actual "socket hang up" failure at
  // this exact point. Retry the real connection attempt itself, not just
  // the HTTP precheck.
  let reconnected: Awaited<ReturnType<typeof connectToApp>> | undefined;
  await expect(async () => {
    reconnected = await connectToApp();
  }).toPass({ timeout: 20_000, intervals: [500] });

  const restoredPage = reconnected!;
  await expect(restoredPage.locator("#username")).toBeVisible({ timeout: 15_000 });
  await login(restoredPage);

  // Positive proof the restore actually ran its real file-swap code path,
  // independent of the sync self-heal below (which would look identical
  // whether or not the swap really happened, since the category ends up
  // removed either way -- see this test's top comment). do_restore_backup
  // always writes a "pre-restore-{timestamp}.sqlite" safety snapshot of the
  // database it's about to overwrite before actually restoring
  // (backup.rs) -- do_list_backups lists it like any other backup, and
  // it's the one concrete, deterministic (non-timing-dependent) signal
  // that the restore's real backend logic executed.
  await navigateTo(restoredPage, "Settings");
  await restoredPage.getByRole("tab", { name: "Backup" }).click();
  await expect(restoredPage.getByText(/pre-restore-.*\.sqlite/).first()).toBeVisible({ timeout: 10_000 });

  // Data-integrity proof: the category was removed (and synced to
  // Postgres) before the restore, so it should stay removed once the sync
  // orchestrator's post-restart pull self-heals the locally-restored
  // (stale, still-active) row back to match Postgres -- not resurrected
  // permanently by the restore. See this test's top comment for why this
  // is the correct invariant, not "restore brings back what it captured".
  await navigateTo(restoredPage, "Categories");
  await expect(restoredPage.getByRole("row", { name: new RegExp(categoryName) })).not.toBeVisible({
    timeout: 15_000,
  });
});
