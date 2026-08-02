# NovaPOS — Firebase/API-server Removal Design

## 1. Goal

Every Tauri feature area now has a working, fully-reviewed equivalent (confirmed 2026-08-02, `project_firebase_deprecation` memory). Per the standing project intent, delete the Firebase-backed web app and all API-server-era remnants, and consolidate the codebase onto the single remaining architecture: Tauri + Rust + SQLite, syncing directly to Postgres, no API server.

This is a cleanup pass, not a feature phase — no new user-facing behavior, no new Rust commands. The risk here is entirely in blast radius (touching or removing a large number of files) and mechanical correctness (nothing that currently works may break), not in new logic.

## 2. Two design forks, resolved with the user

- **The Playwright e2e suite** (`e2e/`, `playwright.config.ts`, `scripts/seed.mjs`) only exercises the Firebase web app and has no Tauri-side equivalent. **Decision: delete it now, accept the coverage gap.** A Tauri e2e suite, if ever wanted, is a genuinely separate future project — not a byproduct of this deletion. Tauri coverage today is real component/integration testing (vitest + RTL) at every layer, just not true browser-automation end-to-end.
- **Live session revocation.** Deleting `src/auth/AuthProvider.tsx` removes the only place in the repo that live-revalidates a logged-in user's active/role status (via a Firestore watch). The Tauri `AuthProvider` only checks at sign-in. **Decision: accept the gap for now, revisit separately** — porting this is real new scope (a periodic or event-driven Postgres re-check) deserving its own brainstorm/design/plan cycle, not a bolt-on to a cleanup pass. Recorded explicitly here so it isn't lost once the Firebase reference implementation is gone.

## 3. The non-obvious complication: `src/data/repositories/helpers.ts` is not Firebase-only

Despite living inside the otherwise-entirely-Firebase `src/data/repositories/` directory and importing `firebase/firestore` for its value exports (`stamp`, `parse`, `fetchPage`, `prefixSearch`, `snapshotToRows`, `nowIso`, plus re-exports of `db`/`addDoc`/`collection`/`doc`/etc.), this file also exports five backend-agnostic **types** — `WithId<T>`, `Watcher<T>`, `Unsubscribe`, `Cursor`, `Page<T>` — that have zero runtime Firebase dependency. 47 files import these types directly via the unaliased path `@/data/repositories/helpers`, including nearly every file under `src/features/*`, `src/auth/AuthProvider.tsx`, and `src/data/useInfiniteList.ts`.

Deleting `src/data/repositories/` outright would break all 47 of those files. The fix: create `src/data/repositories-tauri/helpers.ts` containing only the five type exports (no Firebase import), before deleting anything. Because that directory gets renamed to `src/data/repositories/` later in this same plan (§4), the file lands at exactly the path all 47 files already import from — **zero import-path edits needed in any of those 47 files.** Only the *other* `repositories-tauri/*.ts` files (which need to import the same types) and one non-repo file (`auth-tauri/AuthProvider.tsx`, which imports `devicesRepo` from the absolute `@/data/repositories-tauri/devices` path, not through an alias) need their own import statements updated for the rename.

`nowIso` and the Firestore-value exports have exactly one consumer group: the Firebase repo files being deleted (confirmed via repo-wide grep — the only other reference is an unrelated code comment). They are deleted along with the rest of `repositories/`.

## 4. Rename to the clean end-state

Once the old Firebase-owned paths are empty, reclaim them — this eliminates the entire alias/env-var indirection mechanism, not just the code it used to redirect away from:

- `src/data/repositories-tauri/` → `src/data/repositories/` (carries the new `helpers.ts` from §3 along with it).
- `src/auth-tauri/AuthProvider.tsx`(+test) move into the surviving `src/auth/` (which keeps `LoginPage.tsx`/`RequireRole.tsx` untouched — confirmed shared feature code, not Firebase-specific, despite the directory name).
- `src/app-tauri/` → `src/app/`, with internal files losing their "Tauri" prefix: `TauriApp.tsx` → `App.tsx` (exported function `TauriApp` → `App`), `TauriLayout.tsx` → `Layout.tsx` (exported function `TauriLayout` → `Layout`), `TauriApp.test.tsx` → `App.test.tsx`, `main.tsx` stays `main.tsx`. `tauri.html`'s `<script src="/src/app-tauri/main.tsx">` updates to `/src/app/main.tsx`.

Because `repositories-tauri`/`auth-tauri` are reclaiming the exact paths every existing `src/features/*` import statement already uses (`@/data/repositories/X`, `@/auth/AuthProvider`, the relative `./AuthProvider`), **no feature-file import needs to change for the rename itself** — only files that referenced the `-tauri`-suffixed paths directly need edits. That list, confirmed by repo-wide grep: `app-tauri/tauriAlias.test.tsx` (deleted, see below), `app-tauri/TauriApp.test.tsx`, `app-tauri/TauriApp.tsx`, `app-tauri/TauriLayout.tsx`, `auth-tauri/AuthProvider.tsx`, six `src/features/*/*.test.tsx` files (see §5), `tauri.html`, `vite.config.ts`.

## 5. Remove the alias mechanism itself

With only one backend left, `vite.config.ts`'s `isTauriTarget`/`NOVAPOS_TARGET` conditional and all 13 alias entries (11 repository + 2 auth) it gates become dead code — delete the whole conditional block. The `appType: "mpa"` setting exists specifically to stop Vite's SPA fallback from serving the now-deleted `index.html` when `tauri.html`'s own routes 404; with `index.html` gone, this becomes unnecessary too and is removed along with the rest of the gated block. `server: { port: 5199, strictPort: true }` becomes unconditional (still needed — this machine runs other projects' dev servers on the default ports).

`src/app-tauri/tauriAlias.test.tsx` exists solely to regression-test the `./AuthProvider` alias redirect — once that alias is gone, the test is testing nothing. Delete it, not rename it.

Six feature test files carry `vi.mock("@/data/repositories/X", async () => await import("@/data/repositories-tauri/X"))` lines (added during earlier phases to exercise shared feature code against the Tauri repos specifically): `CategoryFormDialog.test.tsx`, `CustomerFormDialog.test.tsx`, `CustomersPage.test.tsx`, `ReceivePaymentDialog.test.tsx`, `ProductFormDialog.test.tsx`, `StockAdjustDialog.test.tsx`, `PurchaseFormDialog.test.tsx`. After the rename these two paths are identical, so the mock would redirect a module to itself — delete these specific `vi.mock` lines (the rest of each test file is unaffected; these tests already exercise the only remaining backend by default once the rename lands).

## 6. Full deletion list

- `src/data/repositories/{categories,customers,devices,ledger,payments,products,purchases,sales,settings,summaries,suppliers,users}.ts`, `src/data/repositories/sales.int.test.ts` (keep `helpers.ts` only long enough to extract types per §3, then it's superseded by the renamed file — the original is deleted as part of deleting the rest of the directory).
- `src/data/firebase.ts`, `src/data/firebase.test.ts`.
- `src/auth/AuthProvider.tsx`, `src/auth/AuthProvider.test.tsx` (the Firebase-backed versions — superseded by the moved-in Tauri versions per §4).
- `src/app/ErrorBoundary.tsx`, `src/app/Layout.tsx`, `src/app/OnlineIndicator.tsx`, `src/app/nav.ts`, `src/app/router.tsx` (confirmed zero external references outside `src/main.tsx`, which is also deleted).
- `src/main.tsx`, `index.html`, `public/favicon.svg`.
- `.firebaserc`, `firebase.json`, `firebase/` (whole directory — rules, indexes).
- `.env.development`, `.env.test`, `.env.production`, `.env.production.example` (Firebase/emulator config — confirmed these hold no Tauri-relevant values; `src-tauri/` has its own separate `.env`/`.env.example`, out of scope, untouched).
- `e2e/`, `playwright.config.ts`, `scripts/seed.mjs`.
- `tests/` (the whole directory — Firestore rules testing only).
- `src/app-tauri/tauriAlias.test.tsx`.
- `.gitignore`'s Firebase section (`.firebase/`, `firebase-debug.log`, `firebase-debug.*.log`).
- `package.json`: `firebase`, `@firebase/rules-unit-testing`, `firebase-tools` dependencies; `dev`, `build`, `preview`, `test:int`, `test:rules`, `emulators`, `dev:emu`, `dev:e2e` scripts.
- `dist/`, `test-results/` (stale build/test output directories — not source, but cleaned up as part of this pass since they're artifacts of the scripts being removed).

## 7. What survives, explicitly

- `src/features/*`, `src/domain/*`, `src/ui/*`, `src/invoicing/*` — confirmed zero Firebase imports repo-wide; unchanged.
- `src/auth/LoginPage.tsx`, `src/auth/RequireRole.tsx` — shared, despite living in a directory that otherwise held Firebase-only code.
- `vitest.setup.ts` — generic test setup (jest-dom, RTL cleanup, ResizeObserver/IntersectionObserver stubs), no Firebase content.
- `src-tauri/*` — completely out of scope for this pass.
- `docs/superpowers/specs/2026-07-22-novapos-postgres-migration-design.md` and its matching plan doc, describing the earlier abandoned Express+Drizzle+Dexie+Postgres attempt — docs-only, no corresponding code exists anywhere in the repo (confirmed via repo-wide search for `drizzle`/`dexie`/`express`, zero matches outside these two historical documents). Left as historical record; not part of this cleanup.

## 8. Verification strategy

Since this phase removes the `NOVAPOS_TARGET` distinction entirely, `npm run dev`/`npm test`/`npm run build` (no longer needing a `:tauri` suffix once the alias/scripts are gone) become the only build/test commands — a genuine simplification to verify along the way, not just a side effect. After each major step: `npx tsc -b --noEmit` (catches broken imports immediately, which is most of the risk here), `npm test` (the full frontend suite, now implicitly Tauri-only), `cd src-tauri && cargo test --lib -- --test-threads=1` (no-regression check — this pass touches zero Rust code), and a final `npm run desktop:dev` boot check.

## 9. Deferred scope, explicitly

- Live session revocation for the Tauri `AuthProvider` — accepted gap, separate future phase.
- Any Tauri-side e2e/browser-automation test suite — not part of this pass.
- Deleting the two historical design docs about the abandoned Express+Drizzle+Dexie+Postgres attempt — left in place as project history.
- No React error boundary in the desktop app — `src/app/ErrorBoundary.tsx` was the Firebase web app's only one and was deleted (it had zero references outside the deleted `src/main.tsx`, so removing it isn't a regression against what the Tauri app actually used). A future phase should add one to `src/app/App.tsx`.
