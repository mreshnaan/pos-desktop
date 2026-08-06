import { defineConfig } from "@playwright/test";

// No `use.baseURL` / `webServer` here -- there's no dev server to point at.
// global-setup.ts builds and launches the real compiled Tauri binary with
// WebView2's CDP remote-debugging port enabled, and every spec connects to
// it via chromium.connectOverCDP() (see helpers.ts). Specs run serially:
// they share one live local Postgres + one running desktop app instance, so
// parallel workers would race on both.
export default defineConfig({
  testDir: "./specs",
  fullyParallel: false,
  workers: 1,
  retries: 0,
  // Each spec now does several sequential creates plus cleanup (deactivate
  // category/product) against a real Postgres round-trip per step -- 30s
  // left no headroom for the heavier specs under ordinary timing variance.
  timeout: 45_000,
  globalSetup: "./global-setup.ts",
  // Reproducing a failure here costs a full Rust rebuild (global-setup.ts),
  // so capture a trace on the first retry-worthy failure instead of relying
  // on a re-run to catch it a second time.
  use: { trace: "retain-on-failure" },
});
