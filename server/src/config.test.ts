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
