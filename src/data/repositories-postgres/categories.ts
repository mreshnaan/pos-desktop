import { categorySchema, type CategoryDoc } from "@/data/schemas";
import type { ILocalStore } from "@/data/local/ILocalStore";
import type { IOutboxQueue } from "@/data/local/IOutboxQueue";
import type { IApiClient } from "@/data/local/IApiClient";
import type { WithId } from "@/data/repositories/helpers";

export type Unsubscribe = () => void;

const ENTITY_CATEGORIES = "categories";

export function createCategoriesRepo(
  localStore: ILocalStore<WithId<CategoryDoc>>,
  queue: IOutboxQueue,
  _api: IApiClient,
) {
  return {
    watchAll(cb: (rows: WithId<CategoryDoc>[]) => void): Unsubscribe {
      void localStore
        .getAll()
        .then((rows) => cb(rows.filter((r) => r.active).sort((a, b) => a.sortOrder - b.sortOrder)));
      return () => {};
    },

    async save(id: string | null, data: CategoryDoc): Promise<string> {
      const clean = categorySchema.parse(data);
      const finalId = id ?? crypto.randomUUID();
      await localStore.put(finalId, { id: finalId, ...clean });
      await queue.enqueue({
        entity: ENTITY_CATEGORIES,
        operation: id ? "update" : "create",
        payload: { id: finalId, ...clean },
        idempotencyKey: crypto.randomUUID(),
      });
      return finalId;
    },

    async deactivate(id: string): Promise<void> {
      const existing = await localStore.get(id);
      if (!existing) return;
      const updated = { ...existing, active: false };
      await localStore.put(id, updated);
      await queue.enqueue({
        entity: ENTITY_CATEGORIES,
        operation: "update",
        payload: updated,
        idempotencyKey: crypto.randomUUID(),
      });
    },
  };
}
