import { describe, expect, it, beforeAll, afterAll, beforeEach } from "vitest";
import { sql } from "drizzle-orm";
import { createDbClient, type Db } from "../db/client";
import { usersTable } from "../db/schema";
import { UsersRepository } from "./UsersRepository";
import { loadConfig } from "../config";

let db: Db;
let repo: UsersRepository;

beforeAll(() => {
  db = createDbClient(loadConfig().databaseUrl);
  repo = new UsersRepository(db);
});

beforeEach(async () => {
  await db.execute(sql`TRUNCATE TABLE ${usersTable} CASCADE`);
});

afterAll(async () => {
  await db.execute(sql`TRUNCATE TABLE ${usersTable} CASCADE`);
});

describe("UsersRepository", () => {
  it("creates a user and finds them by email", async () => {
    await repo.create({
      email: "admin@example.com",
      passwordHash: "hashed",
      name: "Admin",
      role: "admin",
      active: true,
    });

    const found = await repo.findByEmail("admin@example.com");

    expect(found?.name).toBe("Admin");
  });

  it("returns null for an unknown email", async () => {
    const found = await repo.findByEmail("nobody@example.com");
    expect(found).toBeNull();
  });

  it("finds a user by id", async () => {
    const created = await repo.create({
      email: "cash@example.com",
      passwordHash: "hashed",
      name: "Cashier",
      role: "cashier",
      active: true,
    });

    const found = await repo.findById(created.id);

    expect(found?.email).toBe("cash@example.com");
  });
});
