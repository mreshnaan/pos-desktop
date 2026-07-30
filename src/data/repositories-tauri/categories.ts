import { invoke } from "@tauri-apps/api/core";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

export type Unsubscribe = () => void;

interface CategoryRustRow {
  id: string;
  name: string;
  sortOrder: number;
  active: boolean;
  updatedAt: string;
}

function toDoc(row: CategoryRustRow): WithId<CategoryDoc> {
  return { id: row.id, name: row.name, sortOrder: row.sortOrder, active: row.active };
}

export const categoriesRepo = {
  watchAll(cb: (rows: WithId<CategoryDoc>[]) => void): Unsubscribe {
    invoke<CategoryRustRow[]>("list_categories")
      .then((rows) => cb(rows.map(toDoc)))
      .catch((error: unknown) => {
        console.error("categoriesRepo.watchAll: list_categories failed", error);
      });
    return () => {};
  },

  async save(id: string | null, data: CategoryDoc): Promise<string> {
    const clean = categorySchema.parse(data);
    if (id) {
      const row = await invoke<CategoryRustRow>("update_category", {
        id,
        name: clean.name,
        sortOrder: clean.sortOrder,
        active: clean.active,
      });
      return row.id;
    }
    const row = await invoke<CategoryRustRow>("create_category", {
      name: clean.name,
      sortOrder: clean.sortOrder,
    });
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_category", { id });
  },
};
