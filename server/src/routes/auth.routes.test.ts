import { describe, expect, it, beforeAll, beforeEach, afterAll } from "vitest";
import request from "supertest";
import { sql } from "drizzle-orm";
import { createDbClient, type Db } from "../db/client";
import { usersTable } from "../db/schema";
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
  await db.execute(sql`TRUNCATE TABLE ${usersTable} CASCADE`);
});

afterAll(async () => {
  await db.execute(sql`TRUNCATE TABLE ${usersTable} CASCADE`);
});

describe("POST /auth/login, GET /auth/me, POST /auth/logout", () => {
  it("logs in with correct credentials, returns the session user via /auth/me, then logs out", async () => {
    const hash = await authService.hashPassword("s3cret-pass");
    await usersRepo.create({
      email: "admin@example.com",
      passwordHash: hash,
      name: "Admin",
      role: "admin",
      active: true,
    });

    const app = createApp();
    const agent = request.agent(app);

    const loginRes = await agent
      .post("/auth/login")
      .send({ email: "admin@example.com", password: "s3cret-pass" });
    expect(loginRes.status).toBe(200);
    expect(loginRes.body.user.email).toBe("admin@example.com");

    const meRes = await agent.get("/auth/me");
    expect(meRes.status).toBe(200);
    expect(meRes.body.user.role).toBe("admin");

    const logoutRes = await agent.post("/auth/logout");
    expect(logoutRes.status).toBe(200);

    const meAfterLogout = await agent.get("/auth/me");
    expect(meAfterLogout.status).toBe(401);
  });

  it("rejects login with a wrong password", async () => {
    const hash = await authService.hashPassword("the-real-one");
    await usersRepo.create({
      email: "cash@example.com", passwordHash: hash, name: "Cashier", role: "cashier", active: true,
    });

    const app = createApp();
    const res = await request(app)
      .post("/auth/login")
      .send({ email: "cash@example.com", password: "wrong" });

    expect(res.status).toBe(401);
  });
});
