import express, { type Express } from "express";
import session from "express-session";
import { createDbClient, db as defaultDb } from "./db/client";
import { UsersRepository } from "./repositories/UsersRepository";
import { AuthService } from "./services/AuthService";
import { createAuthRouter } from "./routes/auth.routes";
import { CategoriesRepository } from "./repositories/CategoriesRepository";
import { CategoriesService } from "./services/CategoriesService";
import { createCategoriesRouter } from "./routes/categories.routes";
import { loadConfig } from "./config";
import { HEALTH_CHECK_PATH, SESSION_COOKIE_NAME, SESSION_MAX_AGE_MS } from "./constants";

export function createApp(dbOverride?: ReturnType<typeof createDbClient>): Express {
  const config = loadConfig();
  const db = dbOverride ?? defaultDb;
  const usersRepo = new UsersRepository(db);
  const authService = new AuthService(usersRepo);
  const categoriesRepo = new CategoriesRepository(db);
  const categoriesService = new CategoriesService(categoriesRepo);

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

  app.get(HEALTH_CHECK_PATH, (_req, res) => res.json({ ok: true }));
  app.use("/auth", createAuthRouter(authService, usersRepo));
  app.use("/api/categories", createCategoriesRouter(categoriesService, usersRepo));

  return app;
}
