import { invoke } from "@tauri-apps/api/core";
import { SYNC_POLL_INTERVAL_MS } from "./constants";

async function runOnce(): Promise<void> {
  await invoke("drain_and_push");
  await invoke("pull_and_apply");
}

function runOnceIgnoringErrors(): void {
  runOnce().catch((error: unknown) => {
    console.error("syncOrchestrator: drain_and_push/pull_and_apply failed", error);
  });
}

export function createSyncOrchestrator() {
  let timer: ReturnType<typeof setInterval> | null = null;

  function handleOnline() {
    runOnceIgnoringErrors();
  }

  function start(): void {
    runOnceIgnoringErrors();
    timer = setInterval(runOnceIgnoringErrors, SYNC_POLL_INTERVAL_MS);
    window.addEventListener("online", handleOnline);
  }

  function stop(): void {
    if (timer) clearInterval(timer);
    timer = null;
    window.removeEventListener("online", handleOnline);
  }

  return { start, stop };
}
