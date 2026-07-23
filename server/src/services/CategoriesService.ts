import { categorySchema, type CategoryDoc } from "../../../src/data/schemas";
import type { CategoriesRepository } from "../repositories/CategoriesRepository";
import type { CategoryRow } from "../db/schema";

export class CategoriesService {
  constructor(private readonly repo: CategoriesRepository) {}

  async list(): Promise<CategoryRow[]> {
    return this.repo.listActive();
  }

  async save(id: string | null, data: CategoryDoc): Promise<CategoryRow> {
    const clean = categorySchema.parse(data);
    return id ? this.repo.update(id, clean) : this.repo.create(clean);
  }

  async deactivate(id: string): Promise<void> {
    await this.repo.deactivate(id);
  }
}
