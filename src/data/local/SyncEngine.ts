import type { IOutboxQueue } from "./IOutboxQueue";
import type { IApiClient } from "./IApiClient";
import type { IConnectivityMonitor } from "./IConnectivityMonitor";
import { SYNC_POLL_INTERVAL_MS } from "./constants";

const ENTITY_ENDPOINTS: Record<string, string> = {
  categories: "/api/categories",
};

export class SyncEngine {
  private timer: ReturnType<typeof setInterval> | null = null;
  private unsubscribeConnectivity: (() => void) | null = null;
  private readonly queue: IOutboxQueue;
  private readonly api: IApiClient;
  private readonly connectivity: IConnectivityMonitor;

  constructor(queue: IOutboxQueue, api: IApiClient, connectivity: IConnectivityMonitor) {
    this.queue = queue;
    this.api = api;
    this.connectivity = connectivity;
  }

  start(): void {
    this.timer = setInterval(() => void this.drainOnce(), SYNC_POLL_INTERVAL_MS);
    this.unsubscribeConnectivity = this.connectivity.onChange((online) => {
      if (online) void this.drainOnce();
    });
  }

  stop(): void {
    if (this.timer) clearInterval(this.timer);
    this.unsubscribeConnectivity?.();
  }

  /** Drains the queue oldest-first; stops at the first failure so ordering is never violated. */
  async drainOnce(): Promise<void> {
    if (!this.connectivity.isOnline()) return;

    const pending = await this.queue.peekPending();
    for (const entry of pending) {
      const path = ENTITY_ENDPOINTS[entry.entity];
      if (!path) continue;
      try {
        await this.api.request(entry.operation === "create" ? "POST" : "PATCH", path, entry.payload);
        await this.queue.remove(entry.id);
      } catch {
        return;
      }
    }
  }
}
