import { spawn, execFileSync, type ChildProcess } from "node:child_process";
import { existsSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..");
const SRC_TAURI_DIR = path.join(REPO_ROOT, "src-tauri");
const CDP_PORT = 9222;

async function waitFor(url: string, timeoutMs: number, label: string): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.ok) return;
    } catch {
      // Not up yet -- keep polling.
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error(`Timed out waiting for ${label} at ${url}`);
}

function killTree(pid: number | undefined) {
  if (!pid) return;
  try {
    execFileSync("taskkill", ["/F", "/T", "/PID", String(pid)], { stdio: "ignore" });
  } catch {
    // Already dead -- fine.
  }
}

// restore_backup's restart_app() (backup.rs) spawns a brand-new process at
// the same exe path and exits the original -- by teardown time the original
// PID is already dead, so killTree(appProcess.pid) can't reach the
// replacement (it was never a child of that PID's tree; the parent exited
// before the child could be reparented under it). Left alive, that orphan
// holds an open handle on the e2e AppData dir (EBUSY/EPERM on the next
// wipeE2eAppData()) and, since it inherited stdio from this same npm
// process, keeps that pipe open indefinitely -- which can make a wrapping
// shell command look hung long after the actual test run has finished.
// Killing by exact executable path instead of PID/tree catches both the
// original process and any restart_app()-spawned replacement.
function killByExePath(exePath: string) {
  const escaped = exePath.replace(/'/g, "''");
  try {
    execFileSync(
      "powershell",
      [
        "-NoProfile",
        "-Command",
        `Get-CimInstance Win32_Process -Filter "Name='novapos-desktop.exe'" | Where-Object { $_.ExecutablePath -eq '${escaped}' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`,
      ],
      { stdio: "ignore" },
    );
  } catch {
    // Already dead -- fine.
  }
}

// Called right after killTree() kills the app process -- on Windows,
// taskkill /F can return before the OS has fully released the process's
// open file handles (e.g. novapos.sqlite, WebView2's BrowserMetrics file),
// so an immediate rmSync can fail with EBUSY/EPERM. Retry with backoff
// instead of failing the whole run over a transient lock.
async function rmDirWithRetry(dir: string): Promise<void> {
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

// The app's business data (sqlite db, backups) now lives next to its own
// executable (db::data_dir()), not AppData -- but WebView2 itself still
// keeps its own browser profile (cookies, localStorage, IndexedDB,
// EBWebView) under AppData/LocalAppData, keyed by the bundle identifier,
// independent of db::data_dir(). Leaving that behind would let one run's
// frontend session state (e.g. still being on whatever page/dialog was open
// when the app last closed) bleed into the next run's fresh app launch --
// wipe both locations so each e2e run starts from a truly clean slate.
async function wipeE2eAppData(exePath: string): Promise<void> {
  await rmDirWithRetry(path.join(path.dirname(exePath), "data"));

  const roaming = process.env.APPDATA;
  const local = process.env.LOCALAPPDATA;
  for (const base of [roaming, local]) {
    if (!base) continue;
    await rmDirWithRetry(path.join(base, "com.novapos.desktop.e2e"));
  }
}

async function isPortAnswering(url: string): Promise<boolean> {
  try {
    const res = await fetch(url, { signal: AbortSignal.timeout(1_000) });
    return res.ok;
  } catch {
    return false;
  }
}

export default async function globalSetup() {
  const exePath = path.join(SRC_TAURI_DIR, "target/debug/novapos-desktop.exe");
  const cdpUrl = `http://127.0.0.1:${CDP_PORT}/json/version`;

  // A prior run that skipped teardown (Ctrl-C, crash, IDE kill) can leave the
  // exe still running -- holding an EBUSY lock on the e2e AppData dir below,
  // and/or still bound to CDP_PORT, which would let step 3's waitFor()
  // succeed against that stale process instead of the binary this run is
  // about to build, silently testing old code. Kill it before doing
  // anything else, then confirm the port is actually free.
  killByExePath(exePath);
  if (await isPortAnswering(cdpUrl)) {
    throw new Error(
      `Something is already answering on CDP port ${CDP_PORT} and isn't novapos-desktop.exe at ` +
        `${exePath} -- close it before running the e2e suite.`,
    );
  }

  // 1. Ensure Postgres has the admin user (idempotent -- ON CONFLICT DO
  //    NOTHING in seed.rs). Every e2e run wipes local app data (below), so
  //    the very first login always falls back to remote Postgres
  //    (auth.rs's do_login). Depending on that shared, mutable database
  //    already having a correct admin row is what let a stale/missing row
  //    silently break every single spec's login -- run the same seed a
  //    developer runs manually so this suite doesn't depend on someone
  //    else's Postgres state staying correct.
  execFileSync("cargo", ["run", "--bin", "seed"], { cwd: SRC_TAURI_DIR, stdio: "inherit", shell: true });

  // 2. Build the frontend (matches the real production build exactly).
  execFileSync("npm", ["run", "build"], { cwd: REPO_ROOT, stdio: "inherit", shell: true });

  // 3. Build a debug Tauri binary under the isolated e2e identifier.
  //    --no-bundle: e2e only needs the raw .exe, not installer packaging.
  await wipeE2eAppData(exePath);
  execFileSync(
    "npm",
    ["run", "tauri", "--", "build", "--debug", "--no-bundle", "--config", "src-tauri/tauri.e2e.conf.json"],
    { cwd: REPO_ROOT, stdio: "inherit", shell: true },
  );

  if (!existsSync(exePath)) {
    throw new Error(`${exePath} not found after tauri build`);
  }

  // 4. Launch the binary with WebView2's CDP port enabled so Playwright can
  //    drive it. cwd is src-tauri/ (not REPO_ROOT) because config.rs's
  //    dotenvy::dotenv() call looks for .env in the process's current
  //    directory, and DATABASE_URL lives at src-tauri/.env.
  const appProcess: ChildProcess = spawn(exePath, [], {
    cwd: SRC_TAURI_DIR,
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${CDP_PORT}` },
    stdio: "inherit",
  });

  await waitFor(cdpUrl, 30_000, "the desktop app (CDP)");

  return async function globalTeardown() {
    killTree(appProcess.pid);
    killByExePath(exePath);
    await wipeE2eAppData(exePath);
  };
}
