import { invoke } from "@tauri-apps/api/core";
import type { QueryClient } from "@tanstack/react-query";
import { SYNC_POLL_INTERVAL_MS } from "./constants";

async function runOnce(queryClient: QueryClient): Promise<void> {
  await invoke("drain_and_push");
  const applied = await invoke<number>("pull_and_apply");
  // refetchOnMount alone misses changes pulled in while a page stays open.
  if (applied > 0) queryClient.invalidateQueries();
}

function runOnceIgnoringErrors(queryClient: QueryClient): void {
  runOnce(queryClient).catch((error: unknown) => {
    console.error("syncOrchestrator: drain_and_push/pull_and_apply failed", error);
  });
}

export function createSyncOrchestrator(queryClient: QueryClient) {
  let timer: ReturnType<typeof setInterval> | null = null;

  function handleOnline() {
    runOnceIgnoringErrors(queryClient);
  }

  function start(): void {
    runOnceIgnoringErrors(queryClient);
    timer = setInterval(() => runOnceIgnoringErrors(queryClient), SYNC_POLL_INTERVAL_MS);
    window.addEventListener("online", handleOnline);
  }

  function stop(): void {
    if (timer) clearInterval(timer);
    timer = null;
    window.removeEventListener("online", handleOnline);
  }

  return { start, stop };
}
