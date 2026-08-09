import { invoke } from "@tauri-apps/api/core";
import type { QueryClient } from "@tanstack/react-query";
import { SYNC_POLL_INTERVAL_MS } from "./constants";

async function runOnce(queryClient: QueryClient): Promise<void> {
  await invoke("drain_and_push");
  const applied = await invoke<number>("pull_and_apply");
  // A page already mounted when another device's change lands via this pull
  // never remounts to pick it up on its own (React Query's refetchOnMount
  // only fires on mount) -- invalidate everything so an already-open
  // Reports/Customers/Products view reflects it without the user having to
  // navigate away and back.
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
