/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "node:path";

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: [{ find: "@", replacement: path.resolve(__dirname, "src") }],
  },
  // This machine also runs unrelated projects' own Vite dev servers on the
  // default 5173 (and 5174) ports; without a fixed, distinct port + strictPort
  // here, `tauri dev`'s hardcoded devUrl (tauri.conf.json) could silently end
  // up pointed at one of those other servers instead of this one.
  server: { port: 5199, strictPort: true },
  // "mpa" disables Vite's SPA fallback, which would otherwise serve
  // tauri.html for every unmatched request instead of a real 404.
  appType: "mpa" as const,
  base: "./", // relative paths so the same build works in Tauri
  build: {
    // No index.html exists; tauri.html is this app's only HTML entry.
    rollupOptions: { input: path.resolve(__dirname, "tauri.html") },
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./vitest.setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    passWithNoTests: true,
  },
});
