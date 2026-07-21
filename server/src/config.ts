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
