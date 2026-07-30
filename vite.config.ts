/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "node:path";

// The Tauri desktop app renders the real, unmodified
// `src/features/categories/CategoriesPage.tsx` (see src/app-tauri/TauriApp.tsx),
// which imports `categoriesRepo` from "@/data/repositories/categories" — the
// Firestore-backed version, since that import path is hardcoded in the
// feature file and the whole point of this architecture is "zero changes to
// feature code" (see Task 8/10 of .superpowers/sdd/tauri-phase1). To make
// that same import resolve to the Tauri/SQLite-backed repo
// (src/data/repositories-tauri/categories.ts) instead, only for the Tauri
// build/dev-server (never for the regular Firebase web app), the
// `dev:tauri`/`build:tauri` npm scripts set NOVAPOS_TARGET=tauri before
// invoking vite; tauri.conf.json's beforeDevCommand/beforeBuildCommand call
// those scripts instead of the plain `dev`/`build` ones. This alias entry
// must come before the generic "@" entry so it's matched first.
const isTauriTarget = process.env.NOVAPOS_TARGET === "tauri";

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: [
      ...(isTauriTarget
        ? [
            {
              find: "@/data/repositories/categories",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/categories.ts"),
            },
          ]
        : []),
      { find: "@", replacement: path.resolve(__dirname, "src") },
    ],
  },
  // This machine also runs unrelated projects' own Vite dev servers on the
  // default 5173 (and 5174) ports; without a fixed, distinct port + strictPort
  // here, `tauri dev`'s hardcoded devUrl (tauri.conf.json) could silently end
  // up pointed at one of those other servers instead of this one.
  // "mpa" so /tauri.html is served as its own document — Vite's default
  // "spa" fallback would otherwise serve index.html (the old full app) for
  // any unmatched HTML request, which is what happened on the first attempt.
  // This must stay gated the same as `server` above: it only applies to the
  // Tauri target. Applied ungated, it breaks the plain web app's dev server/
  // `vite preview`, since "mpa" mode has no SPA fallback for client-side
  // routes like `/categories` or `/login` — those 404 instead of resolving
  // through index.html.
  ...(isTauriTarget ? { server: { port: 5199, strictPort: true }, appType: "mpa" as const } : {}),
  base: "./", // relative paths so the same build works in Tauri
  test: {
    environment: "jsdom",
    setupFiles: ["./vitest.setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    passWithNoTests: true,
  },
});
