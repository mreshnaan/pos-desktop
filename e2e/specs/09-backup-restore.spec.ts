import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo } from "../helpers";

// Runs last -- restore_backup force-restarts the whole app process
// (restart_app() in backup.rs), which would break any spec after this one.
test("an admin can back up the database and then restore from that backup", async () => {
  const page = await connectToApp();
  await login(page);

  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Backup" }).click();

  await page.getByRole("button", { name: "Back up now" }).click();
  await expect(page.getByText(/Backup created: novapos-backup-/)).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText(/novapos-backup-.*\.sqlite/).first()).toBeVisible();

  await page.getByRole("button", { name: "Restore", exact: true }).first().click();
  await expect(page.getByRole("dialog", { name: /Restore from/ })).toBeVisible();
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

  await expect(reconnected!.locator("#username")).toBeVisible({ timeout: 15_000 });
});
