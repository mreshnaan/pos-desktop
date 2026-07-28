/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "node:path";

export default defineConfig({
  plugins: [react()],
  resolve: { alias: { "@": path.resolve(__dirname, "src") } },
  base: "./", // relative paths so the same build works in Tauri
  // "mpa" so /tauri.html is served as its own document — Vite's default
  // "spa" fallback would otherwise serve index.html (the old full app) for
  // any unmatched HTML request, which is what happened on the first attempt.
  appType: "mpa",
  test: {
    environment: "jsdom",
    setupFiles: ["./vitest.setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    passWithNoTests: true,
  },
});
