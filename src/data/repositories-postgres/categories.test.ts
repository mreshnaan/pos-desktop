import "fake-indexeddb/auto";
import { describe, expect, it, vi } from "vitest";
import { createCategoriesRepo } from "./categories";
import type { ILocalStore } from "../local/ILocalStore";
import type { IOutboxQueue } from "../local/IOutboxQueue";
import type { IApiClient } from "../local/IApiClient";
import type { CategoryDoc } from "../schemas";
import type { WithId } from "../repositories/helpers";

function fakeLocalStore(initial: WithId<CategoryDoc>[]): ILocalStore<WithId<CategoryDoc>> {
  const map = new Map(initial.map((c) => [c.id, c]));
  return {
    get: async (id) => map.get(id) ?? null,
    getAll: async () => [...map.values()],
    put: async (id, value) => void map.set(id, value),
    delete: async (id) => void map.delete(id),
  };
}

describe("categoriesRepo (postgres-backed)", () => {
  it("watchAll immediately invokes the callback with the cached rows", async () => {
    const localStore = fakeLocalStore([{ id: "c1", name: "Drinks", sortOrder: 1, active: true }]);
    const queue: IOutboxQueue = { enqueue: vi.fn(), peekPending: vi.fn(async () => []), remove: vi.fn() };
    const api: IApiClient = { request: vi.fn() };
    const repo = createCategoriesRepo(localStore, queue, api);

    const cb = vi.fn();
    repo.watchAll(cb);
    await Promise.resolve();

    expect(cb).toHaveBeenCalledWith([{ id: "c1", name: "Drinks", sortOrder: 1, active: true }]);
  });

  it("save() rejects invalid data before enqueueing", async () => {
    const localStore = fakeLocalStore([]);
    const queue: IOutboxQueue = { enqueue: vi.fn(), peekPending: vi.fn(async () => []), remove: vi.fn() };
    const api: IApiClient = { request: vi.fn() };
    const repo = createCategoriesRepo(localStore, queue, api);

    await expect(repo.save(null, { name: "", sortOrder: 1, active: true })).rejects.toThrow();
    expect(queue.enqueue).not.toHaveBeenCalled();
  });

  it("save() enqueues a create operation and optimistically updates the local cache", async () => {
    const localStore = fakeLocalStore([]);
    const queue: IOutboxQueue = { enqueue: vi.fn(), peekPending: vi.fn(async () => []), remove: vi.fn() };
    const api: IApiClient = { request: vi.fn() };
    const repo = createCategoriesRepo(localStore, queue, api);

    const id = await repo.save(null, { name: "Grocery", sortOrder: 2, active: true });

    expect(queue.enqueue).toHaveBeenCalledWith(
      expect.objectContaining({ entity: "categories", operation: "create" }),
    );
    expect(await localStore.get(id)).toMatchObject({ name: "Grocery" });
  });

  it("deactivate() enqueues an update operation with active:false", async () => {
    const localStore = fakeLocalStore([{ id: "c1", name: "Drinks", sortOrder: 1, active: true }]);
    const queue: IOutboxQueue = { enqueue: vi.fn(), peekPending: vi.fn(async () => []), remove: vi.fn() };
    const api: IApiClient = { request: vi.fn() };
    const repo = createCategoriesRepo(localStore, queue, api);

    await repo.deactivate("c1");

    expect(queue.enqueue).toHaveBeenCalledWith(
      expect.objectContaining({ entity: "categories", operation: "update" }),
    );
    expect(await localStore.get("c1")).toMatchObject({ active: false });
  });
});
