import { asc, eq } from "drizzle-orm";
import type { Db } from "../db/client";
import { categoriesTable, type CategoryRow, type NewCategoryRow } from "../db/schema";

export class CategoriesRepository {
  constructor(private readonly db: Db) {}

  async listActive(): Promise<CategoryRow[]> {
    return this.db
      .select()
      .from(categoriesTable)
      .where(eq(categoriesTable.active, true))
      .orderBy(asc(categoriesTable.sortOrder));
  }

  async create(data: NewCategoryRow): Promise<CategoryRow> {
    const [row] = await this.db.insert(categoriesTable).values(data).returning();
    return row;
  }

  async update(id: string, data: Partial<NewCategoryRow>): Promise<CategoryRow> {
    const [row] = await this.db
      .update(categoriesTable)
      .set({ ...data, updatedAt: new Date() })
      .where(eq(categoriesTable.id, id))
      .returning();
    return row;
  }

  async deactivate(id: string): Promise<void> {
    await this.db
      .update(categoriesTable)
      .set({ active: false, updatedAt: new Date() })
      .where(eq(categoriesTable.id, id));
  }
}
