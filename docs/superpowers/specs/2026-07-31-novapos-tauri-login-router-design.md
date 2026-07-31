# NovaPOS Tauri Desktop — Login Page + Router — Design

**Status:** Approved for planning

**Builds on:** `docs/superpowers/specs/2026-07-27-novapos-tauri-desktop-design.md` (Phase 1 architecture — local argon2+keychain auth, no server). This spec covers replacing the dev-only one-click sign-in button with a real email/password login page, and introducing real client-side routing to support it.

## 1. Why now, and why a router

The Tauri app currently gates access behind a single hardcoded dev button (`import.meta.env.DEV`-gated, calls `signIn("admin@novapos.test", "admin123")` directly) with an explicit code comment: "a real login form is planned for a later phase." That phase is now.

The real Firestore-based `LoginPage.tsx` redirects on success via `react-router-dom`'s `useNavigate()`. The Tauri app currently has no router at all — `TauriApp.tsx` uses a plain `useState<Tab>` toggle to switch between Categories/Products/Customers. Reusing `LoginPage.tsx` unmodified therefore requires introducing real routing, not just a login form.

## 2. Scope

Add `react-router-dom` routing to the Tauri app (already an existing dependency — used by the Firebase web app, no new package). Reuse `src/auth/LoginPage.tsx` and `RequireAuth` (from `src/auth/RequireRole.tsx`) verbatim. Register real routes for the three pages that actually exist in the Tauri build today (`/categories`, `/products`, `/customers`) plus `/login`. Keep the existing lightweight nav (already correctly scoped to just those three pages) rather than reusing the real production `Layout.tsx`/`nav.ts`, which list all ten app sections — most of which have no working Tauri page yet, and would expose broken-looking links.

Out of scope: any change to `src/auth/LoginPage.tsx`, `src/auth/RequireRole.tsx`, `src/auth/AuthProvider.tsx` (the Firebase one), `src/app/router.tsx`, `src/app/Layout.tsx`, or `src/app/nav.ts` — all remain byte-for-byte untouched, exactly like every other reused feature file in this project.

## 3. The relative-import gap, and its fix

`LoginPage.tsx` and `RequireRole.tsx` (which exports `RequireAuth`) both write `import { useAuth } from "./AuthProvider"` — a relative specifier, not the aliased `@/auth/AuthProvider` every other reused file (`ProductsPage.tsx`, `StockAdjustDialog.tsx`, `ReceivePaymentDialog.tsx`, etc.) already goes through. Vite's alias resolution matches import specifiers as literally written in source; `"./AuthProvider"` and `"@/auth/AuthProvider"` are different strings even though both resolve to `src/auth/AuthProvider.tsx` from within `src/auth/`. The existing `@/auth/AuthProvider` alias (added in Phase 2a) does not intercept this relative form.

Fix: add a second `isTauriTarget`-gated alias entry, `find: "./AuthProvider"` → `src/auth-tauri/AuthProvider.tsx`. This is safe and unambiguous in this codebase: the literal specifier `"./AuthProvider"` can only be written by a file physically located in `src/auth/` (it's a directory-relative path), and grep confirms only `LoginPage.tsx` and `RequireRole.tsx` do so — no other directory in the project has a sibling file importable via that exact relative string, so this alias cannot accidentally redirect an unrelated import.

## 4. Routing structure

`src/app-tauri/TauriApp.tsx` is rewritten to use `createHashRouter`/`RouterProvider` (hash-based routing, not `createBrowserRouter`'s history-API routing — Tauri serves `tauri.html` as a local file via its own protocol handler, not through a real HTTP server with server-side route fallback, so hash routing avoids needing any server-side rewrite configuration; this mirrors how many Tauri apps handle client-side routing and avoids a new failure mode `vite.config.ts`'s existing `appType: "mpa"` setting doesn't otherwise need to solve):

```
/login                → LoginPage (unmodified, real)
/  (RequireAuth wrap)
  /categories          → CategoriesPage (unmodified, real)
  /products             → ProductsPage (unmodified, real)
  /customers            → CustomersPage (unmodified, real)
  / (index)              → redirect to /categories
```

A minimal `TauriLayout` component (new, Tauri-only — analogous to `TauriApp.tsx`'s existing hand-rolled `Nav`, not a reuse of the real `Layout.tsx`) renders the existing three-button nav plus an `<Outlet />`, wrapped by `RequireAuth`. `RequireAuth` itself (real, unmodified) already handles the "not logged in → redirect to /login" case via `useAuth()`'s `user`/`loading` — no change needed to make it work, since `auth-tauri/AuthProvider.tsx`'s `useAuth()` return shape was already confirmed compatible with every field `RequireRole.tsx` reads (`user`, `loading`) back in Phase 2a's alias work.

**Correction (post-implementation):** the plan implemented this differently, correctly. `createSyncOrchestrator()` start/stop stays a sibling of `<RouterProvider>` inside `<AuthProvider>` in `TauriApp.tsx` (a `SyncLifecycle` component), rendered unconditionally on app mount regardless of auth state — matching the *actual* prior `LoginGate` behavior, whose `useEffect` ran unconditionally, not gated on sign-in. Moving it inside `TauriLayout`/`RequireAuth` as originally written here would have been a regression (sync would wait an extra cycle after login instead of already running by the time a user signs in).

## 5. Files touched

- **Modify:** `vite.config.ts` (one new alias entry, per §3).
- **Rewrite:** `src/app-tauri/TauriApp.tsx` (replace the `useState<Tab>` toggle with real routes; the dev-only sign-in button is deleted entirely now that a real login form exists — `import.meta.env.DEV`-gating a *fake-credential shortcut* was always meant to be temporary scaffolding, not a permanent feature, and its purpose is now served by the real form).
- **New:** `src/app-tauri/TauriLayout.tsx` (the minimal Tauri-only nav+outlet wrapper described in §4).
- **No changes** to any file under `src/auth/`, `src/app/`, or `src/features/`.

## 6. Testing strategy

Same TDD discipline as every prior phase. `src/app-tauri/TauriApp.tsx`/`TauriLayout.tsx` are new client-side files, testable with Vitest + React Testing Library the same way this session's systemic UI bug sweep proved out — render the router, mock `@tauri-apps/api/core`'s `invoke` and `@/data/repositories/*`/`./AuthProvider` the same way `vite.config.ts`'s alias would, and click through: unauthenticated → redirected to `/login`; submit valid credentials → redirected to `/categories`; navigate between the three tabs via real route changes: confirm the URL actually changes (a router-specific assertion no previous Tauri-app test needed, since there was no router before).

## 7. Out of scope

- Reusing `Layout.tsx`/`nav.ts`'s full ten-item sidebar — deferred until more feature areas exist in the Tauri build (Sales/POS is next; each new phase can register its own route without needing the full nav yet).
- Any change to the real Firebase web app's own routing (`src/app/router.tsx` stays untouched and continues serving the full nav for that build).
- Remember-me/session-restore UX beyond what `auth-tauri/AuthProvider.tsx` already does today (`get_remembered_user` is read on mount but explicitly discarded per Phase 1's documented scope — "resolving it to full user details requires a lookup command not yet built"). Not part of this spec.

## 8. Self-review

- **Placeholder scan:** no TBDs; every file/change is concrete.
- **Internal consistency:** §3's alias-safety argument (only `src/auth/*.tsx` can produce the literal `"./AuthProvider"` specifier) is the same reasoning already validated for `@/auth/AuthProvider` in Phase 2a, applied to the relative form — stated explicitly rather than assumed.
- **Scope check:** single, small subsystem (routing + login), consistent with this project's "prove it, then move to the next thing" discipline.
- **Ambiguity check:** "delete the dev-only sign-in button entirely, not just leave it gated" is stated as a hard decision (not merely implied) — a real login form makes the shortcut fully redundant, and keeping dead dev-only code around is exactly the kind of drift this project's review passes have repeatedly caught elsewhere.
