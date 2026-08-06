# NovaPOS

NovaPOS is an industrial-grade point-of-sale and invoicing system for a business that sells
both retail and wholesale. It handles products, categories, customers, stock and purchases,
discounts, credit sales with customer dues, profit tracking, and invoice generation with
selectable templates. It runs as a Windows desktop app (Tauri) with a local SQLite database
and syncs directly to a shared Postgres instance, working fully offline with automatic sync
when back online.

Stack: Tauri 2 + Rust (backend, SQLite local store, direct-to-Postgres sync) + React +
TypeScript + Vite (frontend), TanStack Query/Table, Tailwind + shadcn/ui. See
`docs/superpowers/specs/2026-07-20-novapos-design.md` for the original design specification
and `docs/superpowers/` for the phase-by-phase migration history from the original
Firebase-backed web app to this Tauri/Postgres architecture.

## Prerequisites

- Node.js 20+
- Rust toolchain (stable) — see [rustup.rs](https://rustup.rs)
- A running Postgres instance (local or shared) that NovaPOS clients sync to

## Install

```bash
npm install
```

## Dev workflow

Copy `src-tauri/.env.example` to `src-tauri/.env` and set `DATABASE_URL` to point at your
Postgres instance:

```
DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/novapos
```

Migrations (both SQLite and Postgres) run automatically on startup — no manual migration
step needed.

```bash
npm run desktop:dev
```

This starts the Vite dev server and launches the Tauri window (Rust backend + React
frontend) together.

### Seeding demo data

```bash
cd src-tauri
cargo run --bin seed
```

Inserts a demo admin user (username `admin`, PIN `1234`) plus a sample category,
product, and customer directly into Postgres — idempotent, safe to re-run.

## Testing

- `npm test` — Vitest unit/component suite (frontend).
- `npm run lint` — oxlint.
- `cd src-tauri && cargo test --lib` — Rust unit/integration test suite. Uses a
  shared local Postgres also touched by seeding and e2e; if a login-dependent
  test fails unexpectedly, re-seed (`cargo run --bin seed`) and retry.
- `npm run test:e2e` — Playwright suite driving the real compiled Tauri binary
  over WebView2's CDP debugging port. One-time setup:
  `npx playwright install chromium`. Each run rebuilds the Rust binary before
  testing, so expect it to take a few minutes.

## Build

```bash
npm run desktop:build
```

Runs the frontend build then packages a Windows installer via Tauri.

## Production setup

NovaPOS has no self-serve admin signup by design — the first admin user has to be created
by hand, either via `cargo run --bin seed` (see above) or a direct SQL insert into the
`users` table with `role = 'admin'`. Once one admin account exists, further users (admin or
cashier) are created through the app's Settings → Users page.
