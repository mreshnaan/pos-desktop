import { describe, expect, it, beforeAll, beforeEach, afterAll } from "vitest";
import request from "supertest";
import { sql } from "drizzle-orm";
import { createDbClient, type Db } from "../db/client";
import { usersTable, categoriesTable } from "../db/schema";
import { UsersRepository } from "../repositories/UsersRepository";
import { AuthService } from "../services/AuthService";
import { createApp } from "../app";
import { loadConfig } from "../config";

let db: Db;
let usersRepo: UsersRepository;
let authService: AuthService;

beforeAll(() => {
  db = createDbClient(loadConfig().databaseUrl);
  usersRepo = new UsersRepository(db);
  authService = new AuthService(usersRepo);
});

beforeEach(async () => {
  await db.execute(sql`TRUNCATE TABLE ${categoriesTable} CASCADE`);
  await db.execute(sql`TRUNCATE TABLE ${usersTable} CASCADE`);
});

afterAll(async () => {
  await db.execute(sql`TRUNCATE TABLE ${categoriesTable} CASCADE`);
  await db.execute(sql`TRUNCATE TABLE ${usersTable} CASCADE`);
});

async function loginAsAdmin(app: ReturnType<typeof createApp>) {
  const hash = await authService.hashPassword("adminpass");
  await usersRepo.create({
    email: "admin@example.com", passwordHash: hash, name: "Admin", role: "admin", active: true,
  });
  const agent = request.agent(app);
  await agent.post("/auth/login").send({ email: "admin@example.com", password: "adminpass" });
  return agent;
}

describe("Categories routes", () => {
  it("rejects unauthenticated access", async () => {
    const app = createApp();
    const res = await request(app).get("/api/categories");
    expect(res.status).toBe(401);
  });

  it("creates and lists a category for an authenticated admin", async () => {
    const app = createApp();
    const agent = await loginAsAdmin(app);

    const createRes = await agent.post("/api/categories").send({ name: "Drinks", sortOrder: 1, active: true });
    expect(createRes.status).toBe(201);

    const listRes = await agent.get("/api/categories");
    expect(listRes.status).toBe(200);
    expect(listRes.body.categories).toHaveLength(1);
    expect(listRes.body.categories[0].name).toBe("Drinks");
  });

  it("rejects an invalid category body with 400", async () => {
    const app = createApp();
    const agent = await loginAsAdmin(app);

    const res = await agent.post("/api/categories").send({ name: "", sortOrder: 1, active: true });

    expect(res.status).toBe(400);
  });
});
