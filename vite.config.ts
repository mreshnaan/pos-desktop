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
  // "mpa" serves /tauri.html as its own document instead of falling back to
  // index.html's SPA routing.
  appType: "mpa" as const,
  base: "./", // relative paths so the same build works in Tauri
  test: {
    environment: "jsdom",
    setupFiles: ["./vitest.setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    passWithNoTests: true,
  },
});
