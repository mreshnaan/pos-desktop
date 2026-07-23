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
