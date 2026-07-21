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
