import { describe, expect, it, vi, beforeEach } from "vitest";
import { SyncEngine } from "./SyncEngine";
import type { IOutboxQueue, OutboxEntry } from "./IOutboxQueue";
import type { IApiClient } from "./IApiClient";
import type { IConnectivityMonitor } from "./IConnectivityMonitor";

function fakeQueue(entries: OutboxEntry[]): IOutboxQueue {
  let store = [...entries];
  return {
    enqueue: vi.fn(),
    peekPending: vi.fn(async () => store),
    remove: vi.fn(async (id: string) => {
      store = store.filter((e) => e.id !== id);
    }),
  };
}

function fakeConnectivity(online: boolean): IConnectivityMonitor {
  return { isOnline: () => online, onChange: vi.fn(() => () => {}) };
}

describe("SyncEngine.drainOnce", () => {
  it("does nothing when offline", async () => {
    const queue = fakeQueue([
      { id: "e1", entity: "categories", operation: "create", payload: {}, idempotencyKey: "k1", createdAt: 1 },
    ]);
    const api: IApiClient = { request: vi.fn() };
    const engine = new SyncEngine(queue, api, fakeConnectivity(false));

    await engine.drainOnce();

    expect(api.request).not.toHaveBeenCalled();
    expect(await queue.peekPending()).toHaveLength(1);
  });

  it("sends each pending entry to the API and removes it on success", async () => {
    const queue = fakeQueue([
      { id: "e1", entity: "categories", operation: "create", payload: { name: "A" }, idempotencyKey: "k1", createdAt: 1 },
      { id: "e2", entity: "categories", operation: "create", payload: { name: "B" }, idempotencyKey: "k2", createdAt: 2 },
    ]);
    const request = vi.fn().mockResolvedValue({ ok: true });
    const api: IApiClient = { request };
    const engine = new SyncEngine(queue, api, fakeConnectivity(true));

    await engine.drainOnce();

    expect(request).toHaveBeenNthCalledWith(1, "POST", "/api/categories", { name: "A" });
    expect(request).toHaveBeenNthCalledWith(2, "POST", "/api/categories", { name: "B" });
    expect(await queue.peekPending()).toHaveLength(0);
  });

  it("stops draining and leaves remaining entries queued if one request fails", async () => {
    const queue = fakeQueue([
      { id: "e1", entity: "categories", operation: "create", payload: { name: "A" }, idempotencyKey: "k1", createdAt: 1 },
      { id: "e2", entity: "categories", operation: "create", payload: { name: "B" }, idempotencyKey: "k2", createdAt: 2 },
    ]);
    const request = vi.fn().mockRejectedValueOnce(new Error("network drop"));
    const api: IApiClient = { request };
    const engine = new SyncEngine(queue, api, fakeConnectivity(true));

    await engine.drainOnce();

    expect(request).toHaveBeenCalledTimes(1);
    expect(await queue.peekPending()).toHaveLength(2);
  });
});
