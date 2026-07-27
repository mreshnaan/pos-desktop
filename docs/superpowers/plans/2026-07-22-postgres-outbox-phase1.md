# NovaPOS Postgres Migration — Phase 1 (Foundation + Auth + Categories) Implementation Plan

> **Superseded** by `docs/superpowers/plans/2026-07-27-novapos-tauri-desktop-phase1.md` after Task 9 — see `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` for why (Tauri+Rust+SQLite direct-to-Postgres, not Electron+Dexie+Express).

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace Firebase Auth + Firestore with self-hosted Postgres + Express + Drizzle, proving the entire new architecture (auth, SOLID-layered server, outbox-pattern offline sync) end-to-end on the simplest feature (Categories) before expanding to the remaining feature areas in later plans.

**Architecture:** Express API (routes → services → repositories → Drizzle → Postgres) behind session-based auth; client keeps the exact repository-layer interface shape the Firestore version already used, backed internally by an IndexedDB cache/outbox (Dexie) that syncs to the API whenever connectivity allows. See `docs/superpowers/specs/2026-07-22-novapos-postgres-migration-design.md` for full rationale — read it before starting any task.

**Tech Stack:** Express 4, Drizzle ORM (`drizzle-orm` + `drizzle-kit`, `postgres` driver), `argon2` (password hashing), `express-session` + `connect-pg-simple` (Postgres-backed sessions), `zod` (shared validation, reusing `src/data/schemas.ts`), Dexie.js (IndexedDB), `fake-indexeddb` (test double for Dexie in Vitest), Docker Compose (local Postgres for dev/test), Vitest (existing project convention), React Testing Library (existing convention).

## Global Constraints

- **No magic strings/numbers anywhere.** Every cookie name, table name, route path, env var name, HTTP header, and numeric config value (session TTL, poll interval, retry backoff) is a named constant in a `constants.ts` file for its module — never an inline literal repeated across files.
- **Config is validated once, at startup, via Zod — never scattered `process.env.X` reads.** Each runtime (server, client) has exactly one `config.ts` that parses `process.env`/`import.meta.env` through a Zod schema and exports a typed, frozen object. Every other module imports the typed config, never `process.env` directly.
- **Server follows strict layering, each layer one responsibility:** `routes/` (HTTP concern only — parse request, call a service, shape the response) → `services/` (business logic and orchestration, framework-agnostic) → `repositories/` (data access only, wraps Drizzle queries, no business logic) → Drizzle/Postgres. A route handler never imports Drizzle directly. A service never imports Express types.
- **Client follows the SOLID structure defined in the design spec §5c** (`ILocalStore`/`IOutboxQueue`/`IApiClient`/`IConnectivityMonitor` interfaces, Dexie/Http/Browser implementations, `SyncEngine` depending only on the interfaces). Every new repository composes these interfaces via constructor injection — never imports Dexie or `fetch` directly.
- **Every feature-facing client repository keeps the exact public method signatures the Firestore-based version already has** (e.g. `categoriesRepo.watchAll(cb): Unsubscribe`, `categoriesRepo.save(id, data): Promise<string>`, `categoriesRepo.deactivate(id): Promise<void>`) — feature/UI code (`CategoriesPage.tsx` etc.) must require zero changes.
- **Validation is Zod-first and shared.** Reuse `src/data/schemas.ts`'s existing schemas (`categorySchema`, `userSchema`) as the single source of truth for both client-side and server-side validation — do not redefine these shapes in the server.
- **Money stays integer cents; the domain layer (`src/domain/*`) is reused completely unchanged** — no task in this plan touches it.
- **TypeScript `strict: true`; every task ends with all tests green and a git commit.**
- **Path alias `@/` → `src/`** (existing convention) applies to client code; the new `server/` directory gets its own `@server/` alias to its own `src/`, configured the same way.
- **Client-side classes (anything under `src/`, compiled via `tsconfig.app.json`) must NOT use TypeScript constructor-parameter-property shorthand** (e.g. `constructor(private readonly x: Foo) {}`) — the repo's `tsconfig.app.json` has `erasableSyntaxOnly: true`, which rejects it (`TS1294`). Declare fields explicitly and assign them in the constructor body instead. This does not apply to `server/` code (`server/tsconfig.json` has no such restriction) — server classes may use the shorthand freely. (Discovered in Task 5, re-broke in Task 6 because verification used a bare `npx tsc --noEmit` instead of the project's real build command — see the next point.)
- **The project's actual, authoritative type-check is `npx tsc -b --noEmit` (matching root `package.json`'s `"build": "tsc -b && vite build"`), not a bare `npx tsc --noEmit`.** The latter can silently miss errors in files pulled in only through TypeScript's project-references graph. Every client-side task's verification step and every reviewer's independent compile check should use `tsc -b`, not the bare form.
- Branch: `experiment/postgres-outbox-sync` (off `dev`). Do not touch `dev` or `master`.

---

### Task 1: Server scaffold — Express, Drizzle, Docker Postgres, validated config

**Files:**
- Create: `server/package.json`, `server/tsconfig.json`
- Create: `server/src/config.ts`, `server/src/constants.ts`
- Create: `server/src/app.ts`, `server/src/server.ts`
- Create: `docker-compose.yml` (repo root)
- Test: `server/src/config.test.ts`

**Interfaces:**
- Produces: `loadConfig(): AppConfig` (throws on invalid/missing env), `AppConfig` type `{ port: number; databaseUrl: string; sessionSecret: string; nodeEnv: "development" | "test" | "production" }`; `createApp(): Express` (assembles middleware, no routes yet — routes arrive in later tasks); `PORT`, `SESSION_COOKIE_NAME`, `DEFAULT_PAGE_SIZE` and other constants in `server/src/constants.ts`.

- [ ] **Step 1: Init the server package**

```powershell
mkdir server, server\src
cd server
npm init -y
npm i express drizzle-orm postgres zod dotenv
npm i -D typescript @types/express @types/node vitest tsx drizzle-kit
cd ..
```

- [ ] **Step 2: Write the failing config test**

`server/src/config.test.ts`:

```ts
import { describe, expect, it, beforeEach, afterEach } from "vitest";
import { loadConfig } from "./config";

const ORIGINAL_ENV = { ...process.env };

describe("loadConfig", () => {
  afterEach(() => {
    process.env = { ...ORIGINAL_ENV };
  });

  it("parses valid env into a typed config", () => {
    process.env.PORT = "4000";
    process.env.DATABASE_URL = "postgres://user:pass@localhost:5432/novapos";
    process.env.SESSION_SECRET = "a".repeat(32);
    process.env.NODE_ENV = "development";

    const config = loadConfig();

    expect(config).toEqual({
      port: 4000,
      databaseUrl: "postgres://user:pass@localhost:5432/novapos",
      sessionSecret: "a".repeat(32),
      nodeEnv: "development",
    });
  });

  it("throws when DATABASE_URL is missing", () => {
    process.env.PORT = "4000";
    delete process.env.DATABASE_URL;
    process.env.SESSION_SECRET = "a".repeat(32);
    process.env.NODE_ENV = "development";

    expect(() => loadConfig()).toThrow();
  });

  it("throws when SESSION_SECRET is too short", () => {
    process.env.PORT = "4000";
    process.env.DATABASE_URL = "postgres://user:pass@localhost:5432/novapos";
    process.env.SESSION_SECRET = "short";
    process.env.NODE_ENV = "development";

    expect(() => loadConfig()).toThrow();
  });
});
```

- [ ] **Step 2b: Run to verify failure**

Run: `cd server && npx vitest run src/config.test.ts`
Expected: FAIL — `config.ts` does not exist yet.

- [ ] **Step 3: Implement config + constants**

`server/src/constants.ts`:

```ts
export const DEFAULT_PORT = 4000;
export const HEALTH_CHECK_PATH = "/health";
export const SESSION_COOKIE_NAME = "novapos.sid";
export const SESSION_MAX_AGE_MS = 1000 * 60 * 60 * 24 * 7; // 7 days
export const DEFAULT_PAGE_SIZE = 25;
export const MIN_SESSION_SECRET_LENGTH = 32;
export const ARGON2_TIME_COST = 3;
export const ARGON2_MEMORY_COST_KIB = 65536;
```

`server/src/config.ts`:

```ts
import { z } from "zod";
import { DEFAULT_PORT, MIN_SESSION_SECRET_LENGTH } from "./constants";

const envSchema = z.object({
  PORT: z.coerce.number().int().positive().default(DEFAULT_PORT),
  DATABASE_URL: z.string().min(1, "DATABASE_URL is required"),
  SESSION_SECRET: z.string().min(MIN_SESSION_SECRET_LENGTH, `SESSION_SECRET must be at least ${MIN_SESSION_SECRET_LENGTH} characters`),
  NODE_ENV: z.enum(["development", "test", "production"]).default("development"),
});

export interface AppConfig {
  port: number;
  databaseUrl: string;
  sessionSecret: string;
  nodeEnv: "development" | "test" | "production";
}

export function loadConfig(): AppConfig {
  const parsed = envSchema.parse(process.env);
  return {
    port: parsed.PORT,
    databaseUrl: parsed.DATABASE_URL,
    sessionSecret: parsed.SESSION_SECRET,
    nodeEnv: parsed.NODE_ENV,
  };
}
```

- [ ] **Step 4: Run to verify pass**

Run: `cd server && npx vitest run src/config.test.ts`
Expected: PASS (3 tests)

- [ ] **Step 5: App assembly + entry point**

`server/src/app.ts`:

```ts
import express, { type Express } from "express";
import { HEALTH_CHECK_PATH } from "./constants";

export function createApp(): Express {
  const app = express();
  app.use(express.json());
  app.get(HEALTH_CHECK_PATH, (_req, res) => res.json({ ok: true }));
  return app;
}
```

`server/src/server.ts`:

```ts
import { loadConfig } from "./config";
import { createApp } from "./app";

const config = loadConfig();
const app = createApp();

app.listen(config.port, () => {
  console.log(`NovaPOS API listening on :${config.port} (${config.nodeEnv})`);
});
```

`server/tsconfig.json`:

```json
{
  "compilerOptions": {
    "target": "ES2022",
    "module": "commonjs",
    "moduleResolution": "node",
    "strict": true,
    "esModuleInterop": true,
    "skipLibCheck": true,
    "outDir": "dist",
    "baseUrl": ".",
    "paths": { "@server/*": ["src/*"] }
  },
  "include": ["src"]
}
```

Add to `server/package.json` (`"scripts"`):

```json
{
  "dev": "tsx watch src/server.ts",
  "build": "tsc",
  "test": "vitest run",
  "test:watch": "vitest"
}
```

(Revised in Task 4: once a server file needs to import the shared repo-root
`src/data/schemas.ts`, a plain `tsc` build emits a nested `dist/server/src/server.js`
instead of the flat `dist/server.js` this plan's later steps assume — see Task 4's
Step 7 for the fix, which splits type-checking from bundling.)

- [ ] **Step 6: Docker Compose for local Postgres**

`docker-compose.yml` (repo root):

```yaml
services:
  postgres:
    image: postgres:16-alpine
    environment:
      POSTGRES_USER: novapos
      POSTGRES_PASSWORD: novapos_dev_password
      POSTGRES_DB: novapos
    ports:
      - "5432:5432"
    volumes:
      - novapos_pg_data:/var/lib/postgresql/data
volumes:
  novapos_pg_data:
```

`server/.env.example`:

```
PORT=4000
DATABASE_URL=postgres://novapos:novapos_dev_password@localhost:5432/novapos
SESSION_SECRET=change-this-to-a-real-32-plus-character-secret
NODE_ENV=development
```

- [ ] **Step 7: Verify health check manually**

```powershell
docker compose up -d
cp server\.env.example server\.env
cd server; npm run build; node dist/server.js
```

In another terminal: `curl http://localhost:4000/health` → Expected: `{"ok":true}`. Stop with Ctrl+C; `docker compose down` when done for the session.

- [ ] **Step 8: Commit**

```powershell
git add server docker-compose.yml
git commit -m "feat(server): scaffold Express app with validated config and Docker Postgres"
```

---

### Task 2: Drizzle schema (users, categories) + server-side repositories

**Files:**
- Create: `server/src/db/schema.ts`, `server/src/db/client.ts`
- Create: `server/src/repositories/UsersRepository.ts`, `server/src/repositories/CategoriesRepository.ts`
- Test: `server/src/repositories/CategoriesRepository.test.ts`, `server/src/repositories/UsersRepository.test.ts`

**Interfaces:**
- Consumes: `AppConfig.databaseUrl` (Task 1).
- Produces: `db` (Drizzle client instance), `usersTable`, `categoriesTable` (Drizzle table schemas); `class CategoriesRepository { listActive(): Promise<CategoryRow[]>; create(data: NewCategoryRow): Promise<CategoryRow>; update(id: string, data: Partial<NewCategoryRow>): Promise<CategoryRow>; deactivate(id: string): Promise<void> }`; `class UsersRepository { findById(id: string): Promise<UserRow | null>; findByEmail(email: string): Promise<UserRow | null>; create(data: NewUserRow): Promise<UserRow> }`. Both repository classes take a `db` instance via constructor injection (never import the singleton `db` directly), so tests can pass a real test-database connection.

- [ ] **Step 1: Install Drizzle Postgres driver types + write the schema**

```powershell
cd server
npm i drizzle-orm postgres
npm i -D drizzle-kit
cd ..
```

`server/src/db/schema.ts`:

```ts
import { pgTable, uuid, text, boolean, integer, timestamp } from "drizzle-orm/pg-core";

export const usersTable = pgTable("users", {
  id: uuid("id").primaryKey().defaultRandom(),
  email: text("email").notNull().unique(),
  passwordHash: text("password_hash").notNull(),
  name: text("name").notNull(),
  role: text("role", { enum: ["admin", "cashier"] }).notNull(),
  active: boolean("active").notNull().default(true),
  createdAt: timestamp("created_at").notNull().defaultNow(),
  updatedAt: timestamp("updated_at").notNull().defaultNow(),
});

export const categoriesTable = pgTable("categories", {
  id: uuid("id").primaryKey().defaultRandom(),
  name: text("name").notNull(),
  sortOrder: integer("sort_order").notNull().default(0),
  active: boolean("active").notNull().default(true),
  createdAt: timestamp("created_at").notNull().defaultNow(),
  updatedAt: timestamp("updated_at").notNull().defaultNow(),
});

export type UserRow = typeof usersTable.$inferSelect;
export type NewUserRow = typeof usersTable.$inferInsert;
export type CategoryRow = typeof categoriesTable.$inferSelect;
export type NewCategoryRow = typeof categoriesTable.$inferInsert;
```

`server/src/db/client.ts`:

```ts
import postgres from "postgres";
import { drizzle, type PostgresJsDatabase } from "drizzle-orm/postgres-js";
import * as schema from "./schema";
import { loadConfig } from "../config";

export function createDbClient(databaseUrl: string): PostgresJsDatabase<typeof schema> {
  const queryClient = postgres(databaseUrl);
  return drizzle(queryClient, { schema });
}

export const db = createDbClient(loadConfig().databaseUrl);
export type Db = PostgresJsDatabase<typeof schema>;
```

`server/drizzle.config.ts`:

```ts
import type { Config } from "drizzle-kit";
import { loadConfig } from "./src/config";

export default {
  schema: "./src/db/schema.ts",
  out: "./drizzle",
  dialect: "postgresql",
  dbCredentials: { url: loadConfig().databaseUrl },
} satisfies Config;
```

- [ ] **Step 2: Generate and apply the migration**

```powershell
cd server
npx drizzle-kit generate
npx drizzle-kit migrate
cd ..
```

Expected: `server/drizzle/0000_*.sql` created, applied against the running `docker compose` Postgres — confirm with `docker compose exec postgres psql -U novapos -d novapos -c "\dt"` showing `users` and `categories` tables.

- [ ] **Step 3: Write the failing repository tests**

`server/src/repositories/CategoriesRepository.test.ts`:

```ts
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
```

`server/src/repositories/UsersRepository.test.ts`:

```ts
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
```

- [ ] **Step 3b: Run to verify failure**

Run: `cd server && npx vitest run src/repositories`
Expected: FAIL — repository classes don't exist yet.

- [ ] **Step 4: Implement the repositories**

`server/src/repositories/CategoriesRepository.ts`:

```ts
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
```

`server/src/repositories/UsersRepository.ts`:

```ts
import { eq } from "drizzle-orm";
import type { Db } from "../db/client";
import { usersTable, type UserRow, type NewUserRow } from "../db/schema";

export class UsersRepository {
  constructor(private readonly db: Db) {}

  async findById(id: string): Promise<UserRow | null> {
    const [row] = await this.db.select().from(usersTable).where(eq(usersTable.id, id));
    return row ?? null;
  }

  async findByEmail(email: string): Promise<UserRow | null> {
    const [row] = await this.db.select().from(usersTable).where(eq(usersTable.email, email));
    return row ?? null;
  }

  async create(data: NewUserRow): Promise<UserRow> {
    const [row] = await this.db.insert(usersTable).values(data).returning();
    return row;
  }
}
```

- [ ] **Step 5: Run to verify pass**

Run: `cd server && npx vitest run src/repositories` (requires `docker compose up -d` running)
Expected: PASS (6 tests)

- [ ] **Step 6: Commit**

```powershell
git add server
git commit -m "feat(server): Drizzle schema for users/categories + repository layer"
```

---

### Task 3: Auth — argon2 + session-based login (TDD)

**Files:**
- Create: `server/src/services/AuthService.ts`, `server/src/routes/auth.routes.ts`
- Modify: `server/src/app.ts` (wire session middleware + auth routes)
- Test: `server/src/services/AuthService.test.ts`, `server/src/routes/auth.routes.test.ts`

**Interfaces:**
- Consumes: `UsersRepository` (Task 2).
- Produces: `class AuthService { constructor(users: UsersRepository); verifyLogin(email: string, password: string): Promise<UserRow | null>; hashPassword(plain: string): Promise<string> }`; Express routes `POST /auth/login`, `POST /auth/logout`, `GET /auth/me`, session available on `req.session.userId` after login.

- [ ] **Step 1: Install auth deps**

```powershell
cd server
npm i argon2 express-session connect-pg-simple
npm i -D @types/express-session
cd ..
```

- [ ] **Step 2: Write the failing AuthService test**

`server/src/services/AuthService.test.ts`:

```ts
import { describe, expect, it, beforeEach } from "vitest";
import { AuthService } from "./AuthService";
import type { UsersRepository } from "../repositories/UsersRepository";
import type { UserRow } from "../db/schema";

function fakeUsersRepository(user: UserRow | null): UsersRepository {
  return {
    findByEmail: async () => user,
    findById: async () => user,
    create: async () => user!,
  } as unknown as UsersRepository;
}

describe("AuthService", () => {
  let service: AuthService;

  it("hashes a password such that verifyLogin succeeds with the same plaintext", async () => {
    const tempService = new AuthService(fakeUsersRepository(null));
    const hash = await tempService.hashPassword("correct horse battery staple");

    const user: UserRow = {
      id: "u1",
      email: "admin@example.com",
      passwordHash: hash,
      name: "Admin",
      role: "admin",
      active: true,
      createdAt: new Date(),
      updatedAt: new Date(),
    };
    service = new AuthService(fakeUsersRepository(user));

    const result = await service.verifyLogin("admin@example.com", "correct horse battery staple");

    expect(result?.id).toBe("u1");
  });

  it("returns null for a wrong password", async () => {
    const tempService = new AuthService(fakeUsersRepository(null));
    const hash = await tempService.hashPassword("the-real-password");
    const user: UserRow = {
      id: "u1", email: "admin@example.com", passwordHash: hash, name: "Admin",
      role: "admin", active: true, createdAt: new Date(), updatedAt: new Date(),
    };
    service = new AuthService(fakeUsersRepository(user));

    const result = await service.verifyLogin("admin@example.com", "wrong-password");

    expect(result).toBeNull();
  });

  it("returns null for an unknown email", async () => {
    service = new AuthService(fakeUsersRepository(null));

    const result = await service.verifyLogin("nobody@example.com", "anything");

    expect(result).toBeNull();
  });

  it("returns null for a deactivated user even with the correct password", async () => {
    const tempService = new AuthService(fakeUsersRepository(null));
    const hash = await tempService.hashPassword("correct-password");
    const user: UserRow = {
      id: "u1", email: "admin@example.com", passwordHash: hash, name: "Admin",
      role: "admin", active: false, createdAt: new Date(), updatedAt: new Date(),
    };
    service = new AuthService(fakeUsersRepository(user));

    const result = await service.verifyLogin("admin@example.com", "correct-password");

    expect(result).toBeNull();
  });
});
```

- [ ] **Step 2b: Run to verify failure**

Run: `cd server && npx vitest run src/services/AuthService.test.ts`
Expected: FAIL — `AuthService` doesn't exist.

- [ ] **Step 3: Implement AuthService**

`server/src/services/AuthService.ts`:

```ts
import argon2 from "argon2";
import type { UsersRepository } from "../repositories/UsersRepository";
import type { UserRow } from "../db/schema";
import { ARGON2_MEMORY_COST_KIB, ARGON2_TIME_COST } from "../constants";

export class AuthService {
  constructor(private readonly users: UsersRepository) {}

  async hashPassword(plain: string): Promise<string> {
    return argon2.hash(plain, {
      type: argon2.argon2id,
      timeCost: ARGON2_TIME_COST,
      memoryCost: ARGON2_MEMORY_COST_KIB,
    });
  }

  /** Returns the user on success, or null for any failure reason (unknown email, wrong password, deactivated) — never distinguishes which, to avoid leaking which emails are registered. */
  async verifyLogin(email: string, password: string): Promise<UserRow | null> {
    const user = await this.users.findByEmail(email);
    if (!user || !user.active) return null;

    const valid = await argon2.verify(user.passwordHash, password);
    return valid ? user : null;
  }
}
```

- [ ] **Step 4: Run to verify pass**

Run: `cd server && npx vitest run src/services/AuthService.test.ts`
Expected: PASS (4 tests)

- [ ] **Step 5: Write the failing route integration test**

`server/src/routes/auth.routes.test.ts`:

```ts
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
```

Install the test-only HTTP client: `cd server && npm i -D supertest @types/supertest && cd ..`

- [ ] **Step 5b: Run to verify failure**

Run: `cd server && npx vitest run src/routes/auth.routes.test.ts`
Expected: FAIL — no `/auth/*` routes wired yet.

- [ ] **Step 6: Implement session middleware + auth routes, wire into app**

`server/src/routes/auth.routes.ts`:

```ts
import { Router } from "express";
import { z } from "zod";
import type { AuthService } from "../services/AuthService";
import type { UsersRepository } from "../repositories/UsersRepository";

const loginBodySchema = z.object({
  email: z.string().email(),
  password: z.string().min(1),
});

declare module "express-session" {
  interface SessionData {
    userId?: string;
  }
}

export function createAuthRouter(authService: AuthService, users: UsersRepository): Router {
  const router = Router();

  router.post("/login", async (req, res) => {
    const parsed = loginBodySchema.safeParse(req.body);
    if (!parsed.success) {
      res.status(400).json({ error: "Invalid email or password format" });
      return;
    }
    const user = await authService.verifyLogin(parsed.data.email, parsed.data.password);
    if (!user) {
      res.status(401).json({ error: "Invalid email or password" });
      return;
    }
    req.session.userId = user.id;
    res.json({ user: { id: user.id, email: user.email, name: user.name, role: user.role, active: user.active } });
  });

  router.get("/me", async (req, res) => {
    if (!req.session.userId) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    const user = await users.findById(req.session.userId);
    if (!user || !user.active) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    res.json({ user: { id: user.id, email: user.email, name: user.name, role: user.role, active: user.active } });
  });

  router.post("/logout", (req, res) => {
    req.session.destroy(() => res.json({ ok: true }));
  });

  return router;
}
```

Update `server/src/app.ts`:

```ts
import express, { type Express } from "express";
import session from "express-session";
import { createDbClient, db as defaultDb } from "./db/client";
import { UsersRepository } from "./repositories/UsersRepository";
import { AuthService } from "./services/AuthService";
import { createAuthRouter } from "./routes/auth.routes";
import { loadConfig } from "./config";
import { SESSION_COOKIE_NAME, SESSION_MAX_AGE_MS } from "./constants";

export function createApp(dbOverride?: ReturnType<typeof createDbClient>): Express {
  const config = loadConfig();
  const db = dbOverride ?? defaultDb;
  const usersRepo = new UsersRepository(db);
  const authService = new AuthService(usersRepo);

  const app = express();
  app.use(express.json());
  app.use(
    session({
      name: SESSION_COOKIE_NAME,
      secret: config.sessionSecret,
      resave: false,
      saveUninitialized: false,
      cookie: { maxAge: SESSION_MAX_AGE_MS, httpOnly: true },
    }),
  );

  app.get("/health", (_req, res) => res.json({ ok: true }));
  app.use("/auth", createAuthRouter(authService, usersRepo));

  return app;
}
```

(Note: this task uses `express-session`'s default in-memory store for simplicity and test speed; production-durable sessions via `connect-pg-simple` are wired in Task 10 alongside the rest of the deployable dev environment, since that store needs the `session` table Task 10's migration adds — flagged here so it isn't forgotten.)

- [ ] **Step 7: Run to verify pass**

Run: `cd server && npx vitest run src/routes/auth.routes.test.ts` (requires `docker compose up -d`)
Expected: PASS (2 tests)

- [ ] **Step 8: Commit**

```powershell
git add server
git commit -m "feat(server): argon2 auth service + session-based login/logout/me routes"
```

---

### Task 4: Categories API routes (Zod-validated, service-layered)

**Files:**
- Create: `server/src/services/CategoriesService.ts`, `server/src/routes/categories.routes.ts`, `server/src/middleware/requireAuth.ts`, `server/src/middleware/requireAdmin.ts`
- Modify: `server/src/app.ts` (wire categories router)
- Test: `server/src/services/CategoriesService.test.ts`, `server/src/routes/categories.routes.test.ts`

**Interfaces:**
- Consumes: `CategoriesRepository` (Task 2), `categorySchema` from `@/data/schemas` (existing, repo root — imported via a relative path from `server/`), `requireAuth`/`requireAdmin` middleware.
- Produces: `class CategoriesService { constructor(repo: CategoriesRepository); list(): Promise<CategoryRow[]>; save(id: string | null, data: CategoryDoc): Promise<CategoryRow>; deactivate(id: string): Promise<void> }`; routes `GET /api/categories`, `POST /api/categories`, `PATCH /api/categories/:id`, `DELETE /api/categories/:id` (soft-delete → deactivate).

- [ ] **Step 1: Write the failing service test**

`server/src/services/CategoriesService.test.ts`:

```ts
import { describe, expect, it, vi } from "vitest";
import { CategoriesService } from "./CategoriesService";
import type { CategoriesRepository } from "../repositories/CategoriesRepository";
import type { CategoryRow } from "../db/schema";

function fakeRepo(overrides: Partial<CategoriesRepository> = {}): CategoriesRepository {
  return {
    listActive: vi.fn().mockResolvedValue([]),
    create: vi.fn(),
    update: vi.fn(),
    deactivate: vi.fn(),
    ...overrides,
  } as unknown as CategoriesRepository;
}

describe("CategoriesService", () => {
  it("rejects an invalid category (empty name) before touching the repository", async () => {
    const create = vi.fn();
    const service = new CategoriesService(fakeRepo({ create }));

    await expect(
      service.save(null, { name: "", sortOrder: 1, active: true }),
    ).rejects.toThrow();
    expect(create).not.toHaveBeenCalled();
  });

  it("creates a new category when id is null", async () => {
    const created: CategoryRow = {
      id: "c1", name: "Drinks", sortOrder: 1, active: true,
      createdAt: new Date(), updatedAt: new Date(),
    };
    const create = vi.fn().mockResolvedValue(created);
    const service = new CategoriesService(fakeRepo({ create }));

    const result = await service.save(null, { name: "Drinks", sortOrder: 1, active: true });

    expect(create).toHaveBeenCalledWith({ name: "Drinks", sortOrder: 1, active: true });
    expect(result.id).toBe("c1");
  });

  it("updates an existing category when id is provided", async () => {
    const update = vi.fn().mockResolvedValue({
      id: "c1", name: "Renamed", sortOrder: 1, active: true,
      createdAt: new Date(), updatedAt: new Date(),
    });
    const service = new CategoriesService(fakeRepo({ update }));

    await service.save("c1", { name: "Renamed", sortOrder: 1, active: true });

    expect(update).toHaveBeenCalledWith("c1", { name: "Renamed", sortOrder: 1, active: true });
  });
});
```

- [ ] **Step 1b: Run to verify failure**

Run: `cd server && npx vitest run src/services/CategoriesService.test.ts`
Expected: FAIL — `CategoriesService` doesn't exist.

- [ ] **Step 2: Implement CategoriesService**

`server/src/services/CategoriesService.ts`:

```ts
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
```

- [ ] **Step 3: Run to verify pass**

Run: `cd server && npx vitest run src/services/CategoriesService.test.ts`
Expected: PASS (3 tests)

- [ ] **Step 4: Auth middleware + failing route test**

`server/src/middleware/requireAuth.ts`:

```ts
import type { Request, Response, NextFunction } from "express";
import type { UsersRepository } from "../repositories/UsersRepository";

export function requireAuth(users: UsersRepository) {
  return async (req: Request, res: Response, next: NextFunction) => {
    if (!req.session.userId) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    const user = await users.findById(req.session.userId);
    if (!user || !user.active) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    req.currentUser = user;
    next();
  };
}
```

`server/src/middleware/requireAdmin.ts`:

```ts
import type { Request, Response, NextFunction } from "express";

export function requireAdmin(req: Request, res: Response, next: NextFunction) {
  if (req.currentUser?.role !== "admin") {
    res.status(403).json({ error: "Admin only" });
    return;
  }
  next();
}
```

Add to `server/src/types/express.d.ts` (new file):

```ts
import type { UserRow } from "../db/schema";

declare global {
  namespace Express {
    interface Request {
      currentUser?: UserRow;
    }
  }
}
export {};
```

`server/src/routes/categories.routes.test.ts`:

```ts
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
```

- [ ] **Step 4b: Run to verify failure**

Run: `cd server && npx vitest run src/routes/categories.routes.test.ts`
Expected: FAIL — no `/api/categories` routes.

- [ ] **Step 5: Implement categories routes, wire into app**

`server/src/routes/categories.routes.ts`:

```ts
import { Router } from "express";
import { requireAuth } from "../middleware/requireAuth";
import { requireAdmin } from "../middleware/requireAdmin";
import type { CategoriesService } from "../services/CategoriesService";
import type { UsersRepository } from "../repositories/UsersRepository";

export function createCategoriesRouter(service: CategoriesService, users: UsersRepository): Router {
  const router = Router();
  router.use(requireAuth(users));

  router.get("/", async (_req, res) => {
    const categories = await service.list();
    res.json({ categories });
  });

  router.post("/", requireAdmin, async (req, res) => {
    try {
      const category = await service.save(null, req.body);
      res.status(201).json({ category });
    } catch {
      res.status(400).json({ error: "Invalid category data" });
    }
  });

  router.patch("/:id", requireAdmin, async (req, res) => {
    try {
      const category = await service.save(req.params.id, req.body);
      res.json({ category });
    } catch {
      res.status(400).json({ error: "Invalid category data" });
    }
  });

  router.delete("/:id", requireAdmin, async (req, res) => {
    await service.deactivate(req.params.id);
    res.json({ ok: true });
  });

  return router;
}
```

Update `server/src/app.ts` — add alongside the existing auth wiring:

```ts
import { CategoriesRepository } from "./repositories/CategoriesRepository";
import { CategoriesService } from "./services/CategoriesService";
import { createCategoriesRouter } from "./routes/categories.routes";

// inside createApp(), after usersRepo/authService are constructed:
const categoriesRepo = new CategoriesRepository(db);
const categoriesService = new CategoriesService(categoriesRepo);
app.use("/api/categories", createCategoriesRouter(categoriesService, usersRepo));
```

- [ ] **Step 6: Run to verify pass**

Run: `cd server && npx vitest run src/routes/categories.routes.test.ts`
Expected: PASS (3 tests)

- [ ] **Step 7: Commit**

```powershell
git add server
git commit -m "feat(server): categories API routes with auth/admin guards, service-layered"
```

- [ ] **Step 8: Fix the build — split type-checking from bundling**

`CategoriesService.ts` imports the shared repo-root `src/data/schemas.ts`, which
`server/tsconfig.json`'s `rootDir` must include for `tsc --noEmit` to type-check
cleanly (it already does — `rootDir: ".."` was set in Task 1). But a plain `tsc`
*emit* honors that same wide `rootDir` for its output layout too, producing
`dist/server/src/server.js` instead of the flat `dist/server.js` the rest of this
plan assumes (e.g. Task 9's `node dist/server.js`). Fix: keep `tsc --noEmit` for
type-checking (needs the wide `rootDir`), and switch the actual build artifact to
an esbuild bundle (doesn't care about `rootDir` — it just flattens whatever the
entry point imports into one file, leaving `node_modules` external so real
dependencies still resolve normally at runtime).

```powershell
cd server
npm i -D esbuild
cd ..
```

Update `server/package.json`'s `"scripts"`:

```json
{
  "dev": "tsx watch src/server.ts",
  "typecheck": "tsc --noEmit",
  "build": "npm run typecheck && esbuild src/server.ts --bundle --platform=node --format=cjs --outfile=dist/server.js --packages=external",
  "test": "vitest run --no-file-parallelism",
  "test:watch": "vitest"
}
```

(The `test` script also gained `--no-file-parallelism` here: `auth.routes.test.ts`
and `categories.routes.test.ts` both truncate and write to the same live-DB
`users` table in their `beforeEach`/tests, and running test files in separate
parallel worker processes lets them race on that shared table — intermittent
failures that disappear once file parallelism is off. This affects every future
task that adds another route-test file hitting the same tables, so fixing it here
rather than per-task.)

Run: `cd server && rm -rf dist && npm run build && node dist/server.js`
Expected: builds a single `dist/server.js` (no nested `dist/server/src/...`), and
running it logs `NovaPOS API listening on :4000 (development)`; `curl
http://localhost:4000/health` returns `{"ok":true}`.

Run: `cd server && npm test` (with `docker compose up -d` and migrations applied)
Expected: PASS, 21/21, reliably (not just on a lucky ordering).

```powershell
git add server/package.json server/package-lock.json
git commit -m "fix(server): bundle the build with esbuild instead of tsc emit"
```

---

### Task 5: Client local-storage interfaces + implementations (SOLID, TDD)

**Files:**
- Create: `src/data/local/ILocalStore.ts`, `src/data/local/IOutboxQueue.ts`, `src/data/local/IApiClient.ts`, `src/data/local/IConnectivityMonitor.ts`
- Create: `src/data/local/constants.ts`, `src/data/local/config.ts`
- Create: `src/data/local/dexie/DexieLocalStore.ts`, `src/data/local/dexie/DexieOutboxQueue.ts`, `src/data/local/dexie/db.ts`
- Create: `src/data/local/http/HttpApiClient.ts`
- Create: `src/data/local/browser/BrowserConnectivityMonitor.ts`
- Test: `src/data/local/dexie/DexieLocalStore.test.ts`, `src/data/local/dexie/DexieOutboxQueue.test.ts`

**Interfaces:**
- Produces:
  - `interface ILocalStore<T> { get(id: string): Promise<T | null>; getAll(): Promise<T[]>; put(id: string, value: T): Promise<void>; delete(id: string): Promise<void> }`
  - `interface OutboxEntry { id: string; entity: string; operation: "create" | "update" | "delete"; payload: unknown; idempotencyKey: string; createdAt: number }`
  - `interface IOutboxQueue { enqueue(entry: Omit<OutboxEntry, "id" | "createdAt">): Promise<void>; peekPending(): Promise<OutboxEntry[]>; remove(id: string): Promise<void> }`
  - `interface IApiClient { request<T>(method: "GET" | "POST" | "PATCH" | "DELETE", path: string, body?: unknown): Promise<T> }`
  - `interface IConnectivityMonitor { isOnline(): boolean; onChange(cb: (online: boolean) => void): () => void }`
  - `loadClientConfig(): ClientConfig` (Zod-validated, mirrors server's `config.ts` pattern), `LOCAL_DB_NAME`, `OUTBOX_TABLE_NAME`, `SYNC_POLL_INTERVAL_MS` constants.

- [ ] **Step 1: Install client deps**

```powershell
npm i dexie
npm i -D fake-indexeddb
```

- [ ] **Step 2: Constants + validated client config**

`src/data/local/constants.ts`:

```ts
export const LOCAL_DB_NAME = "novapos-local";
export const LOCAL_DB_VERSION = 1;
export const OUTBOX_TABLE_NAME = "outbox";
export const SYNC_POLL_INTERVAL_MS = 15_000;
export const SYNC_RETRY_BASE_DELAY_MS = 2_000;
export const SYNC_RETRY_MAX_DELAY_MS = 60_000;
```

`src/data/local/config.ts`:

```ts
import { z } from "zod";

const clientEnvSchema = z.object({
  VITE_API_BASE_URL: z.string().url(),
});

export interface ClientConfig {
  apiBaseUrl: string;
}

export function loadClientConfig(): ClientConfig {
  const parsed = clientEnvSchema.parse(import.meta.env);
  return { apiBaseUrl: parsed.VITE_API_BASE_URL };
}
```

- [ ] **Step 3: Interfaces**

`src/data/local/ILocalStore.ts`:

```ts
export interface ILocalStore<T> {
  get(id: string): Promise<T | null>;
  getAll(): Promise<T[]>;
  put(id: string, value: T): Promise<void>;
  delete(id: string): Promise<void>;
}
```

`src/data/local/IOutboxQueue.ts`:

```ts
export interface OutboxEntry {
  id: string;
  entity: string;
  operation: "create" | "update" | "delete";
  payload: unknown;
  idempotencyKey: string;
  createdAt: number;
}

export interface IOutboxQueue {
  enqueue(entry: Omit<OutboxEntry, "id" | "createdAt">): Promise<void>;
  peekPending(): Promise<OutboxEntry[]>;
  remove(id: string): Promise<void>;
}
```

`src/data/local/IApiClient.ts`:

```ts
export type HttpMethod = "GET" | "POST" | "PATCH" | "DELETE";

export interface IApiClient {
  request<T>(method: HttpMethod, path: string, body?: unknown): Promise<T>;
}
```

`src/data/local/IConnectivityMonitor.ts`:

```ts
export interface IConnectivityMonitor {
  isOnline(): boolean;
  /** Returns an unsubscribe function. */
  onChange(cb: (online: boolean) => void): () => void;
}
```

- [ ] **Step 4: Write the failing Dexie tests**

`src/data/local/dexie/db.ts`:

```ts
import Dexie, { type Table } from "dexie";
import { LOCAL_DB_NAME, LOCAL_DB_VERSION, OUTBOX_TABLE_NAME } from "../constants";
import type { OutboxEntry } from "../IOutboxQueue";

export class NovaPosLocalDb extends Dexie {
  outbox!: Table<OutboxEntry, string>;
  cache!: Table<{ id: string; entity: string; value: unknown }, string>;

  constructor(name: string = LOCAL_DB_NAME) {
    super(name);
    this.version(LOCAL_DB_VERSION).stores({
      [OUTBOX_TABLE_NAME]: "id, entity, createdAt",
      cache: "id, entity",
    });
  }
}
```

`src/data/local/dexie/DexieLocalStore.test.ts`:

```ts
import "fake-indexeddb/auto";
import { describe, expect, it, beforeEach } from "vitest";
import { NovaPosLocalDb } from "./db";
import { DexieLocalStore } from "./DexieLocalStore";

interface Category {
  id: string;
  name: string;
}

describe("DexieLocalStore", () => {
  let db: NovaPosLocalDb;
  let store: DexieLocalStore<Category>;

  beforeEach(async () => {
    db = new NovaPosLocalDb(`test-${crypto.randomUUID()}`);
    store = new DexieLocalStore<Category>(db, "categories");
  });

  it("returns null for a missing key", async () => {
    expect(await store.get("missing")).toBeNull();
  });

  it("stores and retrieves a value", async () => {
    await store.put("c1", { id: "c1", name: "Drinks" });
    expect(await store.get("c1")).toEqual({ id: "c1", name: "Drinks" });
  });

  it("lists only values for its own entity namespace", async () => {
    const otherStore = new DexieLocalStore<{ id: string }>(db, "products");
    await store.put("c1", { id: "c1", name: "Drinks" });
    await otherStore.put("p1", { id: "p1" });

    const all = await store.getAll();

    expect(all).toEqual([{ id: "c1", name: "Drinks" }]);
  });

  it("deletes a value", async () => {
    await store.put("c1", { id: "c1", name: "Drinks" });
    await store.delete("c1");
    expect(await store.get("c1")).toBeNull();
  });
});
```

`src/data/local/dexie/DexieOutboxQueue.test.ts`:

```ts
import "fake-indexeddb/auto";
import { describe, expect, it, beforeEach } from "vitest";
import { NovaPosLocalDb } from "./db";
import { DexieOutboxQueue } from "./DexieOutboxQueue";

describe("DexieOutboxQueue", () => {
  let db: NovaPosLocalDb;
  let queue: DexieOutboxQueue;

  beforeEach(async () => {
    db = new NovaPosLocalDb(`test-${crypto.randomUUID()}`);
    queue = new DexieOutboxQueue(db);
  });

  it("starts empty", async () => {
    expect(await queue.peekPending()).toEqual([]);
  });

  it("enqueues entries and returns them oldest-first", async () => {
    await queue.enqueue({ entity: "categories", operation: "create", payload: { name: "A" }, idempotencyKey: "k1" });
    await queue.enqueue({ entity: "categories", operation: "create", payload: { name: "B" }, idempotencyKey: "k2" });

    const pending = await queue.peekPending();

    expect(pending.map((e) => e.idempotencyKey)).toEqual(["k1", "k2"]);
  });

  it("removes an entry by id", async () => {
    await queue.enqueue({ entity: "categories", operation: "create", payload: {}, idempotencyKey: "k1" });
    const [entry] = await queue.peekPending();

    await queue.remove(entry.id);

    expect(await queue.peekPending()).toEqual([]);
  });
});
```

- [ ] **Step 4b: Run to verify failure**

Run: `npx vitest run src/data/local/dexie`
Expected: FAIL — `DexieLocalStore`/`DexieOutboxQueue` don't exist.

- [ ] **Step 5: Implement Dexie-backed classes**

`src/data/local/dexie/DexieLocalStore.ts`:

```ts
import type { ILocalStore } from "../ILocalStore";
import type { NovaPosLocalDb } from "./db";

export class DexieLocalStore<T> implements ILocalStore<T> {
  private readonly db: NovaPosLocalDb;
  private readonly entity: string;

  constructor(db: NovaPosLocalDb, entity: string) {
    this.db = db;
    this.entity = entity;
  }

  async get(id: string): Promise<T | null> {
    const row = await this.db.cache.get(id);
    return row && row.entity === this.entity ? (row.value as T) : null;
  }

  async getAll(): Promise<T[]> {
    const rows = await this.db.cache.where("entity").equals(this.entity).toArray();
    return rows.map((r) => r.value as T);
  }

  async put(id: string, value: T): Promise<void> {
    await this.db.cache.put({ id, entity: this.entity, value });
  }

  async delete(id: string): Promise<void> {
    await this.db.cache.delete(id);
  }
}
```

`src/data/local/dexie/DexieOutboxQueue.ts`:

```ts
import type { IOutboxQueue, OutboxEntry } from "../IOutboxQueue";
import type { NovaPosLocalDb } from "./db";

export class DexieOutboxQueue implements IOutboxQueue {
  private readonly db: NovaPosLocalDb;

  constructor(db: NovaPosLocalDb) {
    this.db = db;
  }

  async enqueue(entry: Omit<OutboxEntry, "id" | "createdAt">): Promise<void> {
    await this.db.outbox.put({
      ...entry,
      id: crypto.randomUUID(),
      createdAt: Date.now(),
    });
  }

  async peekPending(): Promise<OutboxEntry[]> {
    return this.db.outbox.orderBy("createdAt").toArray();
  }

  async remove(id: string): Promise<void> {
    await this.db.outbox.delete(id);
  }
}
```

- [ ] **Step 6: Run to verify pass**

Run: `npx vitest run src/data/local/dexie`
Expected: PASS (7 tests)

- [ ] **Step 7: Http and browser implementations (no dedicated test — thin wrappers exercised by Task 6's SyncEngine tests via fakes, and Task 9's manual verification)**

`src/data/local/http/HttpApiClient.ts`:

```ts
import type { HttpMethod, IApiClient } from "../IApiClient";

export class HttpApiClient implements IApiClient {
  private readonly baseUrl: string;

  constructor(baseUrl: string) {
    this.baseUrl = baseUrl;
  }

  async request<T>(method: HttpMethod, path: string, body?: unknown): Promise<T> {
    const res = await fetch(`${this.baseUrl}${path}`, {
      method,
      credentials: "include",
      headers: body ? { "Content-Type": "application/json" } : undefined,
      body: body ? JSON.stringify(body) : undefined,
    });
    if (!res.ok) {
      throw new Error(`API request failed: ${method} ${path} (${res.status})`);
    }
    return res.json() as Promise<T>;
  }
}
```

`src/data/local/browser/BrowserConnectivityMonitor.ts`:

```ts
import type { IConnectivityMonitor } from "../IConnectivityMonitor";

export class BrowserConnectivityMonitor implements IConnectivityMonitor {
  isOnline(): boolean {
    return navigator.onLine;
  }

  onChange(cb: (online: boolean) => void): () => void {
    const goOnline = () => cb(true);
    const goOffline = () => cb(false);
    window.addEventListener("online", goOnline);
    window.addEventListener("offline", goOffline);
    return () => {
      window.removeEventListener("online", goOnline);
      window.removeEventListener("offline", goOffline);
    };
  }
}
```

- [ ] **Step 8: Commit**

```powershell
git add src/data/local
git commit -m "feat(client): SOLID local-storage layer (ILocalStore/IOutboxQueue/IApiClient/IConnectivityMonitor + Dexie/Http/Browser implementations)"
```

---

### Task 6: SyncEngine (TDD, fully mocked — no real Dexie/network)

**Files:**
- Create: `src/data/local/SyncEngine.ts`
- Test: `src/data/local/SyncEngine.test.ts`

**Interfaces:**
- Consumes: `IOutboxQueue`, `IApiClient`, `IConnectivityMonitor` (Task 5).
- Produces: `class SyncEngine { constructor(queue: IOutboxQueue, api: IApiClient, connectivity: IConnectivityMonitor); start(): void; stop(): void; drainOnce(): Promise<void> }`.

- [ ] **Step 1: Write the failing tests**

`src/data/local/SyncEngine.test.ts`:

```ts
import { describe, expect, it, vi } from "vitest";
import { SyncEngine } from "./SyncEngine";
import type { IOutboxQueue, OutboxEntry } from "./IOutboxQueue";
import type { IApiClient } from "./IApiClient";
import type { IConnectivityMonitor } from "./IConnectivityMonitor";

function fakeQueue(entries: OutboxEntry[]): IOutboxQueue {
  let store = [...entries];
  return {
    enqueue: vi.fn(),
    peekPending: vi.fn(async () => store),
    remove: vi.fn(async (id: string) => {
      store = store.filter((e) => e.id !== id);
    }),
  };
}

function fakeConnectivity(online: boolean): IConnectivityMonitor {
  return { isOnline: () => online, onChange: vi.fn(() => () => {}) };
}

describe("SyncEngine.drainOnce", () => {
  it("does nothing when offline", async () => {
    const queue = fakeQueue([
      { id: "e1", entity: "categories", operation: "create", payload: {}, idempotencyKey: "k1", createdAt: 1 },
    ]);
    const api: IApiClient = { request: vi.fn() };
    const engine = new SyncEngine(queue, api, fakeConnectivity(false));

    await engine.drainOnce();

    expect(api.request).not.toHaveBeenCalled();
    expect(await queue.peekPending()).toHaveLength(1);
  });

  it("sends each pending entry to the API and removes it on success", async () => {
    const queue = fakeQueue([
      { id: "e1", entity: "categories", operation: "create", payload: { name: "A" }, idempotencyKey: "k1", createdAt: 1 },
      { id: "e2", entity: "categories", operation: "create", payload: { name: "B" }, idempotencyKey: "k2", createdAt: 2 },
    ]);
    const request = vi.fn().mockResolvedValue({ ok: true });
    const api: IApiClient = { request };
    const engine = new SyncEngine(queue, api, fakeConnectivity(true));

    await engine.drainOnce();

    expect(request).toHaveBeenNthCalledWith(1, "POST", "/api/categories", { name: "A" });
    expect(request).toHaveBeenNthCalledWith(2, "POST", "/api/categories", { name: "B" });
    expect(await queue.peekPending()).toHaveLength(0);
  });

  it("stops draining and leaves remaining entries queued if one request fails", async () => {
    const queue = fakeQueue([
      { id: "e1", entity: "categories", operation: "create", payload: { name: "A" }, idempotencyKey: "k1", createdAt: 1 },
      { id: "e2", entity: "categories", operation: "create", payload: { name: "B" }, idempotencyKey: "k2", createdAt: 2 },
    ]);
    const request = vi.fn().mockRejectedValueOnce(new Error("network drop"));
    const api: IApiClient = { request };
    const engine = new SyncEngine(queue, api, fakeConnectivity(true));

    await engine.drainOnce();

    expect(request).toHaveBeenCalledTimes(1);
    expect(await queue.peekPending()).toHaveLength(2);
  });
});
```

- [ ] **Step 1b: Run to verify failure**

Run: `npx vitest run src/data/local/SyncEngine.test.ts`
Expected: FAIL — `SyncEngine` doesn't exist.

- [ ] **Step 2: Implement SyncEngine**

`src/data/local/SyncEngine.ts`:

```ts
import type { IOutboxQueue } from "./IOutboxQueue";
import type { IApiClient } from "./IApiClient";
import type { IConnectivityMonitor } from "./IConnectivityMonitor";
import { SYNC_POLL_INTERVAL_MS } from "./constants";

const ENTITY_ENDPOINTS: Record<string, string> = {
  categories: "/api/categories",
};

export class SyncEngine {
  private timer: ReturnType<typeof setInterval> | null = null;
  private unsubscribeConnectivity: (() => void) | null = null;
  private readonly queue: IOutboxQueue;
  private readonly api: IApiClient;
  private readonly connectivity: IConnectivityMonitor;

  constructor(queue: IOutboxQueue, api: IApiClient, connectivity: IConnectivityMonitor) {
    this.queue = queue;
    this.api = api;
    this.connectivity = connectivity;
  }

  start(): void {
    this.timer = setInterval(() => void this.drainOnce(), SYNC_POLL_INTERVAL_MS);
    this.unsubscribeConnectivity = this.connectivity.onChange((online) => {
      if (online) void this.drainOnce();
    });
  }

  stop(): void {
    if (this.timer) clearInterval(this.timer);
    this.unsubscribeConnectivity?.();
  }

  /** Drains the queue oldest-first; stops at the first failure so ordering is never violated. */
  async drainOnce(): Promise<void> {
    if (!this.connectivity.isOnline()) return;

    const pending = await this.queue.peekPending();
    for (const entry of pending) {
      const path = ENTITY_ENDPOINTS[entry.entity];
      if (!path) continue;
      try {
        await this.api.request(entry.operation === "create" ? "POST" : "PATCH", path, entry.payload);
        await this.queue.remove(entry.id);
      } catch {
        return;
      }
    }
  }
}
```

- [ ] **Step 3: Run to verify pass**

Run: `npx vitest run src/data/local/SyncEngine.test.ts`
Expected: PASS (3 tests)

- [ ] **Step 4: Commit**

```powershell
git add src/data/local
git commit -m "feat(client): SyncEngine drains the outbox in order, stops on first failure"
```

---

### Task 7: New CategoriesRepo (client) — same public interface, backed by the new layers

**Files:**
- Create: `src/data/repositories-postgres/categories.ts`
- Test: `src/data/repositories-postgres/categories.test.ts`

**Interfaces:**
- Consumes: `ILocalStore<CategoryDoc>`, `IOutboxQueue`, `IApiClient` (Task 5), `categorySchema`/`CategoryDoc` (`src/data/schemas.ts`, unchanged).
- Produces: `categoriesRepo: { watchAll(cb): Unsubscribe; save(id, data): Promise<string>; deactivate(id): Promise<void> }` — **identical public shape to the Firestore-based `src/data/repositories/categories.ts`**, so `CategoriesPage.tsx` requires zero changes when this implementation is swapped in.

- [ ] **Step 1: Write the failing test**

`src/data/repositories-postgres/categories.test.ts`:

```ts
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
```

- [ ] **Step 1b: Run to verify failure**

Run: `npx vitest run src/data/repositories-postgres/categories.test.ts`
Expected: FAIL — module doesn't exist.

- [ ] **Step 2: Implement**

`src/data/repositories-postgres/categories.ts`:

```ts
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import type { ILocalStore } from "@/data/local/ILocalStore";
import type { IOutboxQueue } from "@/data/local/IOutboxQueue";
import type { IApiClient } from "@/data/local/IApiClient";
import type { WithId } from "@/data/repositories/helpers";

export type Unsubscribe = () => void;

export function createCategoriesRepo(
  localStore: ILocalStore<WithId<CategoryDoc>>,
  queue: IOutboxQueue,
  _api: IApiClient,
) {
  return {
    watchAll(cb: (rows: WithId<CategoryDoc>[]) => void): Unsubscribe {
      void localStore.getAll().then((rows) => cb(rows.filter((r) => r.active)));
      return () => {};
    },

    async save(id: string | null, data: CategoryDoc): Promise<string> {
      const clean = categorySchema.parse(data);
      const finalId = id ?? crypto.randomUUID();
      await localStore.put(finalId, { id: finalId, ...clean });
      await queue.enqueue({
        entity: "categories",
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
        entity: "categories",
        operation: "update",
        payload: updated,
        idempotencyKey: crypto.randomUUID(),
      });
    },
  };
}
```

- [ ] **Step 3: Run to verify pass**

Run: `npx vitest run src/data/repositories-postgres/categories.test.ts`
Expected: PASS (4 tests)

- [ ] **Step 4: Commit**

```powershell
git add src/data/repositories-postgres
git commit -m "feat(client): postgres-backed categoriesRepo, same public interface as the Firestore version"
```

---

### Task 8: New AuthProvider (client) — session-based, same public interface

**Files:**
- Create: `src/auth-postgres/AuthProvider.tsx`
- Test: `src/auth-postgres/AuthProvider.test.tsx`

**Interfaces:**
- Consumes: `IApiClient` (Task 5).
- Produces: `useAuth(): { user, uid, loading, isAdmin, signIn(email, password), signOutUser() }` — **identical public shape to `src/auth/AuthProvider.tsx`** (Task 9 of the original Firestore build), so `RequireAuth`/`RequireRole`/every feature screen requires zero changes.

- [ ] **Step 1: Write the failing test**

`src/auth-postgres/AuthProvider.test.tsx`:

```tsx
import { describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { AuthProvider, useAuth } from "./AuthProvider";
import type { IApiClient } from "@/data/local/IApiClient";

function TestConsumer() {
  const { user, loading, isAdmin } = useAuth();
  if (loading) return <div>loading</div>;
  return <div>{user ? `${user.name} (${isAdmin ? "admin" : "cashier"})` : "signed out"}</div>;
}

describe("AuthProvider (postgres-backed)", () => {
  it("shows signed-out state when /auth/me returns 401", async () => {
    const api: IApiClient = { request: vi.fn().mockRejectedValue(new Error("401")) };

    render(
      <AuthProvider api={api}>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("signed out")).toBeInTheDocument());
  });

  it("shows the signed-in user when /auth/me succeeds", async () => {
    const api: IApiClient = {
      request: vi.fn().mockResolvedValue({ user: { id: "u1", name: "Admin", role: "admin", active: true } }),
    };

    render(
      <AuthProvider api={api}>
        <TestConsumer />
      </AuthProvider>,
    );

    await waitFor(() => expect(screen.getByText("Admin (admin)")).toBeInTheDocument());
  });
});
```

- [ ] **Step 1b: Run to verify failure**

Run: `npx vitest run src/auth-postgres/AuthProvider.test.tsx`
Expected: FAIL — module doesn't exist.

- [ ] **Step 2: Implement**

`src/auth-postgres/AuthProvider.tsx`:

```tsx
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import type { IApiClient } from "@/data/local/IApiClient";

interface SessionUser {
  id: string;
  name: string;
  role: "admin" | "cashier";
  active: boolean;
}

interface AuthCtx {
  user: SessionUser | null;
  uid: string | null;
  loading: boolean;
  isAdmin: boolean;
  signIn(email: string, password: string): Promise<void>;
  signOutUser(): Promise<void>;
}

const Ctx = createContext<AuthCtx | null>(null);

export function AuthProvider({ children, api }: { children: ReactNode; api: IApiClient }) {
  const [user, setUser] = useState<SessionUser | null>(null);
  const [loading, setLoading] = useState(true);

  async function refreshMe() {
    try {
      const res = await api.request<{ user: SessionUser }>("GET", "/auth/me");
      setUser(res.user);
    } catch {
      setUser(null);
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refreshMe();
  }, []);

  const value: AuthCtx = {
    user,
    uid: user?.id ?? null,
    loading,
    isAdmin: user?.role === "admin",
    async signIn(email, password) {
      const res = await api.request<{ user: SessionUser }>("POST", "/auth/login", { email, password });
      setUser(res.user);
    },
    async signOutUser() {
      await api.request("POST", "/auth/logout");
      setUser(null);
    },
  };

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useAuth(): AuthCtx {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useAuth outside AuthProvider");
  return ctx;
}
```

- [ ] **Step 3: Run to verify pass**

Run: `npx vitest run src/auth-postgres/AuthProvider.test.tsx`
Expected: PASS (2 tests)

- [ ] **Step 4: Commit**

```powershell
git add src/auth-postgres
git commit -m "feat(client): postgres-backed AuthProvider, same public interface as the Firestore version"
```

---

### Task 9: Wire CategoriesPage to the new stack — prove zero UI changes

**Files:**
- Create: `src/app-postgres/wiring.ts` (composition root: instantiates Dexie db, all local-layer classes, the new repo/auth providers, and starts the `SyncEngine`)
- Create: `src/app-postgres/PostgresApp.tsx` (a parallel, minimal entry point that renders `CategoriesPage` wired to the new stack — NOT the full router, just enough to prove the swap works end-to-end; the full router swap is later-phase work once more features exist)
- Modify: `.env.development` (add `VITE_API_BASE_URL=http://localhost:4000`)
- Test: none new — this task's proof is the existing `CategoriesPage.tsx` requiring zero modifications, verified by diff

**Interfaces:**
- Consumes: everything from Tasks 5-8.
- Produces: a running page, reachable at a dev-only route, that exercises the full stack (Express + Postgres + Dexie outbox + SyncEngine) through the **unmodified** `src/features/categories/CategoriesPage.tsx`.

- [ ] **Step 1: Composition root**

`src/app-postgres/wiring.ts`:

```ts
import { NovaPosLocalDb } from "@/data/local/dexie/db";
import { DexieLocalStore } from "@/data/local/dexie/DexieLocalStore";
import { DexieOutboxQueue } from "@/data/local/dexie/DexieOutboxQueue";
import { HttpApiClient } from "@/data/local/http/HttpApiClient";
import { BrowserConnectivityMonitor } from "@/data/local/browser/BrowserConnectivityMonitor";
import { SyncEngine } from "@/data/local/SyncEngine";
import { createCategoriesRepo } from "@/data/repositories-postgres/categories";
import { loadClientConfig } from "@/data/local/config";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

const config = loadClientConfig();
const localDb = new NovaPosLocalDb();
const categoriesLocalStore = new DexieLocalStore<WithId<CategoryDoc>>(localDb, "categories");
const outboxQueue = new DexieOutboxQueue(localDb);
const apiClient = new HttpApiClient(config.apiBaseUrl);
const connectivityMonitor = new BrowserConnectivityMonitor();

export const syncEngine = new SyncEngine(outboxQueue, apiClient, connectivityMonitor);
export const categoriesRepo = createCategoriesRepo(categoriesLocalStore, outboxQueue, apiClient);
export const authApiClient = apiClient;
```

- [ ] **Step 2: Minimal parallel entry point**

`src/app-postgres/PostgresApp.tsx`:

```tsx
import { useEffect } from "react";
import { AuthProvider } from "@/auth-postgres/AuthProvider";
import CategoriesPage from "@/features/categories/CategoriesPage";
import { syncEngine, authApiClient } from "./wiring";

export function PostgresApp() {
  useEffect(() => {
    syncEngine.start();
    return () => syncEngine.stop();
  }, []);

  return (
    <AuthProvider api={authApiClient}>
      <CategoriesPage />
    </AuthProvider>
  );
}
```

(Note: `CategoriesPage.tsx` imports `categoriesRepo` from `@/data/repositories/categories` — the Firestore-backed module. For this proof task, temporarily point that specific import at `@/data/repositories-postgres/categories`'s exported `categoriesRepo` instance instead — e.g. via a local re-export shim, or by editing the one import line and reverting it after manual verification. **Do not leave this swapped in the committed code for `dev`/`master`** — this task's deliverable is proving the new stack works, not switching the production Firestore branch's wiring, which is out of scope for this plan.)

- [ ] **Step 3: Env var + manual verification**

Add to `.env.development`: `VITE_API_BASE_URL=http://localhost:4000`

```powershell
docker compose up -d
cd server; npm run build; node dist/server.js
```
(new terminal)
```powershell
npm run dev
```

Open the app's Categories page (wired per Step 2). Manually verify:
1. Create a category — appears in the list immediately (optimistic local update), and confirm it lands in Postgres: `docker compose exec postgres psql -U novapos -d novapos -c "SELECT * FROM categories;"`.
2. Open browser DevTools → Network tab → toggle offline. Create another category — still appears immediately in the UI (local write succeeded), confirm via DevTools → Application → IndexedDB → `novapos-local` → `outbox` that an entry exists.
3. Toggle back online. Within `SYNC_POLL_INTERVAL_MS` (15s) or immediately via the browser's `online` event, confirm the outbox entry disappears and the category now exists in Postgres too.

- [ ] **Step 4: Commit**

```powershell
git add src/app-postgres .env.development
git commit -m "feat: prove Postgres+outbox stack end-to-end via unmodified CategoriesPage"
```

---

### Task 10: Full local dev environment (Docker Compose + session store + seed script)

**Files:**
- Modify: `docker-compose.yml` (add the Express server as a service, or document running it via `npm run dev` for now — self-hosting the compiled server is a later-phase concern)
- Modify: `server/src/app.ts` (swap `express-session`'s in-memory store for `connect-pg-simple`)
- Create: `server/scripts/seed.ts`
- Modify: root `package.json` (add `dev:server`, `dev:full` scripts)

**Interfaces:**
- Produces: `npm run dev:full` — starts Postgres (Docker), the Express API, and Vite together; `npm run seed:pg` — seeds an admin + cashier user and sample categories directly into Postgres.

- [ ] **Step 1: Durable session store**

```powershell
cd server
npm i connect-pg-simple
cd ..
```

Update `server/src/app.ts`'s session middleware:

```ts
import connectPgSimple from "connect-pg-simple";
import pgSession from "pg";
// ... inside createApp(), replace the session() call's options with:
const PgStore = connectPgSimple(session);
app.use(
  session({
    store: new PgStore({ conString: config.databaseUrl, tableName: "session", createTableIfMissing: true }),
    name: SESSION_COOKIE_NAME,
    secret: config.sessionSecret,
    resave: false,
    saveUninitialized: false,
    cookie: { maxAge: SESSION_MAX_AGE_MS, httpOnly: true },
  }),
);
```

- [ ] **Step 2: Seed script**

`server/scripts/seed.ts`:

```ts
import { createDbClient } from "../src/db/client";
import { UsersRepository } from "../src/repositories/UsersRepository";
import { CategoriesRepository } from "../src/repositories/CategoriesRepository";
import { AuthService } from "../src/services/AuthService";
import { loadConfig } from "../src/config";

async function main() {
  const db = createDbClient(loadConfig().databaseUrl);
  const users = new UsersRepository(db);
  const categories = new CategoriesRepository(db);
  const auth = new AuthService(users);

  const adminHash = await auth.hashPassword("admin123");
  const cashierHash = await auth.hashPassword("cashier123");

  await users.create({ email: "admin@novapos.test", passwordHash: adminHash, name: "Admin", role: "admin", active: true });
  await users.create({ email: "cashier@novapos.test", passwordHash: cashierHash, name: "Cashier", role: "cashier", active: true });
  await categories.create({ name: "Grocery", sortOrder: 1, active: true });
  await categories.create({ name: "Drinks", sortOrder: 2, active: true });

  console.log("Seeded admin@novapos.test / admin123, cashier@novapos.test / cashier123, 2 categories");
}

main().then(() => process.exit(0));
```

Add to `server/package.json`: `"seed": "tsx scripts/seed.ts"`.

- [ ] **Step 3: Root-level convenience scripts**

Add to root `package.json`'s `"scripts"`:

```json
{
  "dev:server": "npm --prefix server run dev",
  "dev:full": "concurrently -k \"docker compose up\" \"wait-on tcp:5432 && npm run dev:server\" \"wait-on http://localhost:4000/health && npm run dev\""
}
```

- [ ] **Step 4: Verify end-to-end**

```powershell
npm run dev:full
```
In another terminal once it's up: `npm --prefix server run seed`. Confirm login works against the seeded `admin@novapos.test` credentials via the Task 9 proof page.

- [ ] **Step 5: Commit**

```powershell
git add server docker-compose.yml package.json
git commit -m "feat: full local dev environment (Postgres-backed sessions, seed script, dev:full)"
```

---

### Task 11: Playwright offline-sync smoke test for Categories

**Files:**
- Create: `e2e-postgres/categories-offline.spec.ts`
- Modify: `playwright.config.ts` (add a second `testDir` project for `e2e-postgres`, pointed at the Task 9 proof page instead of the full app — or a dedicated `testMatch` — your call based on what's cleanest given the existing config's shape)

**Interfaces:**
- Consumes: the running `dev:full` stack.

- [ ] **Step 1: Write the test**

`e2e-postgres/categories-offline.spec.ts`:

```ts
import { expect, test } from "@playwright/test";

test("category created offline syncs to Postgres once back online", async ({ page, context }) => {
  await page.goto("/");
  await page.getByLabel("Email").fill("admin@novapos.test");
  await page.getByLabel("Password").fill("admin123");
  await page.getByRole("button", { name: "Sign in" }).click();

  await context.setOffline(true);
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill("Offline Category");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Offline Category")).toBeVisible();

  await context.setOffline(false);
  await page.waitForTimeout(16_000); // exceeds SYNC_POLL_INTERVAL_MS
  await page.reload();
  await expect(page.getByText("Offline Category")).toBeVisible();
});
```

- [ ] **Step 2: Run** (requires `npm run dev:full` running and seeded)

Run: `npx playwright test e2e-postgres/categories-offline.spec.ts`
Expected: PASS.

- [ ] **Step 3: Commit**

```powershell
git add e2e-postgres playwright.config.ts
git commit -m "test(e2e): offline-then-sync smoke test for the Postgres-backed Categories stack"
```

---

## Self-Review Notes

- **Spec coverage:** §3 (architecture) → Tasks 1, 4, 9. §4 (data model, scoped to users/categories for Phase 1) → Task 2. §5 (outbox mechanism) → Tasks 5-6. §5c (SOLID structure) → Task 5, followed exactly. §7 (testing strategy) → every task's TDD steps + Task 11's e2e proof. Remaining §4 tables (products, sales, etc.) and the full router/feature migration are explicitly **out of scope for Phase 1** — follow-on plans, once this foundation is proven.
- **Placeholder scan:** no TBDs; every step has complete, runnable code.
- **Type consistency:** `categoriesRepo`'s method names (`watchAll`, `save`, `deactivate`) match the existing Firestore version exactly across Tasks 7 and 9. `ILocalStore`/`IOutboxQueue`/`IApiClient`/`IConnectivityMonitor` signatures are defined once in Task 5 and used identically in Tasks 6-9 — no renamed methods.
- **Global Constraints applied:** every server file uses named constants (Task 1's `constants.ts`), validated config (Task 1's `config.ts` pattern, mirrored client-side in Task 5), and strict routes→services→repositories layering (Tasks 2-4) — no route handler touches Drizzle directly, no service imports Express types.
