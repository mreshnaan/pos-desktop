import type { Config } from "drizzle-kit";
import { loadConfig } from "./src/config";

export default {
  schema: "./src/db/schema.ts",
  out: "./drizzle",
  dialect: "postgresql",
  dbCredentials: { url: loadConfig().databaseUrl },
} satisfies Config;
