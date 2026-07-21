import { describe, expect, it, beforeAll, afterAll, beforeEach } from "vitest";
import { sql } from "drizzle-orm";
import { createDbClient, type Db } from "../db/client";
import { categoriesTable } from "../db/schema";
import { CategoriesRepository } from "./CategoriesRepository";
import { loadConfig } from "../config";

let db: Db;
let repo: CategoriesRepository;

beforeAll(() => {
  db = createDbClient(loadConfig().databaseUrl);
  repo = new CategoriesRepository(db);
});

beforeEach(async () => {
  await db.execute(sql`TRUNCATE TABLE ${categoriesTable} CASCADE`);
});

afterAll(async () => {
  await db.execute(sql`TRUNCATE TABLE ${categoriesTable} CASCADE`);
});

describe("CategoriesRepository", () => {
  it("creates and lists active categories, ordered by sortOrder", async () => {
    await repo.create({ name: "Drinks", sortOrder: 2, active: true });
    await repo.create({ name: "Grocery", sortOrder: 1, active: true });

    const rows = await repo.listActive();

    expect(rows.map((r) => r.name)).toEqual(["Grocery", "Drinks"]);
  });

  it("excludes deactivated categories from listActive", async () => {
    const created = await repo.create({ name: "Temp", sortOrder: 1, active: true });
    await repo.deactivate(created.id);

    const rows = await repo.listActive();

    expect(rows).toHaveLength(0);
  });

  it("updates a category's fields", async () => {
    const created = await repo.create({ name: "Old Name", sortOrder: 1, active: true });

    const updated = await repo.update(created.id, { name: "New Name" });

    expect(updated.name).toBe("New Name");
  });
});
