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
            {
              find: "@/data/repositories/products",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/products.ts"),
            },
            // src/features/customers/* (real, unmodified feature code) import
            // customersRepo/paymentsRepo/ledgerRepo from these three Firestore-
            // backed paths — same "zero changes to feature code" swap as the
            // categories/products aliases above, redirecting to the Tauri/SQLite-
            // backed repos instead.
            {
              find: "@/data/repositories/customers",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/customers.ts"),
            },
            {
              find: "@/data/repositories/payments",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/payments.ts"),
            },
            {
              find: "@/data/repositories/ledger",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/ledger.ts"),
            },
            // src/features/pos/PosPage.tsx and src/features/invoices/InvoicesPage.tsx
            // (real, unmodified feature code) import salesRepo/settingsRepo from
            // these Firestore-backed paths -- same "zero changes to feature code"
            // swap as the aliases above, redirecting to the Tauri/SQLite-backed
            // repos instead. `devices` has no alias entry here: nothing under
            // src/features/ imports "@/data/repositories/devices" directly, it's
            // only ever reached indirectly via AuthProvider, and auth-tauri/
            // AuthProvider.tsx (below) imports the Tauri devices repo directly by
            // its real path, not through an aliased Firestore-shaped specifier.
            {
              find: "@/data/repositories/sales",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/sales.ts"),
            },
            {
              find: "@/data/repositories/settings",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/settings.ts"),
            },
            // src/features/invoices/InvoicesPage.tsx (real, unmodified feature
            // code, wired into the Tauri app by Task 8) renders
            // InvoiceFiltersBar.tsx, which imports `usersRepo` from
            // "@/data/repositories/users" -- the Firestore-backed version --
            // same "zero changes to feature code" swap as the aliases above.
            // Without this alias, that chain (InvoicesPage.tsx ->
            // InvoiceFiltersBar.tsx -> @/data/repositories/users) pulls in
            // src/data/firebase.ts, which calls initializeApp/getAuth/
            // initializeFirestore at MODULE LOAD TIME -- meaning the real
            // Firebase SDK would initialize at Tauri app boot, on every route,
            // not just when a user visits /invoices, exactly what this whole
            // aliasing system (see the @/auth/AuthProvider comment below)
            // exists to prevent.
            {
              find: "@/data/repositories/users",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/users.ts"),
            },
            // src/features/dashboard/DashboardPage.tsx (real, unmodified feature code)
            // imports summariesRepo from this Firestore-backed path for its admin
            // "today" stat cards -- same "zero changes to feature code" swap as every
            // alias above, redirecting to the Tauri/SQLite-backed summaries repo instead.
            {
              find: "@/data/repositories/summaries",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/summaries.ts"),
            },
            {
              find: "@/data/repositories/suppliers",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/suppliers.ts"),
            },
            {
              find: "@/data/repositories/purchases",
              replacement: path.resolve(__dirname, "src/data/repositories-tauri/purchases.ts"),
            },
            // src/features/products/{ProductsPage,StockAdjustDialog}.tsx (real,
            // unmodified feature code) import `useAuth` from "@/auth/AuthProvider"
            // — the Firebase-backed module — for the `isAdmin`/`uid` fields.
            // TauriApp.tsx only wraps the tree in auth-tauri/AuthProvider's
            // <AuthProvider>, whose <Ctx.Provider> is a *different* React Context
            // object than the one `createContext` makes in src/auth/AuthProvider.tsx.
            // Without redirecting this import too, `useAuth()` would throw
            // "useAuth outside AuthProvider" the instant ProductsPage renders,
            // and separately src/auth/AuthProvider.tsx pulls in src/data/firebase.ts
            // (initializeApp/getAuth), which the Tauri build has no business
            // loading at all. auth-tauri/AuthProvider.tsx's `useAuth()` return
            // shape ({ user, uid, loading, isAdmin, signIn, signOutUser }) is a
            // strict match for every field these two feature files read, so this
            // is the same "zero changes to feature code" swap as the two
            // repository aliases above.
            {
              find: "@/auth/AuthProvider",
              replacement: path.resolve(__dirname, "src/auth-tauri/AuthProvider.tsx"),
            },
            // LoginPage.tsx and RequireRole.tsx (both real, unmodified feature code)
            // import useAuth via the RELATIVE specifier "./AuthProvider", not the
            // aliased "@/auth/AuthProvider" path above -- Vite's alias resolution
            // matches specifiers as literally written in source, so the entry above
            // does not intercept this relative form. Aliasing the literal relative
            // string also redirects OTHER files that happen to write the same
            // "./AuthProvider" specifier from their own directory (confirmed:
            // src/auth/AuthProvider.test.tsx and src/auth-tauri/AuthProvider.test.tsx
            // both do, imported from their own tests, not just LoginPage.tsx/
            // RequireRole.tsx) -- Vite aliases match specifier text globally, not
            // per-importing-directory. This is harmless in practice: none of the
            // plain-suite npm scripts (`test`, `test:watch`, `test:int`,
            // `test:rules`) ever set NOVAPOS_TARGET=tauri, so this alias is never
            // active during a normal test run -- it only applies to the real
            // `dev:tauri`/`build:tauri` scripts, plus the dedicated `test:tauri`
            // script (src/app-tauri/tauriAlias.test.tsx), which exists specifically
            // to give this alias real regression coverage.
            {
              find: "./AuthProvider",
              replacement: path.resolve(__dirname, "src/auth-tauri/AuthProvider.tsx"),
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
