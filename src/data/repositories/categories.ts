import { invoke } from "@tauri-apps/api/core";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import type { WithId } from "./helpers";

export type Unsubscribe = () => void;

interface CategoryRustRow {
  id: string;
  name: string;
  sortOrder: number;
  active: boolean;
  updatedAt: string;
  parentId: string | null;
}

function toDoc(row: CategoryRustRow): WithId<CategoryDoc> {
  return { id: row.id, name: row.name, sortOrder: row.sortOrder, active: row.active, parentId: row.parentId };
}

// Sub-categories listed directly under their parent, not interleaved by
// sortOrder across the whole flat list.
export function orderCategoriesForDisplay(categories: WithId<CategoryDoc>[]): WithId<CategoryDoc>[] {
  const topLevel = categories.filter((c) => c.parentId === null).sort((a, b) => a.sortOrder - b.sortOrder);
  const topLevelIds = new Set(topLevel.map((c) => c.id));
  const result: WithId<CategoryDoc>[] = [];
  for (const parent of topLevel) {
    result.push(parent);
    const children = categories.filter((c) => c.parentId === parent.id).sort((a, b) => a.sortOrder - b.sortOrder);
    result.push(...children);
  }
  // A child whose parent isn't in this list (e.g. the parent was
  // deactivated on another device before this device saw the child) would
  // otherwise vanish silently -- surface it instead of hiding it.
  const orphans = categories
    .filter((c) => c.parentId !== null && !topLevelIds.has(c.parentId))
    .sort((a, b) => a.sortOrder - b.sortOrder);
  result.push(...orphans);
  return result;
}

// `invoke("list_categories")` is a one-shot fetch, not a live subscription.
// Without this, CategoriesPage.tsx -- which calls `watchAll` exactly
// once on mount and never again -- would silently go stale after every
// save()/deactivate(), even though the underlying write succeeded. This was
// caught by real, hands-on manual verification (Task 10), not by Task 8's
// original unit tests, which only assert `invoke` was called correctly and
// never exercise a second render after a mutation.
//
// Fix: keep every registered `watchAll` callback in `listeners`, and have
// save()/deactivate() trigger a re-fetch + re-broadcast to all of them after
// their own invoke() succeeds -- a minimal pub/sub layered on top of the
// one-shot Tauri command, restoring the "watch" semantics CategoriesPage.tsx
// already depends on, without changing that file or the public shape here
// (`watchAll(cb): Unsubscribe`, `save(id, data): Promise<string>`,
// `deactivate(id): Promise<void>` are unchanged).
const listeners = new Set<(rows: WithId<CategoryDoc>[]) => void>();

function refreshListeners(): void {
  invoke<CategoryRustRow[]>("list_categories")
    .then((rows) => {
      const mapped = rows.map(toDoc);
      listeners.forEach((cb) => cb(mapped));
    })
    .catch((error: unknown) => {
      console.error("categoriesRepo: refresh after mutation failed", error);
    });
}

export const categoriesRepo = {
  watchAll(cb: (rows: WithId<CategoryDoc>[]) => void): Unsubscribe {
    listeners.add(cb);
    invoke<CategoryRustRow[]>("list_categories")
      .then((rows) => cb(rows.map(toDoc)))
      .catch((error: unknown) => {
        console.error("categoriesRepo.watchAll: list_categories failed", error);
      });
    return () => {
      listeners.delete(cb);
    };
  },

  async save(id: string | null, data: CategoryDoc): Promise<string> {
    const clean = categorySchema.parse(data);
    if (id) {
      const row = await invoke<CategoryRustRow>("update_category", {
        id,
        name: clean.name,
        sortOrder: clean.sortOrder,
        active: clean.active,
        parentId: clean.parentId,
      });
      refreshListeners();
      return row.id;
    }
    const row = await invoke<CategoryRustRow>("create_category", {
      name: clean.name,
      sortOrder: clean.sortOrder,
      parentId: clean.parentId,
    });
    refreshListeners();
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_category", { id });
    refreshListeners();
  },
};
