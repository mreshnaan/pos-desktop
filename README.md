# NovaPOS

NovaPOS is an industrial-grade point-of-sale and invoicing system for a business that sells
both retail and wholesale. It handles products, categories, customers, stock and purchases,
discounts, credit sales with customer dues, profit tracking, and invoice generation with
selectable templates. It runs as a web app and as a Windows desktop app (Electron) from a
single codebase, and works fully offline with automatic sync when back online.

Stack: Vite + React + TypeScript, Firebase (Auth, Firestore, Hosting) on the free Spark
tier, TanStack Query/Table, Tailwind + shadcn/ui, Electron for the desktop build. See
`docs/superpowers/specs/2026-07-20-novapos-design.md` for the full design specification.

## Prerequisites

- Node.js 20+
- A JRE (Java Runtime Environment) — required by the Firebase Emulator Suite, which
  is used for local dev/testing and by several npm scripts noted below.

## Install

```bash
npm install
```

## Dev workflow

Start the Firebase emulators (Auth + Firestore) and the Vite dev server together:

```bash
npm run dev:emu
```

Then seed the emulator with test data and login accounts:

```bash
npm run seed
```

`npm run seed` (see `scripts/seed.mjs`) creates two Auth users plus sample categories,
products, customers, and settings docs. Seeded test logins:

| Role    | Email                   | Password     |
| ------- | ------------------------ | ------------- |
| admin   | `admin@novapos.test`     | `admin123`    |
| cashier | `cashier@novapos.test`   | `cashier123`  |

The app reads Firebase config from `.env.development` (already checked in with safe
emulator/demo values — `VITE_USE_EMULATORS=1`), so no setup is needed to point dev at the
emulators.

## Testing

- `npm run test` — Vitest unit/component suite. No emulator required.
- `npm run test:rules` — Firestore security rules tests (`tests/rules`). Requires the
  Firestore emulator (spun up automatically via `firebase emulators:exec`).
- `npm run test:int` — integration test against the emulator
  (`src/data/repositories/sales.int.test.ts`), also spun up via `firebase emulators:exec`.
- `npm run e2e` — Playwright end-to-end suite. Requires the emulators + seeded data
  (`npm run dev:e2e` wires this up automatically for local runs).

`test:rules`, `test:int`, `e2e`, and `electron:dev` all depend on the Firebase Emulator
Suite, which is Java-based — **a JRE must be installed and on PATH** for these to run.
Without one they fail immediately trying to launch the emulator. `electron:build` does
**not** need a JRE — it only packages the already-built `dist/` folder (see Desktop below).

## Desktop (Electron)

```bash
npm run electron:dev    # Electron shell against the dev emulator setup
npm run electron:build  # produces a Windows NSIS installer via electron-builder
```

`electron:build` runs `npm run build` first, then packages the built `dist/` folder with
electron-builder — it does not need the Firebase emulators running.

## Production setup

NovaPOS has no self-serve admin signup by design (a deliberate security choice — see
`firebase/firestore.rules`), so the first admin user has to be created by hand. Follow
these steps in order:

1. **Create a Firebase project** at [console.firebase.google.com](https://console.firebase.google.com),
   on the Spark (free) plan.
2. **Enable Email/Password authentication** and **Firestore** in that project (Firestore
   in production mode — the rules in `firebase/firestore.rules` get deployed over it).
3. **Untrack the placeholder `.env.production` file before editing it:**

   ```bash
   git rm --cached .env.production
   ```

   > **Why this matters:** `.env.production` is listed in `.gitignore`, but it is
   > currently tracked in git anyway (it was added during an earlier task to fix a
   > blank-screen crash on production builds, using safe demo/placeholder values —
   > the same emulator config as `.env.development`). If you skip this step and edit
   > the file in place with real Firebase credentials, git will happily include those
   > real credentials in your next commit and they will be in history permanently. Run
   > `git rm --cached .env.production` first so `.gitignore` actually takes effect,
   > *then* edit the file.

4. **Copy the new project's web-app config into `.env.production`**, replacing the
   placeholder values (use `.env.production.example` as the field template):

   ```
   VITE_USE_EMULATORS=0
   VITE_FB_API_KEY=<real API key>
   VITE_FB_AUTH_DOMAIN=<real auth domain>
   VITE_FB_PROJECT_ID=<real project id>
   ```

5. **Set the real project id in `.firebaserc`** (currently `"default": "novapos-app"`,
   the emulator project id — change it to your production project id).
6. **Create the first admin user manually** (no signup flow creates admins):
   - In the Firebase Console → Authentication, add a user (email + password).
   - In the Firebase Console → Firestore, create a document at `users/{uid}` (using the
     UID from the Auth user just created) with fields:
     ```
     { role: "admin", active: true, name: "Your Name" }
     ```
7. **Deploy:**

   ```bash
   npm run deploy
   ```

   This runs `npm run build` and then `firebase deploy --only hosting,firestore`,
   publishing the built app to Firebase Hosting and the security rules/indexes to
   Firestore.

## A note on cost visibility (spec §8)

Firestore rules block cashiers from products, purchases, suppliers, and settings writes,
but `costPriceCents` on product documents is readable by any authenticated active user
(including cashiers) — that's an accepted v1 trade-off, not an oversight: a cashier's
device must be able to snapshot cost onto a sale line while working fully offline, and
true field-level cost secrecy would require a server component (Cloud Functions, which
needs the paid Blaze plan). The cashier UI simply never displays cost or profit anywhere,
so in practice a cashier never sees it — but it is not hidden at the API/rules layer the
way other admin-only data is.
