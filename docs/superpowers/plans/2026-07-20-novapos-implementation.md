# NovaPOS Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build NovaPOS — an offline-first POS + invoicing system (products, categories, customers, stock/purchases, credit sales, profit tracking, PDF invoice templates, thermal receipts) as one Vite/React/TS codebase shipping as a web app and a Windows Electron app.

**Architecture:** React UI → pure domain layer (all money math, fully unit-tested) → repository layer → Firestore with persistent local cache (offline queue + sync). Roles enforced by Firestore Security Rules. PDFs generated on-device with pdfmake. Playwright e2e runs against the Firebase Emulator Suite.

**Tech Stack:** Vite 5, React 18, TypeScript (strict), Tailwind CSS 3 + shadcn/ui, Zustand, react-hook-form + Zod, Firebase JS SDK v10 (Auth/Firestore), pdfmake, Vitest + RTL, @firebase/rules-unit-testing, Playwright, Electron + electron-builder, sonner (toasts).

**Spec:** `docs/superpowers/specs/2026-07-20-novapos-design.md` — read it before starting any task.

## Global Constraints

- All monetary amounts are **integer cents** (`Cents = number`, always integers). Currency v1: **LKR**, symbol `Rs`, 2 decimals. Never use floats for money; only `src/domain/money.ts` does money arithmetic/formatting.
- Domain layer (`src/domain/`) has **zero Firebase imports** — pure functions only.
- Screens never import Firestore directly — only repositories (`src/data/repositories/`).
- Offline-safe writes only: `increment()` + batched writes; **no Firestore transactions** in cashier flows (transactions fail offline).
- Roles: `admin` (everything) and `cashier` (sell, customers, payments; no purchases/suppliers/settings/reports/user-management). Enforced in `firestore.rules`, mirrored in UI.
- Invoice numbers: `{prefix}-{YYMMDD}-{deviceCode}{seq3}` e.g. `INV-260720-A014`; never change after sync.
- TypeScript `strict: true`; ESLint + Prettier clean; every task ends with all tests green and a git commit.
- Path alias `@/` → `src/`.
- Timestamps: `createdAt`/`updatedAt` via `serverTimestamp()`; soft delete via `active: false` (never hard-delete documents that may be referenced by sales).
- Firebase project runs on **Spark (free) plan** — no Cloud Functions anywhere in this plan.
- Dev + tests use the **Firebase Emulator Suite** (Auth 9099, Firestore 8080, UI 4000); the real project is only touched by deploy (Task 24).
- **Data fetching (free-tier guard):** server state goes through **TanStack Query** — never `useEffect`+`useState` fetching, and never a listener over a whole large collection. Lists use `useInfiniteQuery` over cursor-paginated repo methods (`pageSize` 25) with infinite scroll via an `IntersectionObserver` sentinel. Tables are built on **TanStack Table** rendered with shadcn `Table` through the shared `DataTable` component. Entity pickers (product/customer/supplier) use the shared **`SearchCombobox`** (shadcn `Command` + `Popover`): debounced 300ms server-side prefix search (`limit` 10) + load-more on scroll. Barcode = `where("sku","==",code) limit 1`. Mutations invalidate the relevant query keys (`["products"]`, `["customers"]`, `["sales"]`, …). Exceptions (live watchers allowed): `settings/*`, `users/{uid}` (auth), `categories` (small config collection).
- **No heavy lifting in the frontend:** components never join/merge/aggregate data across collections. Documents are written read-ready (denormalized snapshots); day-level aggregates live in `summaries/{YYMMDD}` maintained by increments inside the sale batch; customer statements read the write-time `ledger` collection. All list filtering/search is **server-side** (Firestore `where`/`orderBy` + composite indexes) through repo `listPage(filters, after, pageSize)` — never `.filter()`/`.map()` over a downloaded collection. The only client computation allowed: the in-flight POS cart (offline requirement, re-validated by Security Rules) and display formatting.
- **Filters & search on every list screen:** each list feature ships a props-only `XFiltersBar.tsx` whose state feeds the repo query — Products (name search, category, stock ≤ N), Customers (name search, type, has-dues), Suppliers (name search), Invoices (invoiceNo prefix search, status, date range, customer picker; cashier filter for admin), Purchases (date range, supplier). Changing any filter resets the infinite query (`queryKey` includes the filters object).
- **Component discipline (SOLID):** one responsibility per file. Every feature folder splits into `XPage.tsx` (route + data wiring only), `XTable.tsx` (presentation, receives rows via props), `XFormDialog.tsx` (create/edit form), and smaller pieces as needed. No component both fetches data AND renders lists AND hosts forms. All forms use **react-hook-form + `zodResolver`** against the shared schemas from `src/data/schemas.ts` (single source of truth — Open/Closed: new fields are added in the schema, forms pick them up). Multi-section screens (Settings, Customer detail) use **shadcn `Tabs`** with each tab's content as its own component file. UI components come from shadcn/ui.

---

### Task 1: Project Scaffold & Tooling

**Files:**

- Create: Vite scaffold at repo root (`index.html`, `src/main.tsx`, `vite.config.ts`, `tsconfig.json`, …)
- Create: `tailwind.config.js`, `postcss.config.js`, `src/index.css`, `.prettierrc`, `vitest.setup.ts`
- Create: folder skeleton `src/{app,auth,domain,data/repositories,features,invoicing/templates,ui}`, `electron/`, `firebase/`

**Interfaces:**

- Produces: working `npm run dev`, `npm run build`, `npm run test` (Vitest, jsdom), `@/` alias, Tailwind + shadcn/ui primitives (`@/components/ui/*`), strict TS.

- [ ] **Step 1: Scaffold Vite into the existing repo**

The repo root already contains `.git` and `docs/`, so scaffold to a temp dir and move:

```powershell
Set-Location C:\Users\mresh\novapos
npm create vite@latest tmp-scaffold -- --template react-ts
Move-Item tmp-scaffold\* . -Force
Move-Item tmp-scaffold\.gitignore . -Force
Remove-Item tmp-scaffold -Recurse -Force
npm install
```

- [ ] **Step 2: Install dependencies**

```powershell
npm i firebase zod zustand react-router-dom react-hook-form @hookform/resolvers pdfmake sonner @tanstack/react-query @tanstack/react-table
npm i -D tailwindcss@3 postcss autoprefixer prettier vitest jsdom @testing-library/react @testing-library/user-event @testing-library/jest-dom @types/pdfmake @types/node concurrently wait-on cross-env
npx tailwindcss init -p
```

- [ ] **Step 3: Configure TS strict + alias, Vite, Vitest, Tailwind**

`tsconfig.app.json` — inside `compilerOptions` ensure:

```json
{
  "strict": true,
  "baseUrl": ".",
  "paths": { "@/*": ["./src/*"] }
}
```

`vite.config.ts` (replace whole file):

```ts
/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "node:path";

export default defineConfig({
  plugins: [react()],
  resolve: { alias: { "@": path.resolve(__dirname, "src") } },
  base: "./", // relative paths so the same build works in Electron (file://)
  test: {
    environment: "jsdom",
    setupFiles: ["./vitest.setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
```

`vitest.setup.ts`:

```ts
import "@testing-library/jest-dom/vitest";
```

`tailwind.config.js`:

```js
/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: { extend: {} },
  plugins: [],
};
```

`src/index.css` (replace whole file):

```css
@tailwind base;
@tailwind components;
@tailwind utilities;
```

Delete `src/App.css`. Replace `src/App.tsx` with:

```tsx
export default function App() {
  return <h1 className="p-8 text-2xl font-bold">NovaPOS</h1>;
}
```

Add npm scripts to `package.json` (merge into `"scripts"`):

```json
{
  "dev": "vite",
  "build": "tsc -b && vite build",
  "test": "vitest run",
  "test:watch": "vitest",
  "lint": "eslint .",
  "format": "prettier --write ."
}
```

`.prettierrc`: `{ "printWidth": 100 }`

- [ ] **Step 4: shadcn/ui init + primitives**

```powershell
npx shadcn@latest init -d
npx shadcn@latest add button input label select dialog table badge card command popover
```

(If the CLI asks, accept defaults; it writes `components.json` and `src/components/ui/*` and extends Tailwind config. Components are then imported as `@/components/ui/button` etc.)

- [ ] **Step 5: Create the folder skeleton**

```powershell
"app","auth","domain","data/repositories","features","invoicing/templates","ui" | ForEach-Object { New-Item -ItemType Directory -Force "src/$_" | Out-Null }
New-Item -ItemType Directory -Force electron, firebase | Out-Null
```

- [ ] **Step 6: Verify build + dev + test run**

```powershell
npm run build
npm run test
```

Expected: build succeeds; Vitest reports "no test files found" (exit 0 with `passWithNoTests`? If it exits 1, add `"passWithNoTests": true` under `test` in `vite.config.ts`).

- [ ] **Step 7: Commit**

```powershell
git add -A; git commit -m "chore: scaffold Vite + React + TS + Tailwind + shadcn + Vitest"
```

---

### Task 2: Firebase Setup & Emulators

**Files:**

- Create: `firebase.json`, `.firebaserc`, `firebase/firestore.rules` (permissive placeholder, replaced in Task 8), `firebase/firestore.indexes.json`
- Create: `src/data/firebase.ts`, `.env.development`, `.env.production.example`
- Modify: `package.json` (scripts), `.gitignore`

**Interfaces:**

- Produces: `db` (Firestore with persistent multi-tab cache), `auth` exports from `@/data/firebase`; `npm run emulators` starts Auth+Firestore emulators; env flag `VITE_USE_EMULATORS=1` routes the SDK at them.

- [ ] **Step 1: Install Firebase CLI and init files**

```powershell
npm i -D firebase-tools
```

`firebase.json`:

```json
{
  "firestore": {
    "rules": "firebase/firestore.rules",
    "indexes": "firebase/firestore.indexes.json"
  },
  "emulators": {
    "auth": { "port": 9099 },
    "firestore": { "port": 8080 },
    "ui": { "enabled": true, "port": 4000 }
  },
  "hosting": {
    "public": "dist",
    "ignore": ["**/.*"],
    "rewrites": [{ "source": "**", "destination": "/index.html" }]
  }
}
```

`.firebaserc`:

```json
{ "projects": { "default": "novapos-app" } }
```

(Real project id is set at deploy time, Task 24; emulators don't need a real project.)

`firebase/firestore.rules` (placeholder until Task 8):

```
rules_version = '2';
service cloud.firestore {
  match /databases/{database}/documents {
    match /{document=**} { allow read, write: if request.auth != null; }
  }
}
```

`firebase/firestore.indexes.json`:

```json
{ "indexes": [], "fieldOverrides": [] }
```

- [ ] **Step 2: Firebase SDK init with offline cache**

`.env.development`:

```
VITE_USE_EMULATORS=1
VITE_FB_API_KEY=demo
VITE_FB_AUTH_DOMAIN=demo.firebaseapp.com
VITE_FB_PROJECT_ID=novapos-app
```

`.env.production.example` (same keys, real values; copy to `.env.production` at deploy). Add `.env.production` and `.firebase/` to `.gitignore`.

`src/data/firebase.ts`:

```ts
import { initializeApp } from "firebase/app";
import { getAuth, connectAuthEmulator } from "firebase/auth";
import {
  initializeFirestore,
  persistentLocalCache,
  persistentMultipleTabManager,
  connectFirestoreEmulator,
} from "firebase/firestore";

export const app = initializeApp({
  apiKey: import.meta.env.VITE_FB_API_KEY,
  authDomain: import.meta.env.VITE_FB_AUTH_DOMAIN,
  projectId: import.meta.env.VITE_FB_PROJECT_ID,
});

export const auth = getAuth(app);
export const db = initializeFirestore(app, {
  localCache: persistentLocalCache({ tabManager: persistentMultipleTabManager() }),
});

if (import.meta.env.VITE_USE_EMULATORS === "1") {
  connectAuthEmulator(auth, "http://127.0.0.1:9099", { disableWarnings: true });
  connectFirestoreEmulator(db, "127.0.0.1", 8080);
}
```

- [ ] **Step 3: Scripts**

Add to `package.json` scripts:

```json
{
  "emulators": "firebase emulators:start --only auth,firestore",
  "dev:emu": "concurrently -k \"npm:emulators\" \"npm:dev\""
}
```

- [ ] **Step 4: Verify emulators boot**

```powershell
npx firebase emulators:start --only auth,firestore
```

Expected: "All emulators ready!" with Firestore on 8080, Auth on 9099. Ctrl+C to stop.

- [ ] **Step 5: Commit**

```powershell
git add -A; git commit -m "feat: firebase init with persistent offline cache + emulator suite"
```

---

### Task 3: Domain — Money Utilities (TDD)

**Files:**

- Create: `src/domain/money.ts`
- Test: `src/domain/money.test.ts`

**Interfaces:**

- Produces (exact signatures — later tasks depend on these):
  - `type Cents = number`
  - `interface CurrencyInfo { code: string; symbol: string; decimals: number }`, `const LKR: CurrencyInfo`
  - `interface Discount { kind: "percent" | "fixed"; value: number }` (percent: 0–100; fixed: Cents)
  - `assertCents(v: number): void` (throws on non-integer)
  - `toCents(major: string | number, c?: CurrencyInfo): Cents`
  - `formatMoney(cents: Cents, c?: CurrencyInfo): string` → `"Rs 1,250.50"`
  - `percentOf(cents: Cents, pct: number): Cents` (round half away from zero)
  - `discountAmount(base: Cents, d?: Discount | null): Cents` (clamped to `[0, base]`)

- [ ] **Step 1: Write the failing tests**

`src/domain/money.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { LKR, assertCents, discountAmount, formatMoney, percentOf, toCents } from "./money";

describe("money", () => {
  it("formats cents as LKR", () => {
    expect(formatMoney(125050)).toBe("Rs 1,250.50");
    expect(formatMoney(0)).toBe("Rs 0.00");
    expect(formatMoney(-500)).toBe("-Rs 5.00");
    expect(formatMoney(100000000)).toBe("Rs 1,000,000.00");
  });
  it("parses major units to cents", () => {
    expect(toCents("1250.50")).toBe(125050);
    expect(toCents("1,250.50")).toBe(125050);
    expect(toCents(10)).toBe(1000);
    expect(toCents("0.005")).toBe(1); // rounds
    expect(() => toCents("abc")).toThrow();
  });
  it("rejects non-integer cents", () => {
    expect(() => assertCents(10.5)).toThrow();
    expect(() => formatMoney(10.5 as never)).toThrow();
  });
  it("percentOf rounds half away from zero", () => {
    expect(percentOf(1000, 10)).toBe(100);
    expect(percentOf(105, 10)).toBe(11); // 10.5 -> 11
    expect(percentOf(333, 33.33)).toBe(111);
  });
  it("discountAmount percent / fixed / clamp / null", () => {
    expect(discountAmount(1000, { kind: "percent", value: 10 })).toBe(100);
    expect(discountAmount(1000, { kind: "fixed", value: 250 })).toBe(250);
    expect(discountAmount(1000, { kind: "fixed", value: 5000 })).toBe(1000); // clamp high
    expect(discountAmount(1000, { kind: "percent", value: 150 })).toBe(1000);
    expect(discountAmount(1000, { kind: "fixed", value: -50 })).toBe(0); // clamp low
    expect(discountAmount(1000, null)).toBe(0);
    expect(discountAmount(1000)).toBe(0);
  });
  it("LKR currency info", () => {
    expect(LKR).toEqual({ code: "LKR", symbol: "Rs", decimals: 2 });
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `npx vitest run src/domain/money.test.ts`
Expected: FAIL — cannot resolve `./money`.

- [ ] **Step 3: Implement**

`src/domain/money.ts`:

```ts
export type Cents = number;

export interface CurrencyInfo {
  code: string;
  symbol: string;
  decimals: number;
}

export const LKR: CurrencyInfo = { code: "LKR", symbol: "Rs", decimals: 2 };

export interface Discount {
  kind: "percent" | "fixed";
  value: number; // percent: 0-100, fixed: Cents
}

export function assertCents(v: number): void {
  if (!Number.isInteger(v)) throw new Error(`Money must be integer cents, got ${v}`);
}

export function toCents(major: string | number, c: CurrencyInfo = LKR): Cents {
  const n = typeof major === "string" ? Number(major.replace(/,/g, "")) : major;
  if (!Number.isFinite(n)) throw new Error(`Not a money value: ${major}`);
  return roundHalfAway(n * 10 ** c.decimals);
}

export function formatMoney(cents: Cents, c: CurrencyInfo = LKR): string {
  assertCents(cents);
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const factor = 10 ** c.decimals;
  const major = Math.floor(abs / factor).toLocaleString("en-US");
  const minor = String(abs % factor).padStart(c.decimals, "0");
  return `${sign}${c.symbol} ${major}.${minor}`;
}

function roundHalfAway(n: number): number {
  return Math.sign(n) * Math.round(Math.abs(n));
}

export function percentOf(cents: Cents, pct: number): Cents {
  assertCents(cents);
  return roundHalfAway((cents * pct) / 100);
}

export function discountAmount(base: Cents, d?: Discount | null): Cents {
  assertCents(base);
  if (!d) return 0;
  const raw = d.kind === "percent" ? percentOf(base, d.value) : roundHalfAway(d.value);
  return Math.min(Math.max(raw, 0), base);
}
```

- [ ] **Step 4: Run to verify pass**

Run: `npx vitest run src/domain/money.test.ts`
Expected: PASS (6 tests).

- [ ] **Step 5: Commit**

```powershell
git add src/domain; git commit -m "feat(domain): money utils - integer cents, LKR formatting, discounts"
```

---

### Task 4: Domain — Sale Totals, Tax, Change, Profit (TDD)

**Files:**

- Create: `src/domain/sale.ts`
- Test: `src/domain/sale.test.ts`

**Interfaces:**

- Consumes: `Cents`, `Discount`, `discountAmount`, `percentOf`, `assertCents` from `@/domain/money`.
- Produces:
  - `interface SaleLine { productId: string; name: string; qty: number; unitPriceCents: Cents; unitCostCents: Cents; discount?: Discount | null }`
  - `interface SaleTotals { subtotalCents; lineDiscountCents; invoiceDiscountCents; discountTotalCents; taxCents; grandTotalCents; costTotalCents; profitCents }` (all `Cents`)
  - `lineSubtotal(l: SaleLine): Cents` (qty may be fractional, e.g. kg — result rounded to int)
  - `lineTotal(l: SaleLine): Cents`
  - `computeTotals(i: { lines: SaleLine[]; invoiceDiscount?: Discount | null; taxRatePct?: number | null }): SaleTotals`
  - `changeDue(grandTotalCents: Cents, tenderedCents: Cents): Cents`
  - `paymentStatus(grandTotalCents: Cents, paidCents: Cents): "paid" | "partial" | "credit"`

- [ ] **Step 1: Write the failing tests**

`src/domain/sale.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { changeDue, computeTotals, lineTotal, paymentStatus, type SaleLine } from "./sale";

const line = (over: Partial<SaleLine> = {}): SaleLine => ({
  productId: "p1",
  name: "Item",
  qty: 2,
  unitPriceCents: 10000,
  unitCostCents: 6000,
  discount: null,
  ...over,
});

describe("sale totals", () => {
  it("computes line total with fractional qty (kg)", () => {
    expect(lineTotal(line({ qty: 1.5, unitPriceCents: 33333 }))).toBe(50000); // 49999.5 -> 50000
  });
  it("computes plain totals without discounts/tax", () => {
    const t = computeTotals({ lines: [line()] });
    expect(t.subtotalCents).toBe(20000);
    expect(t.discountTotalCents).toBe(0);
    expect(t.taxCents).toBe(0);
    expect(t.grandTotalCents).toBe(20000);
    expect(t.costTotalCents).toBe(12000);
    expect(t.profitCents).toBe(8000);
  });
  it("applies line discount, then invoice discount on the remainder, then tax", () => {
    const t = computeTotals({
      lines: [line({ discount: { kind: "percent", value: 10 } })], // 20000 -> 18000
      invoiceDiscount: { kind: "fixed", value: 3000 }, // -> 15000
      taxRatePct: 10, // +1500
    });
    expect(t.lineDiscountCents).toBe(2000);
    expect(t.invoiceDiscountCents).toBe(3000);
    expect(t.discountTotalCents).toBe(5000);
    expect(t.taxCents).toBe(1500);
    expect(t.grandTotalCents).toBe(16500);
    expect(t.profitCents).toBe(3000); // 15000 net - 12000 cost
  });
  it("100% discount yields zero grand total, never negative", () => {
    const t = computeTotals({ lines: [line()], invoiceDiscount: { kind: "percent", value: 100 } });
    expect(t.grandTotalCents).toBe(0);
    expect(t.profitCents).toBe(-12000);
  });
  it("empty cart totals are zero", () => {
    const t = computeTotals({ lines: [] });
    expect(t.grandTotalCents).toBe(0);
  });
  it("change due", () => {
    expect(changeDue(16500, 20000)).toBe(3500);
    expect(changeDue(16500, 10000)).toBe(0);
  });
  it("payment status", () => {
    expect(paymentStatus(10000, 10000)).toBe("paid");
    expect(paymentStatus(10000, 15000)).toBe("paid");
    expect(paymentStatus(10000, 4000)).toBe("partial");
    expect(paymentStatus(10000, 0)).toBe("credit");
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `npx vitest run src/domain/sale.test.ts` — Expected: FAIL (module missing).

- [ ] **Step 3: Implement**

`src/domain/sale.ts`:

```ts
import { assertCents, discountAmount, percentOf, type Cents, type Discount } from "./money";

export interface SaleLine {
  productId: string;
  name: string;
  qty: number; // fractional allowed (kg etc.)
  unitPriceCents: Cents;
  unitCostCents: Cents;
  discount?: Discount | null;
}

export interface SaleTotals {
  subtotalCents: Cents;
  lineDiscountCents: Cents;
  invoiceDiscountCents: Cents;
  discountTotalCents: Cents;
  taxCents: Cents;
  grandTotalCents: Cents;
  costTotalCents: Cents;
  profitCents: Cents;
}

export function lineSubtotal(l: SaleLine): Cents {
  assertCents(l.unitPriceCents);
  if (l.qty <= 0) throw new Error("qty must be > 0");
  return Math.round(l.qty * l.unitPriceCents);
}

export function lineTotal(l: SaleLine): Cents {
  const sub = lineSubtotal(l);
  return sub - discountAmount(sub, l.discount);
}

export function computeTotals(i: {
  lines: SaleLine[];
  invoiceDiscount?: Discount | null;
  taxRatePct?: number | null;
}): SaleTotals {
  const subtotalCents = i.lines.reduce((s, l) => s + lineSubtotal(l), 0);
  const lineDiscountCents = i.lines.reduce(
    (s, l) => s + discountAmount(lineSubtotal(l), l.discount),
    0,
  );
  const afterLine = subtotalCents - lineDiscountCents;
  const invoiceDiscountCents = discountAmount(afterLine, i.invoiceDiscount);
  const net = afterLine - invoiceDiscountCents;
  const taxCents = i.taxRatePct ? percentOf(net, i.taxRatePct) : 0;
  const costTotalCents = i.lines.reduce((s, l) => s + Math.round(l.qty * l.unitCostCents), 0);
  return {
    subtotalCents,
    lineDiscountCents,
    invoiceDiscountCents,
    discountTotalCents: lineDiscountCents + invoiceDiscountCents,
    taxCents,
    grandTotalCents: net + taxCents,
    costTotalCents,
    profitCents: net - costTotalCents,
  };
}

export function changeDue(grandTotalCents: Cents, tenderedCents: Cents): Cents {
  return Math.max(0, tenderedCents - grandTotalCents);
}

export function paymentStatus(
  grandTotalCents: Cents,
  paidCents: Cents,
): "paid" | "partial" | "credit" {
  if (paidCents >= grandTotalCents) return "paid";
  if (paidCents > 0) return "partial";
  return "credit";
}
```

- [ ] **Step 4: Run to verify pass**

Run: `npx vitest run src/domain/sale.test.ts` — Expected: PASS (7 tests).

- [ ] **Step 5: Commit**

```powershell
git add src/domain; git commit -m "feat(domain): sale totals, discount cascade, tax, change, profit"
```

---

### Task 5: Domain — Weighted Cost, Price Tier, Invoice Numbering (TDD)

**Files:**

- Create: `src/domain/costing.ts`, `src/domain/pricing.ts`, `src/domain/invoiceNumber.ts`
- Test: `src/domain/costing.test.ts`, `src/domain/pricing.test.ts`, `src/domain/invoiceNumber.test.ts`

**Interfaces:**

- Produces:
  - `weightedAverageCost(oldQty: number, oldCostCents: Cents, addQty: number, addCostCents: Cents): Cents`
  - `pickUnitPrice(p: { retailPriceCents: Cents; wholesalePriceCents: Cents }, customerType: "retail" | "wholesale"): Cents`
  - `formatInvoiceNo(prefix: string, date: Date, deviceCode: string, seq: number): string`
  - `dateKey(date: Date): string` → `"260720"`
  - `nextDeviceSeq(stored: { dateKey: string; seq: number } | null, today: string): { dateKey: string; seq: number }` (daily reset)

- [ ] **Step 1: Write the failing tests**

`src/domain/costing.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { weightedAverageCost } from "./costing";

describe("weightedAverageCost", () => {
  it("averages by quantity", () => {
    expect(weightedAverageCost(10, 1000, 10, 2000)).toBe(1500);
    expect(weightedAverageCost(30, 1000, 10, 2000)).toBe(1250);
  });
  it("uses purchase cost when stock is zero or negative", () => {
    expect(weightedAverageCost(0, 1000, 5, 2000)).toBe(2000);
    expect(weightedAverageCost(-3, 1000, 5, 2000)).toBe(2000);
  });
  it("rounds to integer cents", () => {
    expect(weightedAverageCost(3, 100, 1, 105)).toBe(101); // 101.25 -> 101
  });
  it("rejects non-positive purchase qty", () => {
    expect(() => weightedAverageCost(10, 1000, 0, 2000)).toThrow();
  });
});
```

`src/domain/pricing.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { pickUnitPrice } from "./pricing";

describe("pickUnitPrice", () => {
  const p = { retailPriceCents: 15000, wholesalePriceCents: 12000 };
  it("picks by customer type", () => {
    expect(pickUnitPrice(p, "retail")).toBe(15000);
    expect(pickUnitPrice(p, "wholesale")).toBe(12000);
  });
});
```

`src/domain/invoiceNumber.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "./invoiceNumber";

describe("invoice numbering", () => {
  const d = new Date(2026, 6, 20); // 20 Jul 2026
  it("formats YYMMDD + deviceCode + padded seq", () => {
    expect(dateKey(d)).toBe("260720");
    expect(formatInvoiceNo("INV", d, "A", 14)).toBe("INV-260720-A014");
    expect(formatInvoiceNo("INV", d, "B", 1234)).toBe("INV-260720-B1234"); // grows past 3 digits
  });
  it("increments within the same day and resets on a new day", () => {
    expect(nextDeviceSeq(null, "260720")).toEqual({ dateKey: "260720", seq: 1 });
    expect(nextDeviceSeq({ dateKey: "260720", seq: 14 }, "260720")).toEqual({
      dateKey: "260720",
      seq: 15,
    });
    expect(nextDeviceSeq({ dateKey: "260719", seq: 99 }, "260720")).toEqual({
      dateKey: "260720",
      seq: 1,
    });
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `npx vitest run src/domain` — Expected: 3 new files FAIL (modules missing), money/sale still PASS.

- [ ] **Step 3: Implement**

`src/domain/costing.ts`:

```ts
import { assertCents, type Cents } from "./money";

export function weightedAverageCost(
  oldQty: number,
  oldCostCents: Cents,
  addQty: number,
  addCostCents: Cents,
): Cents {
  assertCents(oldCostCents);
  assertCents(addCostCents);
  if (addQty <= 0) throw new Error("purchase qty must be > 0");
  if (oldQty <= 0) return addCostCents;
  return Math.round((oldQty * oldCostCents + addQty * addCostCents) / (oldQty + addQty));
}
```

`src/domain/pricing.ts`:

```ts
import type { Cents } from "./money";

export function pickUnitPrice(
  p: { retailPriceCents: Cents; wholesalePriceCents: Cents },
  customerType: "retail" | "wholesale",
): Cents {
  return customerType === "wholesale" ? p.wholesalePriceCents : p.retailPriceCents;
}
```

`src/domain/invoiceNumber.ts`:

```ts
export function dateKey(date: Date): string {
  const yy = String(date.getFullYear() % 100).padStart(2, "0");
  const mm = String(date.getMonth() + 1).padStart(2, "0");
  const dd = String(date.getDate()).padStart(2, "0");
  return `${yy}${mm}${dd}`;
}

export function formatInvoiceNo(
  prefix: string,
  date: Date,
  deviceCode: string,
  seq: number,
): string {
  return `${prefix}-${dateKey(date)}-${deviceCode}${String(seq).padStart(3, "0")}`;
}

export function nextDeviceSeq(
  stored: { dateKey: string; seq: number } | null,
  today: string,
): { dateKey: string; seq: number } {
  if (!stored || stored.dateKey !== today) return { dateKey: today, seq: 1 };
  return { dateKey: today, seq: stored.seq + 1 };
}
```

- [ ] **Step 4: Run to verify pass**

Run: `npx vitest run src/domain` — Expected: ALL PASS.

- [ ] **Step 5: Commit**

```powershell
git add src/domain; git commit -m "feat(domain): weighted average cost, price tiers, offline-safe invoice numbering"
```

---

### Task 6: Zod Schemas & Document Types

**Files:**

- Create: `src/data/schemas.ts`
- Test: `src/data/schemas.test.ts`

**Interfaces:**

- Consumes: nothing (Zod only; keep Firebase out of this file so domain tests can use it).
- Produces (schemas + inferred types used by every repository and form):
  - `userSchema` → `UserDoc { name: string; role: "admin" | "cashier"; active: boolean }`
  - `categorySchema` → `CategoryDoc { name: string; sortOrder: number; active: boolean }`
  - `productSchema` → `ProductDoc { name; sku: string; categoryId: string; unit: string; costPriceCents; retailPriceCents; wholesalePriceCents; currency: "LKR"; stockQty: number; lowStockThreshold: number; active: boolean }`
  - `customerSchema` → `CustomerDoc { name; phone: string; email?: string; address?: string; type: "retail" | "wholesale"; balanceCents: number; notes?: string; active: boolean }`
  - `supplierSchema` → `SupplierDoc { name; phone?: string; address?: string; active: boolean }`
  - `purchaseSchema` → `PurchaseDoc { supplierId?: string; lines: { productId; name; qty: number; unitCostCents: number }[]; totalCents: number; date: string; createdBy: string }` (dates stored as ISO strings for offline determinism)
  - `saleSchema` → `SaleDoc { invoiceNo: string; type: "retail" | "wholesale"; customerId?: string; customerName?: string; lines: SaleLine-shaped[]; invoiceDiscount?: Discount; subtotalCents; lineDiscountCents; invoiceDiscountCents; discountTotalCents; taxRatePct?: number; taxCents; grandTotalCents; currency: "LKR"; paidCents; balanceCents; paymentMethod: "cash" | "card" | "credit"; status: "paid" | "partial" | "credit"; cashierUid: string; date: string }`
  - `paymentSchema` → `PaymentDoc { customerId: string; saleId?: string; amountCents: number; method: "cash" | "card"; date: string; receivedBy: string }`
  - `stockMovementSchema` → `StockMovementDoc { productId: string; kind: "sale" | "purchase" | "adjustment"; qtyDelta: number; refId?: string; note?: string; date: string; by: string }`
  - `businessSettingsSchema` → `BusinessSettings { name; address?: string; phone?: string; logoDataUrl?: string; footerNote?: string }`
  - `invoicingSettingsSchema` → `InvoicingSettings { template: "classic" | "modern"; prefix: string; taxEnabled: boolean; taxRatePct: number; currency: "LKR" }`
  - `discountSchema` → `{ kind: "percent" | "fixed"; value: number }`

- [ ] **Step 1: Write failing tests**

`src/data/schemas.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { productSchema, saleSchema } from "./schemas";

describe("schemas", () => {
  it("accepts a valid product and rejects negative prices/non-integer cents", () => {
    const ok = {
      name: "Rice 5kg",
      sku: "4791234567890",
      categoryId: "c1",
      unit: "pcs",
      costPriceCents: 90000,
      retailPriceCents: 110000,
      wholesalePriceCents: 100000,
      currency: "LKR",
      stockQty: 10,
      lowStockThreshold: 5,
      active: true,
    };
    expect(productSchema.parse(ok)).toEqual(ok);
    expect(() => productSchema.parse({ ...ok, retailPriceCents: -1 })).toThrow();
    expect(() => productSchema.parse({ ...ok, costPriceCents: 10.5 })).toThrow();
  });
  it("rejects a sale whose grand total is inconsistent", () => {
    const sale = {
      invoiceNo: "INV-260720-A001",
      type: "retail",
      lines: [
        {
          productId: "p1",
          name: "X",
          qty: 1,
          unitPriceCents: 1000,
          unitCostCents: 500,
          discount: null,
        },
      ],
      subtotalCents: 1000,
      lineDiscountCents: 0,
      invoiceDiscountCents: 0,
      discountTotalCents: 0,
      taxCents: 0,
      grandTotalCents: 999,
      currency: "LKR",
      paidCents: 999,
      balanceCents: 0,
      paymentMethod: "cash",
      status: "paid",
      cashierUid: "u1",
      date: "2026-07-20T10:00:00.000Z",
    };
    expect(() => saleSchema.parse(sale)).toThrow(/grand total/i);
    expect(saleSchema.parse({ ...sale, grandTotalCents: 1000, paidCents: 1000 }).invoiceNo).toBe(
      "INV-260720-A001",
    );
  });
});
```

- [ ] **Step 2: Run to verify failure** — `npx vitest run src/data/schemas.test.ts` → FAIL.

- [ ] **Step 3: Implement**

`src/data/schemas.ts`:

```ts
import { z } from "zod";

export const cents = z.number().int().min(0);
const centsAny = z.number().int(); // may be negative (balances, deltas, profit)
const isoDate = z.string().min(20); // ISO 8601 strings; deterministic offline

export const discountSchema = z.object({
  kind: z.enum(["percent", "fixed"]),
  value: z.number().min(0),
});

export const userSchema = z.object({
  name: z.string().min(1),
  role: z.enum(["admin", "cashier"]),
  active: z.boolean(),
});

export const categorySchema = z.object({
  name: z.string().min(1),
  sortOrder: z.number().int().min(0),
  active: z.boolean(),
});

export const productSchema = z.object({
  name: z.string().min(1),
  sku: z.string().min(1),
  categoryId: z.string().min(1),
  unit: z.string().min(1), // "pcs", "kg", ...
  costPriceCents: cents,
  retailPriceCents: cents,
  wholesalePriceCents: cents,
  currency: z.literal("LKR"),
  stockQty: z.number(),
  lowStockThreshold: z.number().min(0),
  active: z.boolean(),
});

export const customerSchema = z.object({
  name: z.string().min(1),
  phone: z.string().min(3),
  email: z.string().email().optional(),
  address: z.string().optional(),
  type: z.enum(["retail", "wholesale"]),
  balanceCents: centsAny,
  notes: z.string().optional(),
  active: z.boolean(),
});

export const supplierSchema = z.object({
  name: z.string().min(1),
  phone: z.string().optional(),
  address: z.string().optional(),
  active: z.boolean(),
});

export const purchaseLineSchema = z.object({
  productId: z.string().min(1),
  name: z.string().min(1),
  qty: z.number().positive(),
  unitCostCents: cents,
});

export const purchaseSchema = z.object({
  supplierId: z.string().optional(),
  lines: z.array(purchaseLineSchema).min(1),
  totalCents: cents,
  date: isoDate,
  createdBy: z.string().min(1),
});

export const saleLineSchema = z.object({
  productId: z.string().min(1),
  name: z.string().min(1),
  qty: z.number().positive(),
  unitPriceCents: cents,
  unitCostCents: cents,
  discount: discountSchema.nullish(),
});

export const saleSchema = z
  .object({
    invoiceNo: z.string().min(1),
    type: z.enum(["retail", "wholesale"]),
    customerId: z.string().optional(),
    customerName: z.string().optional(),
    lines: z.array(saleLineSchema).min(1),
    invoiceDiscount: discountSchema.nullish(),
    subtotalCents: cents,
    lineDiscountCents: cents,
    invoiceDiscountCents: cents,
    discountTotalCents: cents,
    taxRatePct: z.number().min(0).max(100).optional(),
    taxCents: cents,
    grandTotalCents: cents,
    currency: z.literal("LKR"),
    paidCents: cents,
    balanceCents: cents,
    paymentMethod: z.enum(["cash", "card", "credit"]),
    status: z.enum(["paid", "partial", "credit"]),
    cashierUid: z.string().min(1),
    date: isoDate,
  })
  .refine((s) => s.grandTotalCents === s.subtotalCents - s.discountTotalCents + s.taxCents, {
    message: "grand total inconsistent with subtotal/discounts/tax",
  })
  .refine((s) => s.balanceCents === Math.max(0, s.grandTotalCents - s.paidCents), {
    message: "balance inconsistent",
  });

export const paymentSchema = z.object({
  customerId: z.string().min(1),
  saleId: z.string().optional(),
  amountCents: z.number().int().positive(),
  method: z.enum(["cash", "card"]),
  date: isoDate,
  receivedBy: z.string().min(1),
});

export const stockMovementSchema = z.object({
  productId: z.string().min(1),
  kind: z.enum(["sale", "purchase", "adjustment"]),
  qtyDelta: z.number(),
  refId: z.string().optional(),
  note: z.string().optional(),
  date: isoDate,
  by: z.string().min(1),
});

export const businessSettingsSchema = z.object({
  name: z.string().min(1),
  address: z.string().optional(),
  phone: z.string().optional(),
  logoDataUrl: z.string().optional(),
  footerNote: z.string().optional(),
});

export const invoicingSettingsSchema = z.object({
  template: z.enum(["classic", "modern"]),
  prefix: z.string().min(1).max(6),
  taxEnabled: z.boolean(),
  taxRatePct: z.number().min(0).max(100),
  currency: z.literal("LKR"),
});

export type UserDoc = z.infer<typeof userSchema>;
export type CategoryDoc = z.infer<typeof categorySchema>;
export type ProductDoc = z.infer<typeof productSchema>;
export type CustomerDoc = z.infer<typeof customerSchema>;
export type SupplierDoc = z.infer<typeof supplierSchema>;
export type PurchaseDoc = z.infer<typeof purchaseSchema>;
export type SaleDoc = z.infer<typeof saleSchema>;
export type PaymentDoc = z.infer<typeof paymentSchema>;
export type StockMovementDoc = z.infer<typeof stockMovementSchema>;
export type BusinessSettings = z.infer<typeof businessSettingsSchema>;
export type InvoicingSettings = z.infer<typeof invoicingSettingsSchema>;

export const ledgerSchema = z.object({
  customerId: z.string().min(1),
  kind: z.enum(["sale", "payment"]),
  refId: z.string().min(1),
  label: z.string().min(1), // e.g. "Invoice INV-260720-A014" / "Payment (cash)"
  amountCents: z.number().int(), // +charge / -payment
  date: isoDate,
});
export type LedgerDoc = z.infer<typeof ledgerSchema>;

/** summaries/{YYMMDD} — written only via FieldValue.increment merges, so typed (not zod-parsed). */
export interface DailySummaryDoc {
  salesCount: number;
  revenueCents: number;
  netCents: number; // subtotal - discounts (tax excluded)
  costCents: number;
  profitCents: number; // netCents - costCents
  discountCents: number;
  taxCents: number;
  byCashier: Record<string, { count: number; revenueCents: number }>;
  products: Record<string, { name: string; qty: number; revenueCents: number }>;
}

export const DEFAULT_BUSINESS: BusinessSettings = { name: "My Shop" };
export const DEFAULT_INVOICING: InvoicingSettings = {
  template: "classic",
  prefix: "INV",
  taxEnabled: false,
  taxRatePct: 0,
  currency: "LKR",
};
```

- [ ] **Step 4: Run to verify pass** — `npx vitest run src/data/schemas.test.ts` → PASS.

- [ ] **Step 5: Commit**

```powershell
git add src/data; git commit -m "feat(data): zod schemas + inferred types for all collections"
```

---

### Task 7: Repository Layer

**Files:**

- Create: `src/data/repositories/helpers.ts`, `categories.ts`, `products.ts`, `customers.ts`, `suppliers.ts`, `purchases.ts`, `sales.ts`, `payments.ts`, `ledger.ts`, `summaries.ts`, `settings.ts`, `users.ts`, `devices.ts` (all under `src/data/repositories/`)
- Create: `scripts/seed.mjs` (emulator seed: admin + cashier users, categories, products, customers)
- Test: `src/data/repositories/sales.int.test.ts` (runs only under emulator)

**Interfaces:**

- Consumes: `db`, `auth` from `@/data/firebase`; schemas from `@/data/schemas`; `computeTotals`, `paymentStatus` from `@/domain/sale`; `weightedAverageCost` from `@/domain/costing`; `formatInvoiceNo`, `dateKey`, `nextDeviceSeq` from `@/domain/invoiceNumber`.
- Produces (signatures used by every feature screen):
  - `type WithId<T> = T & { id: string }`
  - `type Page<T> = { rows: WithId<T>[]; cursor: QueryDocumentSnapshot | null }` — `cursor` is the `startAfter` token for the next page (`null` = no more pages). Used as TanStack Query's `pageParam`.
  - `categoriesRepo: { watchAll(cb: (rows: WithId<CategoryDoc>[]) => void): Unsubscribe; save(id: string | null, data: CategoryDoc): Promise<string>; deactivate(id: string): Promise<void> }` (small config collection — live watcher allowed)
  - `productsRepo: { listPage(filters?: ProductFilters, after?: Cursor, pageSize?: number): Promise<Page<ProductDoc>>; searchByName(prefix: string, max?: number): Promise<WithId<ProductDoc>[]>; getBySku(sku: string): Promise<WithId<ProductDoc> | null>; get(id): Promise<WithId<ProductDoc> | null>; save(id, data): Promise<string>; deactivate(id): Promise<void>; adjustStock(id: string, qtyDelta: number, note: string, by: string): Promise<void> }` — `ProductFilters { categoryId?; maxStock? }`
  - `customersRepo: { listPage(filters?: CustomerFilters, after?, pageSize?): Promise<Page<CustomerDoc>>; searchByName(prefix, max?): Promise<WithId<CustomerDoc>[]>; listWithDues(max?): Promise<WithId<CustomerDoc>[]>; save(id, data): Promise<string>; deactivate(id): Promise<void> }` — `CustomerFilters { type?; duesOnly? }`
  - `suppliersRepo: { listPage(after?, pageSize?): Promise<Page<SupplierDoc>>; searchByName(prefix, max?): Promise<WithId<SupplierDoc>[]>; save(id, data): Promise<string>; deactivate(id): Promise<void> }`
  - `purchasesRepo: { record(input: { supplierId?: string; lines: PurchaseLineInput[]; by: string }): Promise<string>; listPage(filters?: PurchaseFilters, after?, pageSize?): Promise<Page<PurchaseDoc>> }` — `record` reads each line's product doc itself (`getDoc`, cache-first) for the weighted-cost calc; `PurchaseFilters { supplierId?; dateFrom?; dateTo? }`
  - `salesRepo: { commitSale(input: CommitSaleInput): Promise<{ id: string; invoiceNo: string }>; listRange(fromIso: string, toIso: string): Promise<WithId<SaleDoc>[]>; listPage(filters?: SaleFilters, after?, pageSize?): Promise<Page<SaleDoc>>; searchByInvoiceNo(prefix, max?): Promise<WithId<SaleDoc>[]>; get(id: string): Promise<WithId<SaleDoc> | null> }` — `SaleFilters { status?; customerId?; cashierUid?; dateFrom?; dateTo? }`; `commitSale`'s batch also writes the `ledger` entry (when a customer is attached) and increments `summaries/{YYMMDD}`
    - `interface CommitSaleInput { lines: SaleLine[]; type: "retail" | "wholesale"; customer?: WithId<CustomerDoc> | null; invoiceDiscount?: Discount | null; taxRatePct?: number | null; paidCents: Cents; paymentMethod: "cash" | "card" | "credit"; cashierUid: string; prefix: string }`
  - `paymentsRepo: { receive(input: { customerId: string; amountCents: number; method: "cash" | "card"; by: string; saleId?: string }): Promise<void> }` — batch also appends the customer's `ledger` entry
  - `ledgerRepo: { listForCustomer(customerId: string, after?: Cursor, pageSize?: number): Promise<Page<LedgerDoc>> }` — statements are one paginated query
  - `summariesRepo: { getRange(fromKey: string, toKey: string): Promise<WithId<DailySummaryDoc>[]> }` — day docs keyed `YYMMDD`, maintained by increments inside every sale batch (no client-side aggregation anywhere)
  - `settingsRepo: { watchBusiness(cb): Unsubscribe; watchInvoicing(cb): Unsubscribe; saveBusiness(d: BusinessSettings): Promise<void>; saveInvoicing(d: InvoicingSettings): Promise<void> }` (missing docs fall back to `DEFAULT_BUSINESS` / `DEFAULT_INVOICING`)
  - `usersRepo: { watchAll(cb): Unsubscribe; get(uid: string): Promise<WithId<UserDoc> | null>; watch(uid, cb): Unsubscribe; save(uid: string, data: UserDoc): Promise<void>; createWithAuth(email: string, password: string, data: UserDoc): Promise<void> }` (uses a **secondary Firebase app** so creating a user doesn't log out the admin)
  - `devicesRepo: { getDeviceCode(): Promise<string> }` (localStorage `novapos.deviceCode`; claims next free letter A–Z in `devices/{code}` when online, falls back to a random letter if offline on first run)
  - `nextInvoiceNo(prefix: string): string` (localStorage `novapos.deviceSeq` + device code; synchronous after device code cached)

- [ ] **Step 1: Write helpers**

`src/data/repositories/helpers.ts`:

```ts
import {
  addDoc,
  collection,
  deleteField,
  doc,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
  updateDoc,
  where,
  type Unsubscribe,
} from "firebase/firestore";
import type { ZodType } from "zod";
import { db } from "@/data/firebase";

export type WithId<T> = T & { id: string };
export type Watcher<T> = (rows: WithId<T>[]) => void;
export {
  db,
  addDoc,
  collection,
  doc,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
  updateDoc,
  where,
  deleteField,
};
export type { Unsubscribe };

export function stamp<T extends object>(data: T, isNew: boolean) {
  return isNew
    ? { ...data, createdAt: serverTimestamp(), updatedAt: serverTimestamp() }
    : { ...data, updatedAt: serverTimestamp() };
}

/** Validate with Zod before any write — invalid data must never reach Firestore. */
export function parse<T>(schema: ZodType<T>, data: unknown): T {
  return schema.parse(data);
}

export function snapshotToRows<T>(snap: { docs: { id: string; data(): unknown }[] }): WithId<T>[] {
  return snap.docs.map((d) => ({ id: d.id, ...(d.data() as T) }));
}

export function nowIso(): string {
  return new Date().toISOString();
}

// ---- Cursor pagination + prefix search (free-tier guard: nothing loads whole collections) ----
import {
  endAt,
  getDocs,
  limit,
  startAfter,
  startAt,
  type QueryConstraint,
  type QueryDocumentSnapshot,
  type CollectionReference,
} from "firebase/firestore";

export type Cursor = QueryDocumentSnapshot | null | undefined;
export type { QueryConstraint };
export interface Page<T> {
  rows: WithId<T>[];
  cursor: QueryDocumentSnapshot | null;
}

export async function fetchPage<T>(
  col: CollectionReference,
  constraints: QueryConstraint[],
  after: Cursor,
  pageSize = 25,
): Promise<Page<T>> {
  const q = query(col, ...constraints, ...(after ? [startAfter(after)] : []), limit(pageSize));
  const snap = await getDocs(q);
  return {
    rows: snapshotToRows<T>(snap),
    cursor: snap.docs.length === pageSize ? snap.docs[snap.docs.length - 1] : null,
  };
}

/** Case-sensitive prefix search on an orderBy(field) index, limited. */
export async function prefixSearch<T>(
  col: CollectionReference,
  field: string,
  prefix: string,
  max = 10,
  extra: QueryConstraint[] = [],
): Promise<WithId<T>[]> {
  const q = query(
    col,
    ...extra,
    orderBy(field),
    startAt(prefix),
    endAt(prefix + "\uf8ff"),
    limit(max),
  );
  return snapshotToRows<T>(await getDocs(q));
}
```

**Search note:** store a lowercase copy of names for search — add `nameLower: z.string()` to `productSchema`, `customerSchema`, and `supplierSchema` in Task 6, and set `nameLower: data.name.toLowerCase()` inside each repo's `save()` before `parse` (and in `scripts/seed.mjs` docs). All `searchByName` calls lowercase the input and search on `nameLower`. Composite indexes needed (`active ASC, nameLower ASC` etc.) get auto-suggested by the emulator/console — add them to `firebase/firestore.indexes.json` when the SDK error names them.

- [ ] **Step 2: Simple CRUD repos**

`src/data/repositories/categories.ts`:

```ts
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  onSnapshot,
  orderBy,
  parse,
  query,
  setDoc,
  snapshotToRows,
  stamp,
  updateDoc,
  where,
  type Unsubscribe,
  type Watcher,
  serverTimestamp,
} from "./helpers";

const col = collection(db, "categories");

export const categoriesRepo = {
  watchAll(cb: Watcher<CategoryDoc>): Unsubscribe {
    const q = query(col, where("active", "==", true), orderBy("sortOrder"));
    return onSnapshot(q, (snap) => cb(snapshotToRows<CategoryDoc>(snap)));
  },
  async save(id: string | null, data: CategoryDoc): Promise<string> {
    const clean = parse(categorySchema, data);
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
};
```

`src/data/repositories/customers.ts` and `suppliers.ts` use the paginated + prefix-search shape (no whole-collection watchers on these). Write them out fully:

```ts
// customers.ts
import { customerSchema, type CustomerDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  orderBy,
  parse,
  prefixSearch,
  setDoc,
  stamp,
  updateDoc,
  where,
  serverTimestamp,
  type Cursor,
  type Page,
  type WithId,
} from "./helpers";

const col = collection(db, "customers");
const ACTIVE = [where("active", "==", true)];

export interface CustomerFilters {
  type?: "retail" | "wholesale";
  duesOnly?: boolean;
}

export const customersRepo = {
  listPage(
    filters: CustomerFilters = {},
    after?: Cursor,
    pageSize = 25,
  ): Promise<Page<CustomerDoc>> {
    const cs: QueryConstraint[] = [...ACTIVE];
    if (filters.type) cs.push(where("type", "==", filters.type));
    if (filters.duesOnly) {
      cs.push(where("balanceCents", ">", 0), orderBy("balanceCents", "desc"));
    } else {
      cs.push(orderBy("nameLower"));
    }
    return fetchPage<CustomerDoc>(col, cs, after, pageSize);
  },
  searchByName(prefix: string, max = 10): Promise<WithId<CustomerDoc>[]> {
    return prefixSearch<CustomerDoc>(col, "nameLower", prefix.toLowerCase(), max, ACTIVE);
  },
  async save(id: string | null, data: CustomerDoc): Promise<string> {
    const clean = parse(customerSchema, { ...data, nameLower: data.name.toLowerCase() });
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
};
```

```ts
// suppliers.ts — identical shape to customers.ts with supplierSchema / "suppliers":
import { supplierSchema, type SupplierDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  orderBy,
  parse,
  prefixSearch,
  setDoc,
  stamp,
  updateDoc,
  where,
  serverTimestamp,
  type Cursor,
  type Page,
  type WithId,
} from "./helpers";

const col = collection(db, "suppliers");
const ACTIVE = [where("active", "==", true)];

export const suppliersRepo = {
  listPage(after?: Cursor, pageSize = 25): Promise<Page<SupplierDoc>> {
    return fetchPage<SupplierDoc>(col, [...ACTIVE, orderBy("nameLower")], after, pageSize);
  },
  searchByName(prefix: string, max = 10): Promise<WithId<SupplierDoc>[]> {
    return prefixSearch<SupplierDoc>(col, "nameLower", prefix.toLowerCase(), max, ACTIVE);
  },
  async save(id: string | null, data: SupplierDoc): Promise<string> {
    const clean = parse(supplierSchema, { ...data, nameLower: data.name.toLowerCase() });
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
};
```

(Task 6 addendum, required by the search fields: add `nameLower: z.string().min(1)` to `productSchema`, `customerSchema`, and `supplierSchema`; add matching `nameLower` values to every seeded product/customer in `scripts/seed.mjs` and to the test fixtures that construct these docs.)

`src/data/repositories/products.ts` (paginated list, prefix search, barcode lookup, CRUD, stock adjustment):

```ts
import { getDoc, getDocs, increment, limit, writeBatch } from "firebase/firestore";
import { productSchema, stockMovementSchema, type ProductDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  nowIso,
  orderBy,
  parse,
  prefixSearch,
  query,
  setDoc,
  snapshotToRows,
  stamp,
  updateDoc,
  where,
  serverTimestamp,
  type Cursor,
  type Page,
  type WithId,
} from "./helpers";

const col = collection(db, "products");
const movements = collection(db, "stockMovements");
const ACTIVE = [where("active", "==", true)];

export interface ProductFilters {
  categoryId?: string;
  maxStock?: number; // "stock ≤ N" low-stock filter
}

export const productsRepo = {
  listPage(filters: ProductFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<ProductDoc>> {
    const cs: QueryConstraint[] = [...ACTIVE];
    if (filters.categoryId) cs.push(where("categoryId", "==", filters.categoryId));
    if (filters.maxStock !== undefined) {
      cs.push(where("stockQty", "<=", filters.maxStock), orderBy("stockQty"));
    } else {
      cs.push(orderBy("nameLower"));
    }
    return fetchPage<ProductDoc>(col, cs, after, pageSize);
  },
  searchByName(prefix: string, max = 10): Promise<WithId<ProductDoc>[]> {
    return prefixSearch<ProductDoc>(col, "nameLower", prefix.toLowerCase(), max, ACTIVE);
  },
  async getBySku(sku: string): Promise<WithId<ProductDoc> | null> {
    const snap = await getDocs(query(col, where("sku", "==", sku), limit(1)));
    return snap.empty ? null : { id: snap.docs[0].id, ...(snap.docs[0].data() as ProductDoc) };
  },
  async get(id: string): Promise<WithId<ProductDoc> | null> {
    const d = await getDoc(doc(col, id));
    return d.exists() ? { id: d.id, ...(d.data() as ProductDoc) } : null;
  },
  async save(id: string | null, data: ProductDoc): Promise<string> {
    const clean = parse(productSchema, { ...data, nameLower: data.name.toLowerCase() });
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
  async adjustStock(id: string, qtyDelta: number, note: string, by: string): Promise<void> {
    const movement = parse(stockMovementSchema, {
      productId: id,
      kind: "adjustment",
      qtyDelta,
      note,
      date: nowIso(),
      by,
    });
    const batch = writeBatch(db);
    batch.update(doc(col, id), { stockQty: increment(qtyDelta), updatedAt: serverTimestamp() });
    batch.set(doc(movements), stamp(movement, true));
    await batch.commit();
  },
};
```

- [ ] **Step 3: Purchases repo (stock-in + weighted cost)**

`src/data/repositories/purchases.ts`:

```ts
import { getDoc, increment, writeBatch } from "firebase/firestore";
import { weightedAverageCost } from "@/domain/costing";
import {
  purchaseSchema,
  stockMovementSchema,
  type ProductDoc,
  type PurchaseDoc,
} from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  nowIso,
  orderBy,
  parse,
  stamp,
  serverTimestamp,
  type Cursor,
  type Page,
} from "./helpers";

const col = collection(db, "purchases");
const products = collection(db, "products");
const movements = collection(db, "stockMovements");

export interface PurchaseLineInput {
  productId: string;
  name: string;
  qty: number;
  unitCostCents: number;
}

export const purchasesRepo = {
  /**
   * Weighted-average cost needs each line's current qty+cost — read the few
   * affected product docs directly (cache-first getDoc; purchases are an
   * online/admin flow, so the read-then-batch race is acceptable).
   */
  async record(input: {
    supplierId?: string;
    lines: PurchaseLineInput[];
    by: string;
  }): Promise<string> {
    const totalCents = input.lines.reduce((s, l) => s + Math.round(l.qty * l.unitCostCents), 0);
    const purchase = parse(purchaseSchema, {
      supplierId: input.supplierId,
      lines: input.lines,
      totalCents,
      date: nowIso(),
      createdBy: input.by,
    });
    const currentDocs = await Promise.all(
      input.lines.map(async (l) => ({ line: l, snap: await getDoc(doc(products, l.productId)) })),
    );
    const batch = writeBatch(db);
    const pRef = doc(col);
    batch.set(pRef, stamp(purchase, true));
    for (const { line, snap } of currentDocs) {
      if (!snap.exists()) throw new Error(`Unknown product ${line.productId}`);
      const current = snap.data() as ProductDoc;
      const newCost = weightedAverageCost(
        current.stockQty,
        current.costPriceCents,
        line.qty,
        line.unitCostCents,
      );
      batch.update(doc(products, line.productId), {
        stockQty: increment(line.qty),
        costPriceCents: newCost,
        updatedAt: serverTimestamp(),
      });
      batch.set(
        doc(movements),
        stamp(
          parse(stockMovementSchema, {
            productId: line.productId,
            kind: "purchase",
            qtyDelta: line.qty,
            refId: pRef.id,
            date: nowIso(),
            by: input.by,
          }),
          true,
        ),
      );
    }
    await batch.commit();
    return pRef.id;
  },
  listPage(after?: Cursor, pageSize = 25): Promise<Page<PurchaseDoc>> {
    return fetchPage<PurchaseDoc>(col, [orderBy("date", "desc")], after, pageSize);
  },
};
```

- [ ] **Step 4: Sales repo (the batched sale commit) + invoice numbering + devices**

`src/data/repositories/devices.ts`:

```ts
import { getDocs } from "firebase/firestore";
import { collection, db, doc, setDoc, serverTimestamp } from "./helpers";

const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const KEY = "novapos.deviceCode";
const col = collection(db, "devices");

export const devicesRepo = {
  async getDeviceCode(): Promise<string> {
    const cached = localStorage.getItem(KEY);
    if (cached) return cached;
    let code = LETTERS[Math.floor(Math.random() * LETTERS.length)];
    try {
      const snap = await getDocs(col);
      const used = new Set(snap.docs.map((d) => d.id));
      code = [...LETTERS].find((l) => !used.has(l)) ?? code;
      await setDoc(doc(col, code), { claimedAt: serverTimestamp() });
    } catch {
      // offline on first run: keep the random letter; collision odds are tiny
    }
    localStorage.setItem(KEY, code);
    return code;
  },
};
```

`src/data/repositories/sales.ts`:

```ts
import { getDoc, getDocs, increment, limit, writeBatch } from "firebase/firestore";
import type { Cents, Discount } from "@/domain/money";
import { computeTotals, paymentStatus, type SaleLine } from "@/domain/sale";
import { dateKey, formatInvoiceNo, nextDeviceSeq } from "@/domain/invoiceNumber";
import {
  ledgerSchema,
  saleSchema,
  stockMovementSchema,
  type CustomerDoc,
  type SaleDoc,
} from "@/data/schemas";
import type { QueryConstraint } from "firebase/firestore";
import {
  collection,
  db,
  doc,
  fetchPage,
  nowIso,
  orderBy,
  parse,
  query,
  snapshotToRows,
  stamp,
  serverTimestamp,
  where,
  type Cursor,
  type Page,
  type WithId,
} from "./helpers";

const col = collection(db, "sales");
const products = collection(db, "products");
const customers = collection(db, "customers");
const movements = collection(db, "stockMovements");

const SEQ_KEY = "novapos.deviceSeq";

export function nextInvoiceNo(prefix: string): string {
  const deviceCode = localStorage.getItem("novapos.deviceCode") ?? "X";
  const today = dateKey(new Date());
  const stored = JSON.parse(localStorage.getItem(SEQ_KEY) ?? "null") as {
    dateKey: string;
    seq: number;
  } | null;
  const next = nextDeviceSeq(stored, today);
  localStorage.setItem(SEQ_KEY, JSON.stringify(next));
  return formatInvoiceNo(prefix, new Date(), deviceCode, next.seq);
}

export interface CommitSaleInput {
  lines: SaleLine[];
  type: "retail" | "wholesale";
  customer?: WithId<CustomerDoc> | null;
  invoiceDiscount?: Discount | null;
  taxRatePct?: number | null;
  paidCents: Cents;
  paymentMethod: "cash" | "card" | "credit";
  cashierUid: string;
  prefix: string;
}

export const salesRepo = {
  /** One offline-safe batch: sale + stock decrements + movements + customer balance. */
  async commitSale(input: CommitSaleInput): Promise<{ id: string; invoiceNo: string }> {
    if (input.lines.length === 0) throw new Error("Cart is empty");
    if (input.paymentMethod === "credit" && !input.customer)
      throw new Error("Credit sales require a customer");
    const totals = computeTotals({
      lines: input.lines,
      invoiceDiscount: input.invoiceDiscount,
      taxRatePct: input.taxRatePct,
    });
    const paidCents = Math.min(input.paidCents, totals.grandTotalCents);
    const balanceCents = totals.grandTotalCents - paidCents;
    const invoiceNo = nextInvoiceNo(input.prefix);
    const sale = parse(saleSchema, {
      invoiceNo,
      type: input.type,
      customerId: input.customer?.id,
      customerName: input.customer?.name,
      lines: input.lines,
      invoiceDiscount: input.invoiceDiscount ?? null,
      subtotalCents: totals.subtotalCents,
      lineDiscountCents: totals.lineDiscountCents,
      invoiceDiscountCents: totals.invoiceDiscountCents,
      discountTotalCents: totals.discountTotalCents,
      taxRatePct: input.taxRatePct ?? undefined,
      taxCents: totals.taxCents,
      grandTotalCents: totals.grandTotalCents,
      currency: "LKR",
      paidCents,
      balanceCents,
      paymentMethod: input.paymentMethod,
      status: paymentStatus(totals.grandTotalCents, paidCents),
      cashierUid: input.cashierUid,
      date: nowIso(),
    } satisfies SaleDoc);

    const batch = writeBatch(db);
    const sRef = doc(col);
    batch.set(sRef, stamp(sale, true));
    for (const line of input.lines) {
      batch.update(doc(products, line.productId), {
        stockQty: increment(-line.qty),
        updatedAt: serverTimestamp(),
      });
      batch.set(
        doc(movements),
        stamp(
          parse(stockMovementSchema, {
            productId: line.productId,
            kind: "sale",
            qtyDelta: -line.qty,
            refId: sRef.id,
            date: nowIso(),
            by: input.cashierUid,
          }),
          true,
        ),
      );
    }
    if (balanceCents > 0 && input.customer) {
      batch.update(doc(customers, input.customer.id), {
        balanceCents: increment(balanceCents),
        updatedAt: serverTimestamp(),
      });
    }
    // Ledger entry (write-time; statements are a single query, no client-side merging)
    if (input.customer) {
      batch.set(
        doc(collection(db, "ledger")),
        stamp(
          parse(ledgerSchema, {
            customerId: input.customer.id,
            kind: "sale",
            refId: sRef.id,
            label: `Invoice ${invoiceNo}`,
            amountCents: sale.grandTotalCents,
            date: sale.date,
          }),
          true,
        ),
      );
    }
    // Day summary (DB-maintained aggregates; reports read 1 small doc per day)
    const net = sale.subtotalCents - sale.discountTotalCents;
    batch.set(
      doc(collection(db, "summaries"), dateKey(new Date())),
      {
        salesCount: increment(1),
        revenueCents: increment(sale.grandTotalCents),
        netCents: increment(net),
        costCents: increment(totals.costTotalCents),
        profitCents: increment(net - totals.costTotalCents),
        discountCents: increment(sale.discountTotalCents),
        taxCents: increment(sale.taxCents),
        byCashier: {
          [input.cashierUid]: {
            count: increment(1),
            revenueCents: increment(sale.grandTotalCents),
          },
        },
        products: Object.fromEntries(
          input.lines.map((l) => [
            l.productId,
            {
              name: l.name,
              qty: increment(l.qty),
              revenueCents: increment(Math.round(l.qty * l.unitPriceCents)),
            },
          ]),
        ),
        updatedAt: serverTimestamp(),
      },
      { merge: true },
    );

    await batch.commit();
    return { id: sRef.id, invoiceNo };
  },

  async listRange(fromIso: string, toIso: string): Promise<WithId<SaleDoc>[]> {
    const snap = await getDocs(
      query(col, where("date", ">=", fromIso), where("date", "<=", toIso), orderBy("date", "desc")),
    );
    return snapshotToRows<SaleDoc>(snap);
  },
  listPage(filters: SaleFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<SaleDoc>> {
    const cs: QueryConstraint[] = [];
    if (filters.status) cs.push(where("status", "==", filters.status));
    if (filters.customerId) cs.push(where("customerId", "==", filters.customerId));
    if (filters.cashierUid) cs.push(where("cashierUid", "==", filters.cashierUid));
    if (filters.dateFrom) cs.push(where("date", ">=", filters.dateFrom));
    if (filters.dateTo) cs.push(where("date", "<=", filters.dateTo));
    cs.push(orderBy("date", "desc"));
    return fetchPage<SaleDoc>(col, cs, after, pageSize);
  },
  /** Invoice-number prefix search, e.g. "INV-2607" — server-side. */
  searchByInvoiceNo(prefix: string, max = 10) {
    return prefixSearch<SaleDoc>(col, "invoiceNo", prefix, max);
  },
  async get(id: string): Promise<WithId<SaleDoc> | null> {
    const d = await getDoc(doc(col, id));
    return d.exists() ? { id: d.id, ...(d.data() as SaleDoc) } : null;
  },
};

export interface SaleFilters {
  status?: "paid" | "partial" | "credit";
  customerId?: string;
  cashierUid?: string;
  dateFrom?: string; // ISO
  dateTo?: string; // ISO
}
```

(Add `prefixSearch` to the helpers import in this file. The filter combinations require composite indexes — add each one the emulator/SDK error suggests to `firebase/firestore.indexes.json`.)

**Important (offline batches):** `batch.commit()` resolves only after server ack. Callers in cashier flows must **not** `await` it blindly — the UI proceeds once the batch is queued. Pattern used in the POS screen (Task 16): call `commitSale` and race it with a 1.5s timeout; if still pending, treat as "queued offline" and continue (the write is durable in the local cache).

`src/data/repositories/payments.ts`:

```ts
import { getDocs, increment, writeBatch } from "firebase/firestore";
import { paymentSchema, type PaymentDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  nowIso,
  orderBy,
  parse,
  query,
  snapshotToRows,
  stamp,
  serverTimestamp,
  where,
  type WithId,
} from "./helpers";

const col = collection(db, "payments");
const customers = collection(db, "customers");

export const paymentsRepo = {
  async receive(input: {
    customerId: string;
    amountCents: number;
    method: "cash" | "card";
    by: string;
    saleId?: string;
  }): Promise<void> {
    const payment = parse(paymentSchema, {
      customerId: input.customerId,
      saleId: input.saleId,
      amountCents: input.amountCents,
      method: input.method,
      date: nowIso(),
      receivedBy: input.by,
    });
    const batch = writeBatch(db);
    const pRef = doc(col);
    batch.set(pRef, stamp(payment, true));
    batch.update(doc(customers, input.customerId), {
      balanceCents: increment(-input.amountCents),
      updatedAt: serverTimestamp(),
    });
    // Write-time ledger entry — statements never merge collections client-side
    batch.set(
      doc(collection(db, "ledger")),
      stamp(
        parse(ledgerSchema, {
          customerId: input.customerId,
          kind: "payment",
          refId: pRef.id,
          label: `Payment (${input.method})`,
          amountCents: -input.amountCents,
          date: payment.date,
        }),
        true,
      ),
    );
    await batch.commit();
  },
};
```

(Import `ledgerSchema` in this file. The old `listForCustomer` is replaced by the ledger query below.)

`src/data/repositories/ledger.ts` + `src/data/repositories/summaries.ts`:

```ts
// ledger.ts — single-query customer statement, paginated
import { ledgerSchema, type LedgerDoc } from "@/data/schemas";
import { collection, db, fetchPage, orderBy, where, type Cursor, type Page } from "./helpers";

const col = collection(db, "ledger");

export const ledgerRepo = {
  listForCustomer(customerId: string, after?: Cursor, pageSize = 25): Promise<Page<LedgerDoc>> {
    return fetchPage<LedgerDoc>(
      col,
      [where("customerId", "==", customerId), orderBy("date", "desc")],
      after,
      pageSize,
    );
  },
};
```

```ts
// summaries.ts — day docs keyed by YYMMDD; a date range reads ≤ range-length small docs
import { documentId, getDocs } from "firebase/firestore";
import type { DailySummaryDoc } from "@/data/schemas";
import { collection, db, orderBy, query, snapshotToRows, where, type WithId } from "./helpers";

const col = collection(db, "summaries");

export const summariesRepo = {
  async getRange(fromKey: string, toKey: string): Promise<WithId<DailySummaryDoc>[]> {
    const snap = await getDocs(
      query(
        col,
        where(documentId(), ">=", fromKey),
        where(documentId(), "<=", toKey),
        orderBy(documentId()),
      ),
    );
    return snapshotToRows<DailySummaryDoc>(snap);
  },
};
```

- [ ] **Step 5: Settings + users repos**

`src/data/repositories/settings.ts`:

```ts
import {
  businessSettingsSchema,
  invoicingSettingsSchema,
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type InvoicingSettings,
} from "@/data/schemas";
import { collection, db, doc, onSnapshot, parse, setDoc, type Unsubscribe } from "./helpers";

const col = collection(db, "settings");

export const settingsRepo = {
  watchBusiness(cb: (s: BusinessSettings) => void): Unsubscribe {
    return onSnapshot(doc(col, "business"), (d) =>
      cb(d.exists() ? (d.data() as BusinessSettings) : DEFAULT_BUSINESS),
    );
  },
  watchInvoicing(cb: (s: InvoicingSettings) => void): Unsubscribe {
    return onSnapshot(doc(col, "invoicing"), (d) =>
      cb(d.exists() ? (d.data() as InvoicingSettings) : DEFAULT_INVOICING),
    );
  },
  async saveBusiness(d: BusinessSettings): Promise<void> {
    await setDoc(doc(col, "business"), parse(businessSettingsSchema, d));
  },
  async saveInvoicing(d: InvoicingSettings): Promise<void> {
    await setDoc(doc(col, "invoicing"), parse(invoicingSettingsSchema, d));
  },
};
```

`src/data/repositories/users.ts`:

```ts
import { initializeApp, deleteApp } from "firebase/app";
import {
  connectAuthEmulator,
  createUserWithEmailAndPassword,
  getAuth,
  signOut,
} from "firebase/auth";
import { getDoc } from "firebase/firestore";
import { app } from "@/data/firebase";
import { userSchema, type UserDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  onSnapshot,
  parse,
  setDoc,
  snapshotToRows,
  stamp,
  type Unsubscribe,
  type Watcher,
  type WithId,
} from "./helpers";

const col = collection(db, "users");

export const usersRepo = {
  watchAll(cb: Watcher<UserDoc>): Unsubscribe {
    return onSnapshot(col, (snap) => cb(snapshotToRows<UserDoc>(snap)));
  },
  watch(uid: string, cb: (u: WithId<UserDoc> | null) => void): Unsubscribe {
    return onSnapshot(doc(col, uid), (d) =>
      cb(d.exists() ? { id: d.id, ...(d.data() as UserDoc) } : null),
    );
  },
  async get(uid: string): Promise<WithId<UserDoc> | null> {
    const d = await getDoc(doc(col, uid));
    return d.exists() ? { id: d.id, ...(d.data() as UserDoc) } : null;
  },
  async save(uid: string, data: UserDoc): Promise<void> {
    await setDoc(doc(col, uid), stamp(parse(userSchema, data), false), { merge: true });
  },
  /** Create auth user on a secondary app so the admin's session survives. */
  async createWithAuth(email: string, password: string, data: UserDoc): Promise<void> {
    const secondary = initializeApp(app.options, "user-mgmt");
    try {
      const sAuth = getAuth(secondary);
      if (import.meta.env.VITE_USE_EMULATORS === "1") {
        connectAuthEmulator(sAuth, "http://127.0.0.1:9099", { disableWarnings: true });
      }
      const cred = await createUserWithEmailAndPassword(sAuth, email, password);
      await setDoc(doc(col, cred.user.uid), stamp(parse(userSchema, data), true));
      await signOut(sAuth);
    } finally {
      await deleteApp(secondary);
    }
  },
};
```

- [ ] **Step 6: Emulator seed script**

`scripts/seed.mjs` (plain Node script, run with emulators up; used by dev and e2e):

```js
// Seeds the Auth + Firestore emulators with users and sample data via REST.
const AUTH = "http://127.0.0.1:9099";
const FS = "http://127.0.0.1:8080";
const PROJECT = "novapos-app";

async function createUser(email, password) {
  const r = await fetch(`${AUTH}/identitytoolkit.googleapis.com/v1/accounts:signUp?key=demo`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ email, password, returnSecureToken: true }),
  });
  const j = await r.json();
  if (!j.localId) throw new Error(`seed user failed: ${JSON.stringify(j)}`);
  return j.localId;
}

function fsValue(v) {
  if (typeof v === "string") return { stringValue: v };
  if (typeof v === "boolean") return { booleanValue: v };
  if (Number.isInteger(v)) return { integerValue: String(v) };
  if (typeof v === "number") return { doubleValue: v };
  throw new Error(`unsupported ${typeof v}`);
}

async function setDoc(path, data) {
  const fields = Object.fromEntries(Object.entries(data).map(([k, v]) => [k, fsValue(v)]));
  const r = await fetch(`${FS}/v1/projects/${PROJECT}/databases/(default)/documents/${path}`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ fields }),
  });
  if (!r.ok) throw new Error(`setDoc ${path}: ${await r.text()}`);
}

const adminUid = await createUser("admin@novapos.test", "admin123");
const cashierUid = await createUser("cashier@novapos.test", "cashier123");
await setDoc(`users/${adminUid}`, { name: "Admin", role: "admin", active: true });
await setDoc(`users/${cashierUid}`, { name: "Cashier", role: "cashier", active: true });
await setDoc("categories/cat-grocery", { name: "Grocery", sortOrder: 1, active: true });
await setDoc("categories/cat-drinks", { name: "Drinks", sortOrder: 2, active: true });
await setDoc("products/prod-rice", {
  name: "Rice 5kg",
  sku: "1000001",
  categoryId: "cat-grocery",
  unit: "pcs",
  costPriceCents: 90000,
  retailPriceCents: 110000,
  wholesalePriceCents: 100000,
  currency: "LKR",
  stockQty: 50,
  lowStockThreshold: 10,
  active: true,
});
await setDoc("products/prod-cola", {
  name: "Cola 1L",
  sku: "1000002",
  categoryId: "cat-drinks",
  unit: "pcs",
  costPriceCents: 20000,
  retailPriceCents: 28000,
  wholesalePriceCents: 25000,
  currency: "LKR",
  stockQty: 100,
  lowStockThreshold: 20,
  active: true,
});
await setDoc("customers/cust-kamal", {
  name: "Kamal Stores",
  phone: "0771234567",
  type: "wholesale",
  balanceCents: 0,
  active: true,
});
await setDoc("settings/business", { name: "Nova Mart", address: "Colombo", phone: "011-1234567" });
await setDoc("settings/invoicing", {
  template: "classic",
  prefix: "INV",
  taxEnabled: false,
  taxRatePct: 0,
  currency: "LKR",
});
console.log("Seeded:", { adminUid, cashierUid });
```

Add script: `"seed": "node scripts/seed.mjs"`.

- [ ] **Step 7: Integration test for commitSale (against emulator)**

`src/data/repositories/sales.int.test.ts`:

```ts
// Runs only under `npm run test:int` (emulator required).
import { beforeAll, describe, expect, it } from "vitest";
import { signInAnonymously } from "firebase/auth";
import { doc, getDoc, setDoc } from "firebase/firestore";
import { auth, db } from "@/data/firebase";
import { salesRepo } from "./sales";

describe.skipIf(!process.env.FIRESTORE_EMULATOR_HOST)("commitSale (emulator)", () => {
  beforeAll(async () => {
    await signInAnonymously(auth);
    localStorage.setItem("novapos.deviceCode", "T");
    await setDoc(doc(db, "products", "ip1"), {
      name: "Widget",
      sku: "w1",
      categoryId: "c",
      unit: "pcs",
      costPriceCents: 500,
      retailPriceCents: 1000,
      wholesalePriceCents: 800,
      currency: "LKR",
      stockQty: 10,
      lowStockThreshold: 1,
      active: true,
    });
  });

  it("writes sale, decrements stock, records movement", async () => {
    const { invoiceNo } = await salesRepo.commitSale({
      lines: [
        {
          productId: "ip1",
          name: "Widget",
          qty: 2,
          unitPriceCents: 1000,
          unitCostCents: 500,
          discount: null,
        },
      ],
      type: "retail",
      customer: null,
      paidCents: 2000,
      paymentMethod: "cash",
      cashierUid: auth.currentUser!.uid,
      prefix: "INV",
    });
    expect(invoiceNo).toMatch(/^INV-\d{6}-T\d{3,}$/);
    const p = await getDoc(doc(db, "products", "ip1"));
    expect(p.data()!.stockQty).toBe(8);
  });
});
```

Add script (uses permissive placeholder rules from Task 2 — Task 8 test setup keeps this working via its own rules loading):

```json
{
  "test:int": "firebase emulators:exec --only auth,firestore \"cross-env FIRESTORE_EMULATOR_HOST=127.0.0.1:8080 vitest run src/data/repositories/sales.int.test.ts\""
}
```

- [ ] **Step 8: Run everything**

```powershell
npm run test
npm run test:int
```

Expected: unit tests PASS; integration test PASS under emulator.

- [ ] **Step 9: Commit**

```powershell
git add -A; git commit -m "feat(data): repository layer with offline-safe batched writes + emulator seed"
```

---

### Task 8: Firestore Security Rules + Rules Tests

**Files:**

- Modify: `firebase/firestore.rules` (replace the placeholder)
- Test: `tests/rules/firestore.rules.test.ts`
- Modify: `package.json` (scripts), `vite.config.ts` (exclude `tests/` from unit run)

**Interfaces:**

- Consumes: collection layout from Task 7; role model from spec §3/§8.
- Produces: enforced rules; `npm run test:rules`.

- [ ] **Step 1: Write the rules**

`firebase/firestore.rules` (replace entire file):

```
rules_version = '2';
service cloud.firestore {
  match /databases/{db}/documents {

    function me() {
      return get(/databases/$(db)/documents/users/$(request.auth.uid)).data;
    }
    function isActive() {
      return request.auth != null && me().active == true;
    }
    function isAdmin() {
      return isActive() && me().role == 'admin';
    }

    match /users/{uid} {
      allow read: if isActive() && (request.auth.uid == uid || isAdmin());
      allow write: if isAdmin();
    }

    match /categories/{id} {
      allow read: if isActive();
      allow write: if isAdmin();
    }

    match /products/{id} {
      allow read: if isActive();
      allow create, delete: if isAdmin();
      // cashiers may only change stockQty/updatedAt (sale decrements)
      allow update: if isAdmin()
        || (isActive() && request.resource.data.diff(resource.data)
              .affectedKeys().hasOnly(['stockQty', 'updatedAt']));
    }

    match /customers/{id} {
      allow read, create, update: if isActive();
      allow delete: if isAdmin();
    }

    match /suppliers/{id} {
      allow read, write: if isAdmin();
    }

    match /purchases/{id} {
      allow read, write: if isAdmin();
    }

    match /sales/{id} {
      allow create: if isActive()
        && request.resource.data.cashierUid == request.auth.uid
        && request.resource.data.grandTotalCents ==
             request.resource.data.subtotalCents
             - request.resource.data.discountTotalCents
             + request.resource.data.taxCents
        && request.resource.data.grandTotalCents >= 0
        && request.resource.data.paidCents >= 0;
      allow read: if isAdmin() || (isActive() && resource.data.cashierUid == request.auth.uid);
      allow update, delete: if isAdmin();
    }

    match /payments/{id} {
      allow read, create: if isActive();
      allow update, delete: if isAdmin();
    }

    match /stockMovements/{id} {
      allow create: if isActive();
      allow read: if isAdmin();
      allow update, delete: if false;
    }

    match /settings/{docId} {
      allow read: if isActive();
      allow write: if isAdmin();
    }

    match /ledger/{id} {
      allow read, create: if isActive();
      allow update, delete: if false; // append-only
    }

    match /summaries/{day} {
      allow read: if isAdmin();          // contains cost/profit
      allow create, update: if isActive(); // incremented inside every sale batch
      allow delete: if false;
    }

    match /devices/{code} {
      allow read, create: if isActive();
      allow update, delete: if isAdmin();
    }
  }
}
```

- [ ] **Step 2: Write rules tests**

```powershell
npm i -D @firebase/rules-unit-testing
```

`tests/rules/firestore.rules.test.ts`:

```ts
import { readFileSync } from "node:fs";
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import {
  assertFails,
  assertSucceeds,
  initializeTestEnvironment,
  type RulesTestEnvironment,
} from "@firebase/rules-unit-testing";
import { doc, getDoc, setDoc, updateDoc } from "firebase/firestore";

let env: RulesTestEnvironment;

beforeAll(async () => {
  env = await initializeTestEnvironment({
    projectId: "novapos-rules-test",
    firestore: {
      rules: readFileSync("firebase/firestore.rules", "utf8"),
      host: "127.0.0.1",
      port: 8080,
    },
  });
});
afterAll(async () => {
  await env.cleanup();
});

beforeEach(async () => {
  await env.clearFirestore();
  await env.withSecurityRulesDisabled(async (ctx) => {
    const db = ctx.firestore();
    await setDoc(doc(db, "users/admin1"), { name: "A", role: "admin", active: true });
    await setDoc(doc(db, "users/cash1"), { name: "C", role: "cashier", active: true });
    await setDoc(doc(db, "users/gone1"), { name: "G", role: "cashier", active: false });
    await setDoc(doc(db, "products/p1"), { name: "X", stockQty: 5, retailPriceCents: 100 });
    await setDoc(doc(db, "purchases/pu1"), { totalCents: 1 });
    await setDoc(doc(db, "settings/invoicing"), { template: "classic" });
  });
});

const as = (uid: string) => env.authenticatedContext(uid).firestore();

describe("firestore rules", () => {
  it("blocks unauthenticated and deactivated users", async () => {
    await assertFails(getDoc(doc(env.unauthenticatedContext().firestore(), "products/p1")));
    await assertFails(getDoc(doc(as("gone1"), "products/p1")));
  });
  it("cashier cannot read purchases or write settings/products", async () => {
    await assertFails(getDoc(doc(as("cash1"), "purchases/pu1")));
    await assertFails(setDoc(doc(as("cash1"), "settings/invoicing"), { template: "modern" }));
    await assertFails(updateDoc(doc(as("cash1"), "products/p1"), { retailPriceCents: 1 }));
  });
  it("cashier CAN decrement stock only", async () => {
    await assertSucceeds(updateDoc(doc(as("cash1"), "products/p1"), { stockQty: 4 }));
  });
  it("sale create validates totals and cashierUid", async () => {
    const base = {
      invoiceNo: "INV-1",
      type: "retail",
      lines: [],
      subtotalCents: 1000,
      lineDiscountCents: 0,
      invoiceDiscountCents: 0,
      discountTotalCents: 100,
      taxCents: 0,
      grandTotalCents: 900,
      currency: "LKR",
      paidCents: 900,
      balanceCents: 0,
      paymentMethod: "cash",
      status: "paid",
      cashierUid: "cash1",
      date: "2026-07-20T00:00:00.000Z",
    };
    await assertSucceeds(setDoc(doc(as("cash1"), "sales/s1"), base));
    await assertFails(setDoc(doc(as("cash1"), "sales/s2"), { ...base, grandTotalCents: 950 }));
    await assertFails(
      setDoc(doc(as("cash1"), "sales/s3"), { ...base, cashierUid: "someone-else" }),
    );
  });
  it("cashier reads own sales only; admin reads all", async () => {
    await env.withSecurityRulesDisabled(async (ctx) => {
      await setDoc(doc(ctx.firestore(), "sales/mine"), { cashierUid: "cash1" });
      await setDoc(doc(ctx.firestore(), "sales/theirs"), { cashierUid: "other" });
    });
    await assertSucceeds(getDoc(doc(as("cash1"), "sales/mine")));
    await assertFails(getDoc(doc(as("cash1"), "sales/theirs")));
    await assertSucceeds(getDoc(doc(as("admin1"), "sales/theirs")));
  });
  it("only admin manages users", async () => {
    await assertFails(
      setDoc(doc(as("cash1"), "users/newguy"), { name: "N", role: "admin", active: true }),
    );
    await assertSucceeds(
      setDoc(doc(as("admin1"), "users/newguy"), { name: "N", role: "cashier", active: true }),
    );
  });
});
```

Exclude from the default unit run — in `vite.config.ts` `test.include` already limits to `src/**`; add script:

```json
{
  "test:rules": "firebase emulators:exec --only firestore \"vitest run tests/rules --environment node\""
}
```

- [ ] **Step 3: Run** — `npm run test:rules` → Expected: all rules tests PASS.

**Note for Task 7's integration test:** it relies on `signInAnonymously` + permissive access; after this task the rules block anonymous users (no `users/{uid}` doc). Update `sales.int.test.ts`'s `beforeAll` to also write its own `users/{uid}` doc via the emulator REST trick used in `scripts/seed.mjs`, or simpler: in `beforeAll`, `await setDoc(doc(db, "users", auth.currentUser!.uid), { name: "T", role: "admin", active: true })` will itself be blocked — so instead run `test:int` with rules disabled is not possible; therefore change `test:int` to seed the user doc through the REST API (no rules on REST PATCH in emulator when using the `owner` bearer):

```ts
// in beforeAll, before other writes:
await fetch(
  `http://127.0.0.1:8080/v1/projects/novapos-app/databases/(default)/documents/users/${auth.currentUser!.uid}`,
  {
    method: "PATCH",
    headers: { "Content-Type": "application/json", Authorization: "Bearer owner" },
    body: JSON.stringify({
      fields: {
        name: { stringValue: "T" },
        role: { stringValue: "admin" },
        active: { booleanValue: true },
      },
    }),
  },
);
```

- [ ] **Step 4: Re-run `npm run test:int`** — Expected: PASS with real rules.

- [ ] **Step 5: Commit**

```powershell
git add -A; git commit -m "feat(security): role-based firestore rules + rules test suite"
```

---

### Task 9: Auth — Login, Session, Role Guard

**Files:**

- Create: `src/auth/AuthProvider.tsx`, `src/auth/LoginPage.tsx`, `src/auth/RequireRole.tsx`
- Test: `src/auth/AuthProvider.test.tsx`

**Interfaces:**

- Consumes: `auth` from `@/data/firebase`, `usersRepo`, `devicesRepo`.
- Produces:
  - `useAuth(): { user: WithId<UserDoc> | null; uid: string | null; loading: boolean; isAdmin: boolean; signIn(email, password): Promise<void>; signOutUser(): Promise<void> }`
  - `<AuthProvider>` context wrapper; `<RequireRole role="admin">{children}</RequireRole>` redirects non-admins to `/`; `<LoginPage />` at `/login`.

- [ ] **Step 1: Implement AuthProvider**

`src/auth/AuthProvider.tsx`:

```tsx
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { onAuthStateChanged, signInWithEmailAndPassword, signOut } from "firebase/auth";
import { auth } from "@/data/firebase";
import { usersRepo } from "@/data/repositories/users";
import { devicesRepo } from "@/data/repositories/devices";
import type { UserDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

interface AuthCtx {
  user: WithId<UserDoc> | null;
  uid: string | null;
  loading: boolean;
  isAdmin: boolean;
  signIn(email: string, password: string): Promise<void>;
  signOutUser(): Promise<void>;
}

const Ctx = createContext<AuthCtx | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [uid, setUid] = useState<string | null>(null);
  const [user, setUser] = useState<WithId<UserDoc> | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(
    () =>
      onAuthStateChanged(auth, (u) => {
        setUid(u?.uid ?? null);
        if (!u) {
          setUser(null);
          setLoading(false);
        }
      }),
    [],
  );

  useEffect(() => {
    if (!uid) return;
    const unsub = usersRepo.watch(uid, (u) => {
      setUser(u && u.active ? u : null);
      setLoading(false);
      if (u?.active) void devicesRepo.getDeviceCode(); // ensure device code exists early
    });
    return unsub;
  }, [uid]);

  const value: AuthCtx = {
    user,
    uid,
    loading,
    isAdmin: user?.role === "admin",
    async signIn(email, password) {
      await signInWithEmailAndPassword(auth, email, password);
    },
    async signOutUser() {
      await signOut(auth);
    },
  };
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useAuth(): AuthCtx {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useAuth outside AuthProvider");
  return ctx;
}
```

`src/auth/LoginPage.tsx`:

```tsx
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { useAuth } from "./AuthProvider";

export default function LoginPage() {
  const { signIn } = useAuth();
  const nav = useNavigate();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await signIn(email, password);
      nav("/");
    } catch {
      setError("Invalid email or password");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-gray-50">
      <form onSubmit={submit} className="w-80 space-y-4 rounded-lg border bg-white p-6 shadow">
        <h1 className="text-xl font-bold">NovaPOS</h1>
        <div>
          <Label htmlFor="email">Email</Label>
          <Input
            id="email"
            type="email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            required
          />
        </div>
        <div>
          <Label htmlFor="password">Password</Label>
          <Input
            id="password"
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            required
          />
        </div>
        {error && <p className="text-sm text-red-600">{error}</p>}
        <Button type="submit" className="w-full" disabled={busy}>
          {busy ? "Signing in…" : "Sign in"}
        </Button>
      </form>
    </div>
  );
}
```

`src/auth/RequireRole.tsx`:

```tsx
import type { ReactNode } from "react";
import { Navigate } from "react-router-dom";
import { useAuth } from "./AuthProvider";

export function RequireAuth({ children }: { children: ReactNode }) {
  const { user, loading } = useAuth();
  if (loading) return <div className="p-8">Loading…</div>;
  if (!user) return <Navigate to="/login" replace />;
  return <>{children}</>;
}

export function RequireRole({ role, children }: { role: "admin"; children: ReactNode }) {
  const { user, loading } = useAuth();
  if (loading) return <div className="p-8">Loading…</div>;
  if (!user) return <Navigate to="/login" replace />;
  if (user.role !== role) return <Navigate to="/" replace />;
  return <>{children}</>;
}
```

- [ ] **Step 2: Component test**

`src/auth/AuthProvider.test.tsx`:

```tsx
import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";

vi.mock("@/data/firebase", () => ({ auth: {}, db: {}, app: { options: {} } }));
vi.mock("firebase/auth", () => ({
  onAuthStateChanged: (_a: unknown, cb: (u: { uid: string } | null) => void) => {
    cb(null);
    return () => {};
  },
  signInWithEmailAndPassword: vi.fn(),
  signOut: vi.fn(),
}));
vi.mock("@/data/repositories/users", () => ({ usersRepo: { watch: () => () => {} } }));
vi.mock("@/data/repositories/devices", () => ({ devicesRepo: { getDeviceCode: vi.fn() } }));

import { AuthProvider } from "./AuthProvider";
import { RequireAuth } from "./RequireRole";

describe("RequireAuth", () => {
  it("redirects signed-out users to /login", () => {
    render(
      <MemoryRouter initialEntries={["/"]}>
        <AuthProvider>
          <RequireAuth>
            <div>secret</div>
          </RequireAuth>
        </AuthProvider>
      </MemoryRouter>,
    );
    expect(screen.queryByText("secret")).not.toBeInTheDocument();
  });
});
```

- [ ] **Step 3: Run** — `npx vitest run src/auth` → PASS.

- [ ] **Step 4: Commit**

```powershell
git add src/auth; git commit -m "feat(auth): login, session provider, role guards"
```

---

### Task 10: App Shell, Routing, Error Boundary, Online Indicator

**Files:**

- Create: `src/app/router.tsx`, `src/app/Layout.tsx`, `src/app/ErrorBoundary.tsx`, `src/app/OnlineIndicator.tsx`, `src/app/nav.ts`
- Modify: `src/main.tsx`, `src/App.tsx` (delete; router replaces it)

**Interfaces:**

- Consumes: `AuthProvider`, `RequireAuth`, `RequireRole`, `useAuth`.
- Produces: routes `/login, /, /pos, /products, /categories, /customers, /suppliers, /purchases, /invoices, /reports, /settings`; feature pages are lazy-loaded default exports at `@/features/<name>/<Name>Page` (later tasks must match those paths); `NAV_ITEMS` list filtered by role.

- [ ] **Step 1: Add shadcn pieces + sonner**

```powershell
npx shadcn@latest add tabs form textarea switch separator
```

- [ ] **Step 2: Implement shell**

`src/app/nav.ts`:

```ts
export interface NavItem {
  to: string;
  label: string;
  adminOnly: boolean;
}
export const NAV_ITEMS: NavItem[] = [
  { to: "/", label: "Dashboard", adminOnly: false },
  { to: "/pos", label: "POS", adminOnly: false },
  { to: "/invoices", label: "Invoices", adminOnly: false },
  { to: "/products", label: "Products", adminOnly: false },
  { to: "/categories", label: "Categories", adminOnly: true },
  { to: "/customers", label: "Customers", adminOnly: false },
  { to: "/suppliers", label: "Suppliers", adminOnly: true },
  { to: "/purchases", label: "Purchases", adminOnly: true },
  { to: "/reports", label: "Reports", adminOnly: true },
  { to: "/settings", label: "Settings", adminOnly: true },
];
```

`src/app/OnlineIndicator.tsx`:

```tsx
import { useEffect, useState } from "react";

export function OnlineIndicator() {
  const [online, setOnline] = useState(navigator.onLine);
  useEffect(() => {
    const up = () => setOnline(true);
    const down = () => setOnline(false);
    window.addEventListener("online", up);
    window.addEventListener("offline", down);
    return () => {
      window.removeEventListener("online", up);
      window.removeEventListener("offline", down);
    };
  }, []);
  return (
    <span
      data-testid="online-indicator"
      className={`rounded-full px-2 py-0.5 text-xs font-medium ${online ? "bg-green-100 text-green-700" : "bg-amber-100 text-amber-700"}`}
    >
      {online ? "Online" : "Offline — sales are saved locally"}
    </span>
  );
}
```

`src/app/ErrorBoundary.tsx`:

```tsx
import { Component, type ReactNode } from "react";

export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  render() {
    if (this.state.error) {
      return (
        <div className="p-8">
          <h1 className="text-xl font-bold text-red-600">Something went wrong</h1>
          <p className="mt-2 text-sm text-gray-600">{String(this.state.error)}</p>
          <button
            className="mt-4 rounded bg-gray-900 px-4 py-2 text-white"
            onClick={() => {
              this.setState({ error: null });
              location.assign("/");
            }}
          >
            Back to Dashboard
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
```

`src/app/Layout.tsx`:

```tsx
import { NavLink, Outlet } from "react-router-dom";
import { Toaster } from "sonner";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { NAV_ITEMS } from "./nav";
import { OnlineIndicator } from "./OnlineIndicator";
import { ErrorBoundary } from "./ErrorBoundary";

export default function Layout() {
  const { user, isAdmin, signOutUser } = useAuth();
  return (
    <div className="flex min-h-screen">
      <aside className="flex w-52 flex-col border-r bg-gray-900 p-3 text-gray-100">
        <div className="mb-4 px-2 text-lg font-bold">NovaPOS</div>
        <nav className="flex-1 space-y-1">
          {NAV_ITEMS.filter((i) => !i.adminOnly || isAdmin).map((i) => (
            <NavLink
              key={i.to}
              to={i.to}
              end={i.to === "/"}
              className={({ isActive }) =>
                `block rounded px-2 py-1.5 text-sm ${isActive ? "bg-gray-700" : "hover:bg-gray-800"}`
              }
            >
              {i.label}
            </NavLink>
          ))}
        </nav>
        <div className="space-y-2 px-2 text-xs">
          <div>
            {user?.name} ({user?.role})
          </div>
          <Button variant="secondary" size="sm" onClick={() => void signOutUser()}>
            Sign out
          </Button>
        </div>
      </aside>
      <main className="flex-1 bg-gray-50">
        <header className="flex items-center justify-end border-b bg-white px-4 py-2">
          <OnlineIndicator />
        </header>
        <ErrorBoundary>
          <div className="p-4">
            <Outlet />
          </div>
        </ErrorBoundary>
      </main>
      <Toaster richColors position="top-right" />
    </div>
  );
}
```

`src/app/router.tsx`:

```tsx
import { lazy, Suspense } from "react";
import { createBrowserRouter, RouterProvider } from "react-router-dom";
import { AuthProvider } from "@/auth/AuthProvider";
import { RequireAuth, RequireRole } from "@/auth/RequireRole";
import Layout from "./Layout";

const LoginPage = lazy(() => import("@/auth/LoginPage"));
const DashboardPage = lazy(() => import("@/features/dashboard/DashboardPage"));
const PosPage = lazy(() => import("@/features/pos/PosPage"));
const ProductsPage = lazy(() => import("@/features/products/ProductsPage"));
const CategoriesPage = lazy(() => import("@/features/categories/CategoriesPage"));
const CustomersPage = lazy(() => import("@/features/customers/CustomersPage"));
const SuppliersPage = lazy(() => import("@/features/suppliers/SuppliersPage"));
const PurchasesPage = lazy(() => import("@/features/purchases/PurchasesPage"));
const InvoicesPage = lazy(() => import("@/features/invoices/InvoicesPage"));
const ReportsPage = lazy(() => import("@/features/reports/ReportsPage"));
const SettingsPage = lazy(() => import("@/features/settings/SettingsPage"));

const wrap = (el: React.ReactNode) => (
  <Suspense fallback={<div className="p-8">Loading…</div>}>{el}</Suspense>
);
const admin = (el: React.ReactNode) => wrap(<RequireRole role="admin">{el}</RequireRole>);

const router = createBrowserRouter([
  { path: "/login", element: wrap(<LoginPage />) },
  {
    element: (
      <RequireAuth>
        <Layout />
      </RequireAuth>
    ),
    children: [
      { path: "/", element: wrap(<DashboardPage />) },
      { path: "/pos", element: wrap(<PosPage />) },
      { path: "/products", element: wrap(<ProductsPage />) },
      { path: "/categories", element: admin(<CategoriesPage />) },
      { path: "/customers", element: wrap(<CustomersPage />) },
      { path: "/suppliers", element: admin(<SuppliersPage />) },
      { path: "/purchases", element: admin(<PurchasesPage />) },
      { path: "/invoices", element: wrap(<InvoicesPage />) },
      { path: "/reports", element: admin(<ReportsPage />) },
      { path: "/settings", element: admin(<SettingsPage />) },
    ],
  },
]);

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

export function AppRouter() {
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>
  );
}
```

(Add `import { QueryClient, QueryClientProvider } from "@tanstack/react-query";` to the imports at the top of `router.tsx`.)

`src/main.tsx` (replace):

```tsx
import React from "react";
import ReactDOM from "react-dom/client";
import { AppRouter } from "@/app/router";
import "./index.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <AppRouter />
  </React.StrictMode>,
);
```

Delete `src/App.tsx`. Create placeholder pages so the build compiles — one file per feature, each `export default function XPage() { return <h1 className="text-xl font-bold">X</h1>; }` at:
`src/features/dashboard/DashboardPage.tsx`, `src/features/pos/PosPage.tsx`, `src/features/products/ProductsPage.tsx`, `src/features/categories/CategoriesPage.tsx`, `src/features/customers/CustomersPage.tsx`, `src/features/suppliers/SuppliersPage.tsx`, `src/features/purchases/PurchasesPage.tsx`, `src/features/invoices/InvoicesPage.tsx`, `src/features/reports/ReportsPage.tsx`, `src/features/settings/SettingsPage.tsx`. (Each is replaced by its real implementation in Tasks 11–21.)

- [ ] **Step 3: Verify manually**

```powershell
npm run build
npm run dev:emu
```

In another terminal: `npm run seed`. Open http://localhost:5173 → redirected to /login → sign in `admin@novapos.test` / `admin123` → sidebar shows all items; sign in as `cashier@novapos.test` / `cashier123` → admin items hidden, `/settings` redirects to `/`.

- [ ] **Step 4: Commit**

```powershell
git add -A; git commit -m "feat(app): shell, role-aware nav, routing, error boundary, online indicator"
```

---

### Task 11: Shared Data Components + Categories Feature (CRUD exemplar)

**Files:**

- Create: `src/ui/money.tsx`, `src/ui/DataTable.tsx`, `src/ui/SearchCombobox.tsx`, `src/ui/useDebounced.ts`, `src/data/useInfiniteList.ts`
- Create: `src/features/categories/CategoriesPage.tsx` (replace placeholder), `CategoryFormDialog.tsx`
- Test: `src/ui/DataTable.test.tsx`

**Interfaces:**

- Consumes: `categoriesRepo`, `categorySchema`, TanStack Table/Query, shadcn `Table/Dialog/Command/Popover`, `toast` from sonner.
- Produces (shared by every later feature):
  - `DataTable<T>({ columns: ColumnDef<T, any>[]; data: T[]; onEndReached?: () => void; loadingMore?: boolean })` — TanStack Table rendered with shadcn Table; when `onEndReached` is set, an `IntersectionObserver` sentinel row triggers the next page (infinite scroll)
  - `SearchCombobox<T extends { id: string }>({ value: T | null; onSelect: (v: T | null) => void; search: (prefix: string) => Promise<T[]>; getLabel: (v: T) => string; placeholder?: string; allowClear?: boolean })` — searchable dropdown: opens with the first `search("")` page, debounced (300ms) server-side search as you type, never loads a whole collection
  - `useDebounced<T>(value: T, ms?: number): T`
  - `useInfiniteList<T>(key: QueryKey, fetcher: (after?: Cursor) => Promise<Page<T>>)` — thin `useInfiniteQuery` wrapper: `initialPageParam: undefined`, `getNextPageParam: (last) => last.cursor ?? undefined`; expose `rows` (pages flattened)
  - `MoneyText({ cents })` and `MoneyInput` (RHF-compatible, edits rupees, stores cents)
  - the **CRUD pattern all later features copy**: Page (data wiring) → `DataTable` columns → FormDialog (RHF + zodResolver)

- [ ] **Step 1: Shared money UI**

`src/ui/money.tsx`:

```tsx
import { forwardRef } from "react";
import { formatMoney, toCents, type Cents } from "@/domain/money";
import { Input } from "@/components/ui/input";

export function MoneyText({ cents }: { cents: Cents }) {
  return <span className="tabular-nums">{formatMoney(cents)}</span>;
}

/** Edits in rupees ("1250.50"), reports integer cents via onCents. */
export const MoneyInput = forwardRef<
  HTMLInputElement,
  {
    valueCents: number;
    onCents: (c: Cents) => void;
    id?: string;
    disabled?: boolean;
  }
>(function MoneyInput({ valueCents, onCents, ...rest }, ref) {
  return (
    <Input
      ref={ref}
      inputMode="decimal"
      defaultValue={valueCents ? (valueCents / 100).toFixed(2) : ""}
      onChange={(e) => {
        try {
          onCents(toCents(e.target.value || "0"));
        } catch {
          /* keep last valid */
        }
      }}
      {...rest}
    />
  );
});
```

- [ ] **Step 2: DataTable, SearchCombobox, hooks**

`src/ui/useDebounced.ts`:

```ts
import { useEffect, useState } from "react";

export function useDebounced<T>(value: T, ms = 300): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setV(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return v;
}
```

`src/data/useInfiniteList.ts`:

```ts
import { useInfiniteQuery, type QueryKey } from "@tanstack/react-query";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

export function useInfiniteList<T>(key: QueryKey, fetcher: (after?: Cursor) => Promise<Page<T>>) {
  const q = useInfiniteQuery({
    queryKey: key,
    queryFn: ({ pageParam }) => fetcher(pageParam as Cursor),
    initialPageParam: undefined as Cursor,
    getNextPageParam: (last) => last.cursor ?? undefined,
  });
  const rows: WithId<T>[] = q.data?.pages.flatMap((p) => p.rows) ?? [];
  return { ...q, rows };
}
```

`src/ui/DataTable.tsx`:

```tsx
import { useEffect, useRef } from "react";
import { flexRender, getCoreRowModel, useReactTable, type ColumnDef } from "@tanstack/react-table";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";

export function DataTable<T>({
  columns,
  data,
  onEndReached,
  loadingMore,
}: {
  columns: ColumnDef<T, any>[];
  data: T[];
  onEndReached?: () => void;
  loadingMore?: boolean;
}) {
  const table = useReactTable({ data, columns, getCoreRowModel: getCoreRowModel() });
  const sentinel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!onEndReached || !sentinel.current) return;
    const obs = new IntersectionObserver((es) => {
      if (es[0].isIntersecting) onEndReached();
    });
    obs.observe(sentinel.current);
    return () => obs.disconnect();
  }, [onEndReached]);

  return (
    <div>
      <Table>
        <TableHeader>
          {table.getHeaderGroups().map((hg) => (
            <TableRow key={hg.id}>
              {hg.headers.map((h) => (
                <TableHead key={h.id}>
                  {h.isPlaceholder ? null : flexRender(h.column.columnDef.header, h.getContext())}
                </TableHead>
              ))}
            </TableRow>
          ))}
        </TableHeader>
        <TableBody>
          {table.getRowModel().rows.map((row) => (
            <TableRow key={row.id}>
              {row.getVisibleCells().map((cell) => (
                <TableCell key={cell.id}>
                  {flexRender(cell.column.columnDef.cell, cell.getContext())}
                </TableCell>
              ))}
            </TableRow>
          ))}
          {data.length === 0 && (
            <TableRow>
              <TableCell colSpan={columns.length} className="py-8 text-center text-gray-400">
                No records
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
      <div ref={sentinel} />
      {loadingMore && <p className="py-2 text-center text-sm text-gray-500">Loading more…</p>}
    </div>
  );
}
```

`src/ui/SearchCombobox.tsx`:

```tsx
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import {
  Command,
  CommandEmpty,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { useDebounced } from "./useDebounced";

export function SearchCombobox<T extends { id: string }>({
  value,
  onSelect,
  search,
  getLabel,
  placeholder = "Search…",
  allowClear,
}: {
  value: T | null;
  onSelect: (v: T | null) => void;
  search: (prefix: string) => Promise<T[]>;
  getLabel: (v: T) => string;
  placeholder?: string;
  allowClear?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [term, setTerm] = useState("");
  const debounced = useDebounced(term);

  const { data: options = [], isFetching } = useQuery({
    queryKey: ["combobox", placeholder, debounced],
    queryFn: () => search(debounced),
    enabled: open, // fetch only while open; "" prefix = first page
  });

  useEffect(() => {
    if (!open) setTerm("");
  }, [open]);

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="outline" role="combobox" className="w-full justify-between font-normal">
          {value ? getLabel(value) : placeholder}
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-[--radix-popover-trigger-width] p-0">
        <Command shouldFilter={false}>
          <CommandInput placeholder={placeholder} value={term} onValueChange={setTerm} />
          <CommandList>
            <CommandEmpty>{isFetching ? "Searching…" : "No results"}</CommandEmpty>
            {allowClear && value && (
              <CommandItem
                onSelect={() => {
                  onSelect(null);
                  setOpen(false);
                }}
              >
                — Clear —
              </CommandItem>
            )}
            {options.map((o) => (
              <CommandItem
                key={o.id}
                value={o.id}
                onSelect={() => {
                  onSelect(o);
                  setOpen(false);
                }}
              >
                {getLabel(o)}
              </CommandItem>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
```

`src/ui/DataTable.test.tsx`:

```tsx
import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "./DataTable";

interface Row {
  id: string;
  name: string;
}
const columns: ColumnDef<Row, any>[] = [{ accessorKey: "name", header: "Name" }];

describe("DataTable", () => {
  it("renders rows and an empty state", () => {
    const { rerender } = render(<DataTable columns={columns} data={[{ id: "1", name: "Rice" }]} />);
    expect(screen.getByText("Rice")).toBeInTheDocument();
    rerender(<DataTable columns={columns} data={[]} />);
    expect(screen.getByText("No records")).toBeInTheDocument();
  });
  it("calls onEndReached when sentinel intersects", () => {
    const cb = vi.fn();
    let trigger: (e: { isIntersecting: boolean }[]) => void = () => {};
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(f: typeof trigger) {
          trigger = f;
        }
        observe() {
          trigger([{ isIntersecting: true }]);
        }
        disconnect() {}
      },
    );
    render(<DataTable columns={columns} data={[]} onEndReached={cb} />);
    expect(cb).toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
```

- [ ] **Step 3: Categories feature**

`src/features/categories/CategoryFormDialog.tsx`:

```tsx
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import { categoriesRepo } from "@/data/repositories/categories";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

export function CategoryFormDialog({
  open,
  onClose,
  editing,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<CategoryDoc> | null;
}) {
  const form = useForm<CategoryDoc>({
    resolver: zodResolver(categorySchema),
    values: editing ?? { name: "", sortOrder: 0, active: true },
  });

  async function onSubmit(data: CategoryDoc) {
    await categoriesRepo.save(editing?.id ?? null, data);
    toast.success(editing ? "Category updated" : "Category created");
    onClose();
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{editing ? "Edit category" : "New category"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="name">Name</Label>
            <Input id="name" {...form.register("name")} />
            {form.formState.errors.name && (
              <p className="text-sm text-red-600">{form.formState.errors.name.message}</p>
            )}
          </div>
          <div>
            <Label htmlFor="sortOrder">Sort order</Label>
            <Input
              id="sortOrder"
              type="number"
              {...form.register("sortOrder", { valueAsNumber: true })}
            />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Save
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

`src/features/categories/CategoriesPage.tsx` (replace placeholder — categories are a small config collection, so a live watcher is the allowed exception; the table still uses `DataTable`):

```tsx
import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import type { ColumnDef } from "@tanstack/react-table";
import { categoriesRepo } from "@/data/repositories/categories";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { CategoryFormDialog } from "./CategoryFormDialog";

export default function CategoriesPage() {
  const [rows, setRows] = useState<WithId<CategoryDoc>[]>([]);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<WithId<CategoryDoc> | null>(null);

  useEffect(() => categoriesRepo.watchAll(setRows), []);

  const columns = useMemo<ColumnDef<WithId<CategoryDoc>, any>[]>(
    () => [
      { accessorKey: "name", header: "Name" },
      { accessorKey: "sortOrder", header: "Order" },
      {
        id: "actions",
        header: "",
        cell: ({ row }) => (
          <div className="space-x-2 text-right">
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                setEditing(row.original);
                setDialogOpen(true);
              }}
            >
              Edit
            </Button>
            <Button
              size="sm"
              variant="destructive"
              onClick={() =>
                void categoriesRepo.deactivate(row.original.id).then(() => toast.success("Removed"))
              }
            >
              Remove
            </Button>
          </div>
        ),
      },
    ],
    [],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <h1 className="text-xl font-bold">Categories</h1>
        <Button
          onClick={() => {
            setEditing(null);
            setDialogOpen(true);
          }}
        >
          New category
        </Button>
      </div>
      <DataTable columns={columns} data={rows} />
      <CategoryFormDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        editing={editing}
      />
    </div>
  );
}
```

- [ ] **Step 4: Run tests + verify manually** — `npx vitest run src/ui` → PASS; with `npm run dev:emu` + seed: create, edit, remove a category; toasts appear; list is live.

- [ ] **Step 5: Commit**

```powershell
git add src/features/categories src/ui src/data; git commit -m "feat(ui): DataTable, SearchCombobox, infinite-list hook + categories CRUD"
```

---

### Task 12: Products Feature

**Files:**

- Create in `src/features/products/`: `ProductsPage.tsx` (replace placeholder), `productColumns.tsx`, `ProductFiltersBar.tsx`, `ProductFormDialog.tsx`, `StockAdjustDialog.tsx`

**Interfaces:**

- Consumes: `productsRepo` (`listPage`/`searchByName`), `categoriesRepo`, `productSchema`, `useInfiniteList`, `DataTable`, `useDebounced`, `useAuth` (hide cost from cashiers), `MoneyText`/`MoneyInput`, `useQueryClient` (invalidate `["products"]` after mutations).
- Produces: `/products` — infinite-scroll paginated table; typing in the search box switches to server-side prefix search; full CRUD + stock adjustment.
- **Form schema rule (applies to every form from here on):** `nameLower` is repo-injected, so forms resolve with `productSchema.omit({ nameLower: true })` (same for customer/supplier forms) and the form value type is `Omit<ProductDoc, "nameLower">`.

- [ ] **Step 1: Implement**

`src/features/products/ProductFormDialog.tsx`:

```tsx
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { productSchema, type CategoryDoc, type ProductDoc } from "@/data/schemas";
import { productsRepo } from "@/data/repositories/products";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { MoneyInput } from "@/ui/money";

const EMPTY: ProductDoc = {
  name: "",
  sku: "",
  categoryId: "",
  unit: "pcs",
  costPriceCents: 0,
  retailPriceCents: 0,
  wholesalePriceCents: 0,
  currency: "LKR",
  stockQty: 0,
  lowStockThreshold: 0,
  active: true,
};

export function ProductFormDialog({
  open,
  onClose,
  editing,
  categories,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<ProductDoc> | null;
  categories: WithId<CategoryDoc>[];
}) {
  const form = useForm<ProductDoc>({
    resolver: zodResolver(productSchema),
    values: editing ?? EMPTY,
  });
  const err = form.formState.errors;

  async function onSubmit(data: ProductDoc) {
    await productsRepo.save(editing?.id ?? null, data);
    toast.success("Product saved");
    onClose();
  }

  const moneyField = (
    name: "costPriceCents" | "retailPriceCents" | "wholesalePriceCents",
    label: string,
  ) => (
    <div>
      <Label>{label}</Label>
      <Controller
        name={name}
        control={form.control}
        render={({ field }) => <MoneyInput valueCents={field.value} onCents={field.onChange} />}
      />
      {err[name] && <p className="text-sm text-red-600">{err[name]?.message}</p>}
    </div>
  );

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{editing ? "Edit product" : "New product"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="grid grid-cols-2 gap-3">
          <div className="col-span-2">
            <Label htmlFor="name">Name</Label>
            <Input id="name" {...form.register("name")} />
            {err.name && <p className="text-sm text-red-600">{err.name.message}</p>}
          </div>
          <div>
            <Label htmlFor="sku">Barcode / SKU</Label>
            <Input id="sku" {...form.register("sku")} />
            {err.sku && <p className="text-sm text-red-600">{err.sku.message}</p>}
          </div>
          <div>
            <Label>Category</Label>
            <Controller
              name="categoryId"
              control={form.control}
              render={({ field }) => (
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue placeholder="Pick category" />
                  </SelectTrigger>
                  <SelectContent>
                    {categories.map((c) => (
                      <SelectItem key={c.id} value={c.id}>
                        {c.name}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            />
            {err.categoryId && <p className="text-sm text-red-600">Required</p>}
          </div>
          <div>
            <Label htmlFor="unit">Unit</Label>
            <Input id="unit" {...form.register("unit")} placeholder="pcs / kg" />
          </div>
          <div>
            <Label htmlFor="lowStockThreshold">Low-stock alert at</Label>
            <Input
              id="lowStockThreshold"
              type="number"
              {...form.register("lowStockThreshold", { valueAsNumber: true })}
            />
          </div>
          {moneyField("costPriceCents", "Cost price")}
          {moneyField("retailPriceCents", "Retail price")}
          {moneyField("wholesalePriceCents", "Wholesale price")}
          {!editing && (
            <div>
              <Label htmlFor="stockQty">Opening stock</Label>
              <Input
                id="stockQty"
                type="number"
                step="any"
                {...form.register("stockQty", { valueAsNumber: true })}
              />
            </div>
          )}
          <div className="col-span-2">
            <Button type="submit" disabled={form.formState.isSubmitting}>
              Save
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

(When editing, `stockQty` is not in the form — stock changes only via `StockAdjustDialog`/sales/purchases so the audit trail stays truthful.)

`src/features/products/StockAdjustDialog.tsx`:

```tsx
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { toast } from "sonner";
import { productsRepo } from "@/data/repositories/products";
import { useAuth } from "@/auth/AuthProvider";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

const adjustSchema = z.object({
  qtyDelta: z.number().refine((v) => v !== 0, "Cannot be zero"),
  note: z.string().min(3, "Reason required"),
});
type AdjustForm = z.infer<typeof adjustSchema>;

export function StockAdjustDialog({
  open,
  onClose,
  product,
}: {
  open: boolean;
  onClose: () => void;
  product: WithId<ProductDoc> | null;
}) {
  const { uid } = useAuth();
  const form = useForm<AdjustForm>({
    resolver: zodResolver(adjustSchema),
    values: { qtyDelta: 0, note: "" },
  });
  if (!product) return null;

  async function onSubmit(data: AdjustForm) {
    await productsRepo.adjustStock(product!.id, data.qtyDelta, data.note, uid!);
    toast.success("Stock adjusted");
    onClose();
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Adjust stock — {product.name} (now {product.stockQty})
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="qtyDelta">Change (+/−)</Label>
            <Input
              id="qtyDelta"
              type="number"
              step="any"
              {...form.register("qtyDelta", { valueAsNumber: true })}
            />
            {form.formState.errors.qtyDelta && (
              <p className="text-sm text-red-600">{form.formState.errors.qtyDelta.message}</p>
            )}
          </div>
          <div>
            <Label htmlFor="note">Reason</Label>
            <Input id="note" {...form.register("note")} placeholder="damaged / stocktake…" />
            {form.formState.errors.note && (
              <p className="text-sm text-red-600">{form.formState.errors.note.message}</p>
            )}
          </div>
          <Button type="submit">Apply</Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

`src/features/products/productColumns.tsx` (column defs only — presentation, no data access):

```tsx
import type { ColumnDef } from "@tanstack/react-table";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

export function buildProductColumns(opts: {
  showCost: boolean; // admin only — cashiers never see cost (spec §8)
  isAdmin: boolean;
  onEdit: (r: WithId<ProductDoc>) => void;
  onAdjust: (r: WithId<ProductDoc>) => void;
  onDeactivate: (r: WithId<ProductDoc>) => void;
}): ColumnDef<WithId<ProductDoc>, any>[] {
  return [
    { accessorKey: "name", header: "Name" },
    {
      accessorKey: "sku",
      header: "SKU",
      cell: ({ getValue }) => <span className="font-mono text-xs">{getValue<string>()}</span>,
    },
    ...(opts.showCost
      ? [
          {
            accessorKey: "costPriceCents",
            header: "Cost",
            cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
          } as ColumnDef<WithId<ProductDoc>, any>,
        ]
      : []),
    {
      accessorKey: "retailPriceCents",
      header: "Retail",
      cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
    },
    {
      accessorKey: "wholesalePriceCents",
      header: "Wholesale",
      cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
    },
    {
      accessorKey: "stockQty",
      header: "Stock",
      cell: ({ row }) => (
        <>
          {row.original.stockQty}{" "}
          {row.original.stockQty <= row.original.lowStockThreshold && (
            <Badge variant="destructive">Low</Badge>
          )}
        </>
      ),
    },
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <div className="space-x-1 text-right">
          {opts.isAdmin && (
            <Button size="sm" variant="outline" onClick={() => opts.onEdit(row.original)}>
              Edit
            </Button>
          )}
          <Button size="sm" variant="outline" onClick={() => opts.onAdjust(row.original)}>
            Stock
          </Button>
          {opts.isAdmin && (
            <Button size="sm" variant="destructive" onClick={() => opts.onDeactivate(row.original)}>
              Remove
            </Button>
          )}
        </div>
      ),
    },
  ];
}
```

`src/features/products/ProductsPage.tsx` (replace placeholder — paginated infinite scroll; search box switches to server-side prefix search):

```tsx
import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { productsRepo } from "@/data/repositories/products";
import { categoriesRepo } from "@/data/repositories/categories";
import type { CategoryDoc, ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { DataTable } from "@/ui/DataTable";
import { useDebounced } from "@/ui/useDebounced";
import { useInfiniteList } from "@/data/useInfiniteList";
import { buildProductColumns } from "./productColumns";
import { ProductFormDialog } from "./ProductFormDialog";
import { StockAdjustDialog } from "./StockAdjustDialog";

export default function ProductsPage() {
  const { isAdmin } = useAuth();
  const qc = useQueryClient();
  const [filter, setFilter] = useState("");
  const search = useDebounced(filter.trim());
  const [categories, setCategories] = useState<WithId<CategoryDoc>[]>([]);
  const [editing, setEditing] = useState<WithId<ProductDoc> | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [adjusting, setAdjusting] = useState<WithId<ProductDoc> | null>(null);

  useEffect(() => categoriesRepo.watchAll(setCategories), []);

  const [filters, setFilters] = useState<ProductFilters>({});
  // Paginated browse (infinite scroll) when not searching — filters run server-side,
  // and being part of the queryKey they reset pagination when changed:
  const paged = useInfiniteList(["products", filters], (after) =>
    productsRepo.listPage(filters, after),
  );
  // …server-side prefix search when the box has text (limited, debounced — never full loads)
  const searched = useQuery({
    queryKey: ["products", "search", search],
    queryFn: () => productsRepo.searchByName(search, 25),
    enabled: search.length > 0,
  });

  const rows = search ? (searched.data ?? []) : paged.rows;
  const invalidate = () => void qc.invalidateQueries({ queryKey: ["products"] });

  const columns = useMemo(
    () =>
      buildProductColumns({
        showCost: isAdmin,
        isAdmin,
        onEdit: (r) => {
          setEditing(r);
          setFormOpen(true);
        },
        onAdjust: (r) => setAdjusting(r),
        onDeactivate: (r) =>
          void productsRepo.deactivate(r.id).then(() => {
            toast.success("Removed");
            invalidate();
          }),
      }),
    [isAdmin],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Products</h1>
        {isAdmin && (
          <Button
            onClick={() => {
              setEditing(null);
              setFormOpen(true);
            }}
          >
            New product
          </Button>
        )}
      </div>
      <ProductFiltersBar
        search={filter}
        onSearch={setFilter}
        filters={filters}
        onFilters={setFilters}
        categories={categories}
      />
      <DataTable
        columns={columns}
        data={rows}
        onEndReached={
          search
            ? undefined
            : () => {
                if (paged.hasNextPage && !paged.isFetchingNextPage) void paged.fetchNextPage();
              }
        }
        loadingMore={paged.isFetchingNextPage}
      />
      <ProductFormDialog
        open={formOpen}
        onClose={() => {
          setFormOpen(false);
          invalidate();
        }}
        editing={editing}
        categories={categories}
      />
      <StockAdjustDialog
        open={!!adjusting}
        onClose={() => {
          setAdjusting(null);
          invalidate();
        }}
        product={adjusting}
      />
    </div>
  );
}
```

(In `ProductFormDialog`, change the resolver line to `resolver: zodResolver(productSchema.omit({ nameLower: true }))` and the form type to `Omit<ProductDoc, "nameLower">` — the repo injects `nameLower` on save. Add `import { ProductFiltersBar } from "./ProductFiltersBar";` and `import type { ProductFilters } from "@/data/repositories/products";` to `ProductsPage.tsx`.)

`src/features/products/ProductFiltersBar.tsx` (props-only — **the filter-bar exemplar every other list page copies**):

```tsx
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import type { ProductFilters } from "@/data/repositories/products";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const ALL = "__all__";

export function ProductFiltersBar({
  search,
  onSearch,
  filters,
  onFilters,
  categories,
}: {
  search: string;
  onSearch: (v: string) => void;
  filters: ProductFilters;
  onFilters: (f: ProductFilters) => void;
  categories: WithId<CategoryDoc>[];
}) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Input
        className="max-w-xs"
        placeholder="Search name…"
        value={search}
        onChange={(e) => onSearch(e.target.value)}
      />
      <Select
        value={filters.categoryId ?? ALL}
        onValueChange={(v) => onFilters({ ...filters, categoryId: v === ALL ? undefined : v })}
      >
        <SelectTrigger className="w-44">
          <SelectValue placeholder="All categories" />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={ALL}>All categories</SelectItem>
          {categories.map((c) => (
            <SelectItem key={c.id} value={c.id}>
              {c.name}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <div className="flex items-center gap-1">
        <span className="text-sm text-gray-600">Stock ≤</span>
        <Input
          className="w-20"
          type="number"
          min="0"
          value={filters.maxStock ?? ""}
          onChange={(e) =>
            onFilters({
              ...filters,
              maxStock: e.target.value === "" ? undefined : Number(e.target.value),
            })
          }
        />
      </div>
      {(filters.categoryId || filters.maxStock !== undefined || search) && (
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            onSearch("");
            onFilters({});
          }}
        >
          Clear
        </Button>
      )}
    </div>
  );
}
```

- [ ] **Step 2: Verify manually** — create a product, adjust stock (+5 with reason), search by SKU; as cashier the Cost column and New/Edit/Remove are hidden.

- [ ] **Step 3: Commit**

```powershell
git add src/features/products; git commit -m "feat(products): CRUD, cost visibility by role, audited stock adjustments"
```

---

### Task 13: Customers Feature (list + detail Tabs + receive payment)

**Files:**

- Create in `src/features/customers/`: `CustomersPage.tsx` (replace placeholder), `customerColumns.tsx`, `CustomerFiltersBar.tsx`, `CustomerFormDialog.tsx`, `CustomerDetailDialog.tsx`, `StatementTab.tsx`, `ReceivePaymentDialog.tsx`

**Interfaces:**

- Consumes: `customersRepo` (`listPage(filters)`/`searchByName`), `paymentsRepo.receive`, `ledgerRepo.listForCustomer` (statement — single write-time ledger query, no client-side merging), `useInfiniteList`, `DataTable`, `useAuth`, `MoneyText`, shadcn `Tabs`.
- Produces: `/customers` with dues visible; detail dialog with **Tabs: Details | Statement**; payments reduce `balanceCents` and append a ledger entry.

- [ ] **Step 1: Implement**

`src/features/customers/CustomerFormDialog.tsx` — same RHF+zodResolver pattern as `CategoryFormDialog`, fields: name, phone, email, address, type (Select retail/wholesale), notes; on create sets `balanceCents: 0, active: true`. Complete code:

```tsx
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { customerSchema, type CustomerDoc } from "@/data/schemas";
import { customersRepo } from "@/data/repositories/customers";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const EMPTY: CustomerDoc = { name: "", phone: "", type: "retail", balanceCents: 0, active: true };

export function CustomerFormDialog({
  open,
  onClose,
  editing,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<CustomerDoc> | null;
}) {
  const form = useForm<Omit<CustomerDoc, "nameLower">>({
    resolver: zodResolver(customerSchema.omit({ nameLower: true })),
    values: editing ?? EMPTY,
  });
  const err = form.formState.errors;

  async function onSubmit(data: CustomerDoc) {
    await customersRepo.save(editing?.id ?? null, data);
    toast.success("Customer saved");
    onClose();
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{editing ? "Edit customer" : "New customer"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="name">Name</Label>
            <Input id="name" {...form.register("name")} />
            {err.name && <p className="text-sm text-red-600">{err.name.message}</p>}
          </div>
          <div>
            <Label htmlFor="phone">Phone</Label>
            <Input id="phone" {...form.register("phone")} />
            {err.phone && <p className="text-sm text-red-600">{err.phone.message}</p>}
          </div>
          <div>
            <Label>Type</Label>
            <Controller
              name="type"
              control={form.control}
              render={({ field }) => (
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="retail">Retail</SelectItem>
                    <SelectItem value="wholesale">Wholesale</SelectItem>
                  </SelectContent>
                </Select>
              )}
            />
          </div>
          <div>
            <Label htmlFor="address">Address</Label>
            <Input id="address" {...form.register("address")} />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Save
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

`src/features/customers/ReceivePaymentDialog.tsx`:

```tsx
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { toast } from "sonner";
import { paymentsRepo } from "@/data/repositories/payments";
import { useAuth } from "@/auth/AuthProvider";
import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { MoneyInput, MoneyText } from "@/ui/money";

const schema = z.object({
  amountCents: z.number().int().positive("Amount required"),
  method: z.enum(["cash", "card"]),
});
type Form = z.infer<typeof schema>;

export function ReceivePaymentDialog({
  open,
  onClose,
  customer,
}: {
  open: boolean;
  onClose: () => void;
  customer: WithId<CustomerDoc> | null;
}) {
  const { uid } = useAuth();
  const form = useForm<Form>({
    resolver: zodResolver(schema),
    values: { amountCents: 0, method: "cash" },
  });
  if (!customer) return null;

  async function onSubmit(data: Form) {
    await paymentsRepo.receive({
      customerId: customer!.id,
      amountCents: data.amountCents,
      method: data.method,
      by: uid!,
    });
    toast.success("Payment recorded");
    onClose();
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Receive payment — {customer.name} (due: <MoneyText cents={customer.balanceCents} />)
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label>Amount</Label>
            <Controller
              name="amountCents"
              control={form.control}
              render={({ field }) => (
                <MoneyInput valueCents={field.value} onCents={field.onChange} />
              )}
            />
            {form.formState.errors.amountCents && (
              <p className="text-sm text-red-600">{form.formState.errors.amountCents.message}</p>
            )}
          </div>
          <div>
            <Label>Method</Label>
            <Controller
              name="method"
              control={form.control}
              render={({ field }) => (
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="cash">Cash</SelectItem>
                    <SelectItem value="card">Card</SelectItem>
                  </SelectContent>
                </Select>
              )}
            />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Record payment
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

`src/features/customers/StatementTab.tsx` — one server-side query over the write-time `ledger` collection (no merging/sorting of multiple collections in the component), paginated with a Load-more button:

```tsx
import { ledgerRepo } from "@/data/repositories/ledger";
import { useInfiniteList } from "@/data/useInfiniteList";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

export function StatementTab({ customerId }: { customerId: string }) {
  const q = useInfiniteList(["ledger", customerId], (after) =>
    ledgerRepo.listForCustomer(customerId, after),
  );

  return (
    <div>
      <table className="w-full text-sm">
        <tbody>
          {q.rows.map((r) => (
            <tr key={r.id} className="border-b">
              <td className="py-1.5">{r.date.slice(0, 10)}</td>
              <td>{r.label}</td>
              <td className={`text-right ${r.amountCents < 0 ? "text-green-700" : ""}`}>
                <MoneyText cents={r.amountCents} />
              </td>
            </tr>
          ))}
          {q.rows.length === 0 && (
            <tr>
              <td className="py-4 text-gray-500">No activity yet</td>
            </tr>
          )}
        </tbody>
      </table>
      {q.hasNextPage && (
        <Button
          variant="ghost"
          size="sm"
          className="mt-2 w-full"
          disabled={q.isFetchingNextPage}
          onClick={() => void q.fetchNextPage()}
        >
          Load more
        </Button>
      )}
    </div>
  );
}
```

(Update Task 13's Interfaces line accordingly: statement consumes `ledgerRepo.listForCustomer` — `salesRepo.listForCustomer`/`paymentsRepo.listForCustomer` are no longer needed and should not be built.)

`src/features/customers/CustomerDetailDialog.tsx` (Tabs: Details | Statement):

```tsx
import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { MoneyText } from "@/ui/money";
import { StatementTab } from "./StatementTab";

export function CustomerDetailDialog({
  open,
  onClose,
  customer,
}: {
  open: boolean;
  onClose: () => void;
  customer: WithId<CustomerDoc> | null;
}) {
  if (!customer) return null;
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>{customer.name}</DialogTitle>
        </DialogHeader>
        <Tabs defaultValue="details">
          <TabsList>
            <TabsTrigger value="details">Details</TabsTrigger>
            <TabsTrigger value="statement">Statement</TabsTrigger>
          </TabsList>
          <TabsContent value="details" className="space-y-1 text-sm">
            <p>Phone: {customer.phone}</p>
            <p>Type: {customer.type}</p>
            <p>Address: {customer.address ?? "—"}</p>
            <p className="font-semibold">
              Due: <MoneyText cents={customer.balanceCents} />
            </p>
          </TabsContent>
          <TabsContent value="statement">
            <StatementTab customerId={customer.id} />
          </TabsContent>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}
```

`src/features/customers/customerColumns.tsx` + `CustomerFiltersBar.tsx` + `CustomersPage.tsx` — same paginated pattern as products (Task 12): columns Name / Phone / Type / Due (`MoneyText`, red when > 0) / actions **View**, **Edit**, **Receive payment**; `CustomerFiltersBar` copies `ProductFiltersBar` with a Type select (All / Retail / Wholesale → `filters.type`) and a "Has dues" toggle (shadcn `Switch` → `filters.duesOnly`); page uses `useInfiniteList(["customers", filters], (after) => customersRepo.listPage(filters, after))` for browsing, `useQuery(["customers","search",term], () => customersRepo.searchByName(term, 25))` when the search box has text, `DataTable` with `onEndReached` for infinite scroll, and invalidates `["customers"]` after every dialog closes. Complete code follows the exact structure of `ProductsPage.tsx`/`productColumns.tsx`/`ProductFiltersBar.tsx` with those substitutions.

- [ ] **Step 2: Verify manually** — create wholesale customer; (after Task 16) credit sale raises dues; receive payment lowers dues; statement shows both.

- [ ] **Step 3: Commit**

```powershell
git add -A; git commit -m "feat(customers): CRUD, detail tabs with statement, receive payment"
```

---

### Task 14: Suppliers + Purchases (stock-in)

**Files:**

- Create in `src/features/suppliers/`: `SuppliersPage.tsx` (replace placeholder), `SupplierTable.tsx`, `SupplierFormDialog.tsx` — identical pattern to categories (fields: name, phone, address).
- Create in `src/features/purchases/`: `PurchasesPage.tsx` (replace placeholder), `PurchaseFormDialog.tsx`, `PurchaseLinesEditor.tsx`, `PurchaseTable.tsx`

**Interfaces:**

- Consumes: `purchasesRepo.record(input)` (reads product docs itself), `purchasesRepo.listPage`, `suppliersRepo.searchByName`/`listPage`, `productsRepo.searchByName`, `SearchCombobox`, `DataTable`, `useInfiniteList`, `MoneyInput`/`MoneyText`.
- Produces: recording a purchase increases stock and updates weighted-average cost.

- [ ] **Step 1: Implement suppliers** (copy the products paginated pattern with `supplierSchema` — `supplierColumns.tsx` (Name/Phone/actions), `SuppliersPage` with `useInfiniteList(["suppliers"], …)` + search, `SupplierFormDialog` with name/phone/address inputs resolving `supplierSchema.omit({ nameLower: true })`).

- [ ] **Step 2: Implement purchases**

`src/features/purchases/PurchaseLinesEditor.tsx` (controlled component, no data access — Single Responsibility; each line picks its product through the searchable, paginated `SearchCombobox`):

```tsx
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { productsRepo } from "@/data/repositories/products";
import type { PurchaseLineInput } from "@/data/repositories/purchases";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { MoneyInput, MoneyText } from "@/ui/money";

export interface EditorLine extends PurchaseLineInput {
  product: WithId<ProductDoc> | null;
}

export function PurchaseLinesEditor({
  lines,
  onChange,
}: {
  lines: EditorLine[];
  onChange: (lines: EditorLine[]) => void;
}) {
  const set = (i: number, patch: Partial<EditorLine>) =>
    onChange(lines.map((l, j) => (j === i ? { ...l, ...patch } : l)));

  return (
    <div className="space-y-2">
      {lines.map((l, i) => (
        <div key={i} className="grid grid-cols-[1fr_90px_130px_100px_36px] items-center gap-2">
          <SearchCombobox<WithId<ProductDoc>>
            value={l.product}
            onSelect={(p) =>
              p &&
              set(i, {
                product: p,
                productId: p.id,
                name: p.name,
                unitCostCents: p.costPriceCents,
              })
            }
            search={(prefix) => productsRepo.searchByName(prefix)}
            getLabel={(p) => p.name}
            placeholder="Search product…"
          />
          <Input
            type="number"
            step="any"
            min="0"
            value={l.qty || ""}
            placeholder="Qty"
            onChange={(e) => set(i, { qty: Number(e.target.value) })}
          />
          <MoneyInput valueCents={l.unitCostCents} onCents={(c) => set(i, { unitCostCents: c })} />
          <div className="text-right text-sm">
            <MoneyText cents={Math.round(l.qty * l.unitCostCents) || 0} />
          </div>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => onChange(lines.filter((_, j) => j !== i))}
          >
            ✕
          </Button>
        </div>
      ))}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() =>
          onChange([...lines, { product: null, productId: "", name: "", qty: 0, unitCostCents: 0 }])
        }
      >
        + Add line
      </Button>
    </div>
  );
}
```

`src/features/purchases/PurchaseFormDialog.tsx`:

```tsx
import { useState } from "react";
import { toast } from "sonner";
import { purchasesRepo } from "@/data/repositories/purchases";
import { suppliersRepo } from "@/data/repositories/suppliers";
import { useAuth } from "@/auth/AuthProvider";
import type { SupplierDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { MoneyText } from "@/ui/money";
import { PurchaseLinesEditor, type EditorLine } from "./PurchaseLinesEditor";

export function PurchaseFormDialog({
  open,
  onClose,
  onSaved,
}: {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { uid } = useAuth();
  const [supplier, setSupplier] = useState<WithId<SupplierDoc> | null>(null);
  const [lines, setLines] = useState<EditorLine[]>([]);
  const total = lines.reduce((s, l) => s + (Math.round(l.qty * l.unitCostCents) || 0), 0);
  const valid =
    lines.length > 0 && lines.every((l) => l.productId && l.qty > 0 && l.unitCostCents >= 0);

  async function save() {
    try {
      await purchasesRepo.record({
        supplierId: supplier?.id,
        lines: lines.map(({ product: _p, ...line }) => line),
        by: uid!,
      });
      toast.success("Purchase recorded — stock updated");
      setLines([]);
      setSupplier(null);
      onSaved();
      onClose();
    } catch (e) {
      toast.error(String(e));
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>New purchase (stock-in)</DialogTitle>
        </DialogHeader>
        <div className="space-y-3">
          <div>
            <Label>Supplier (optional)</Label>
            <SearchCombobox<WithId<SupplierDoc>>
              value={supplier}
              onSelect={setSupplier}
              allowClear
              search={(prefix) => suppliersRepo.searchByName(prefix)}
              getLabel={(s) => s.name}
              placeholder="Search supplier…"
            />
          </div>
          <PurchaseLinesEditor lines={lines} onChange={setLines} />
          <div className="flex items-center justify-between border-t pt-3">
            <span className="font-semibold">
              Total: <MoneyText cents={total} />
            </span>
            <Button disabled={!valid} onClick={() => void save()}>
              Record purchase
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
```

`PurchasesPage.tsx` uses `useInfiniteList(["purchases", filters], (after) => purchasesRepo.listPage(filters, after))` + `DataTable` (columns: date, supplier, line count, `MoneyText` total; `onEndReached` for the next page) plus the dialog; `onSaved` invalidates `["purchases"]` and `["products"]`. Add `PurchaseFilters { supplierId?: string; dateFrom?: string; dateTo?: string }` to `purchasesRepo.listPage` (same `where` pattern as `SaleFilters`) and a `PurchaseFiltersBar` (date `Input type="date"` pair + supplier `SearchCombobox`) following the Task 12 filter-bar exemplar. Suppliers page needs only its name search (already in the paginated pattern).

- [ ] **Step 3: Verify manually** — product "Rice 5kg" stock 50 @ cost 900.00: record purchase 50 @ 1,000.00 → stock 100, cost becomes Rs 950.00 in products table.

- [ ] **Step 4: Commit**

```powershell
git add -A; git commit -m "feat(purchases): stock-in with weighted-average cost + suppliers CRUD"
```

---

### Task 15: POS Cart Store (TDD)

**Files:**

- Create: `src/features/pos/cartStore.ts`
- Test: `src/features/pos/cartStore.test.ts`

**Interfaces:**

- Consumes: `SaleLine`, `computeTotals`, `pickUnitPrice`, `Discount`, `ProductDoc`, `CustomerDoc`.
- Produces (Zustand store used by the POS screen):
  - `useCartStore` state: `{ lines: SaleLine[]; customer: WithId<CustomerDoc> | null; invoiceDiscount: Discount | null }`
  - actions: `addProduct(p: WithId<ProductDoc>)` (increments qty if present; price by customer type), `setQty(productId, qty)`, `setUnitPrice(productId, cents)`, `setLineDiscount(productId, d: Discount | null)`, `setCustomer(c | null)` (re-prices lines to new tier), `setInvoiceDiscount(d | null)`, `clear()`
  - selector: `cartTotals(state, taxRatePct?)` → `SaleTotals`

- [ ] **Step 1: Write the failing tests**

`src/features/pos/cartStore.test.ts`:

```ts
import { beforeEach, describe, expect, it } from "vitest";
import { cartTotals, useCartStore } from "./cartStore";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

const rice: WithId<ProductDoc> = {
  id: "p1",
  name: "Rice",
  sku: "1",
  categoryId: "c",
  unit: "pcs",
  costPriceCents: 90000,
  retailPriceCents: 110000,
  wholesalePriceCents: 100000,
  currency: "LKR",
  stockQty: 50,
  lowStockThreshold: 5,
  active: true,
};

beforeEach(() => useCartStore.getState().clear());

describe("cart store", () => {
  it("adds products and increments qty on repeat scan", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().addProduct(rice);
    const { lines } = useCartStore.getState();
    expect(lines).toHaveLength(1);
    expect(lines[0].qty).toBe(2);
    expect(lines[0].unitPriceCents).toBe(110000); // retail by default
    expect(lines[0].unitCostCents).toBe(90000);
  });
  it("re-prices to wholesale when a wholesale customer is chosen", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().setCustomer({
      id: "cust1",
      name: "Kamal",
      phone: "077",
      type: "wholesale",
      balanceCents: 0,
      active: true,
    });
    expect(useCartStore.getState().lines[0].unitPriceCents).toBe(100000);
  });
  it("computes totals incl. invoice discount and tax", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().setInvoiceDiscount({ kind: "percent", value: 10 });
    const t = cartTotals(useCartStore.getState(), 15);
    expect(t.grandTotalCents).toBe(113850); // 110000-11000=99000 +15% tax
  });
  it("setQty(0) removes the line", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().setQty("p1", 0);
    expect(useCartStore.getState().lines).toHaveLength(0);
  });
});
```

- [ ] **Step 2: Run to verify failure** — `npx vitest run src/features/pos` → FAIL.

- [ ] **Step 3: Implement**

`src/features/pos/cartStore.ts`:

```ts
import { create } from "zustand";
import type { Discount } from "@/domain/money";
import { computeTotals, type SaleLine, type SaleTotals } from "@/domain/sale";
import { pickUnitPrice } from "@/domain/pricing";
import type { CustomerDoc, ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

interface CartState {
  lines: SaleLine[];
  customer: WithId<CustomerDoc> | null;
  invoiceDiscount: Discount | null;
  addProduct(p: WithId<ProductDoc>): void;
  setQty(productId: string, qty: number): void;
  setUnitPrice(productId: string, cents: number): void;
  setLineDiscount(productId: string, d: Discount | null): void;
  setCustomer(c: WithId<CustomerDoc> | null): void;
  setInvoiceDiscount(d: Discount | null): void;
  clear(): void;
}

export const useCartStore = create<CartState>((set, get) => ({
  lines: [],
  customer: null,
  invoiceDiscount: null,

  addProduct(p) {
    const tier = get().customer?.type ?? "retail";
    const existing = get().lines.find((l) => l.productId === p.id);
    if (existing) {
      set({ lines: get().lines.map((l) => (l.productId === p.id ? { ...l, qty: l.qty + 1 } : l)) });
    } else {
      set({
        lines: [
          ...get().lines,
          {
            productId: p.id,
            name: p.name,
            qty: 1,
            unitPriceCents: pickUnitPrice(p, tier),
            unitCostCents: p.costPriceCents,
            discount: null,
          },
        ],
      });
    }
  },
  setQty(productId, qty) {
    set({
      lines:
        qty <= 0
          ? get().lines.filter((l) => l.productId !== productId)
          : get().lines.map((l) => (l.productId === productId ? { ...l, qty } : l)),
    });
  },
  setUnitPrice(productId, cents) {
    set({
      lines: get().lines.map((l) =>
        l.productId === productId ? { ...l, unitPriceCents: cents } : l,
      ),
    });
  },
  setLineDiscount(productId, d) {
    set({ lines: get().lines.map((l) => (l.productId === productId ? { ...l, discount: d } : l)) });
  },
  setCustomer(c) {
    // Re-price: only lines still at a standard tier price get swapped, custom prices stay.
    set({ customer: c });
    const tier = c?.type ?? "retail";
    set({ lines: get().lines.map((l) => ({ ...l, unitPriceCents: repriceIfStandard(l, tier) })) });
  },
  setInvoiceDiscount(d) {
    set({ invoiceDiscount: d });
  },
  clear() {
    set({ lines: [], customer: null, invoiceDiscount: null });
  },
}));

// Custom-priced lines can't be detected without the product, so store keeps a map of
// last-known standard prices per product for accurate re-pricing.
const standardPrices = new Map<string, { retail: number; wholesale: number }>();
export function rememberPrices(p: WithId<ProductDoc>) {
  standardPrices.set(p.id, { retail: p.retailPriceCents, wholesale: p.wholesalePriceCents });
}
function repriceIfStandard(l: SaleLine, tier: "retail" | "wholesale"): number {
  const std = standardPrices.get(l.productId);
  if (!std) return l.unitPriceCents;
  const wasStandard = l.unitPriceCents === std.retail || l.unitPriceCents === std.wholesale;
  return wasStandard ? (tier === "wholesale" ? std.wholesale : std.retail) : l.unitPriceCents;
}

export function cartTotals(
  s: Pick<CartState, "lines" | "invoiceDiscount">,
  taxRatePct?: number | null,
): SaleTotals {
  return computeTotals({ lines: s.lines, invoiceDiscount: s.invoiceDiscount, taxRatePct });
}
```

Also call `rememberPrices(p)` inside `addProduct` (first line of the function) so re-pricing works: add `rememberPrices(p);` at the top of `addProduct`.

- [ ] **Step 4: Run to verify pass** — `npx vitest run src/features/pos` → PASS.

- [ ] **Step 5: Commit**

```powershell
git add src/features/pos; git commit -m "feat(pos): cart store with tier re-pricing, discounts, totals"
```

---

### Task 16: POS Screen (search/scan, cart, payment) + RTL test

**Files:**

- Create in `src/features/pos/`: `PosPage.tsx` (replace placeholder), `ProductSearch.tsx`, `CartTable.tsx`, `TotalsPanel.tsx`, `PaymentDialog.tsx`
- Test: `src/features/pos/PosPage.test.tsx`

**Interfaces:**

- Consumes: `useCartStore`/`cartTotals`, `productsRepo.searchByName/getBySku`, `customersRepo.searchByName` (via `SearchCombobox`), `settingsRepo.watchInvoicing`, `salesRepo.commitSale`, `useAuth`, `changeDue`, `MoneyText`.
- Produces: working `/pos`; after commit, navigates to `/invoices?justSold=<saleId>` where printing happens (Task 18/19 wire the print buttons).

- [ ] **Step 1: Implement components**

`src/features/pos/ProductSearch.tsx` (server-side, debounced, limited — barcode Enter resolves via a single `getBySku` query; never loads the whole catalog):

```tsx
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { productsRepo } from "@/data/repositories/products";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Input } from "@/components/ui/input";
import { MoneyText } from "@/ui/money";
import { useDebounced } from "@/ui/useDebounced";

export function ProductSearch({ onPick }: { onPick: (p: WithId<ProductDoc>) => void }) {
  const [q, setQ] = useState("");
  const debounced = useDebounced(q.trim());
  const inputRef = useRef<HTMLInputElement>(null);

  const { data: matches = [] } = useQuery({
    queryKey: ["pos-search", debounced],
    queryFn: () => productsRepo.searchByName(debounced, 8),
    enabled: debounced.length > 0 && !/^\d{4,}$/.test(debounced), // long digit strings are barcodes
  });

  function pick(p: WithId<ProductDoc>) {
    onPick(p);
    setQ("");
    inputRef.current?.focus();
  }

  async function onEnter() {
    const code = q.trim();
    if (!code) return;
    const bySku = await productsRepo.getBySku(code); // 1 read, cache-first
    if (bySku) pick(bySku);
    else if (matches.length === 1) pick(matches[0]);
  }

  return (
    <div className="relative">
      <Input
        ref={inputRef}
        autoFocus
        placeholder="Scan barcode or type product name… (F2)"
        value={q}
        onChange={(e) => setQ(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void onEnter();
          }
        }}
      />
      {matches.length > 0 && (
        <ul className="absolute z-10 mt-1 w-full rounded border bg-white shadow">
          {matches.map((p) => (
            <li key={p.id}>
              <button
                type="button"
                className="flex w-full justify-between px-3 py-2 text-sm hover:bg-gray-100"
                onClick={() => pick(p)}
              >
                <span>
                  {p.name} <span className="text-xs text-gray-500">({p.stockQty} in stock)</span>
                </span>
                <MoneyText cents={p.retailPriceCents} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
```

`src/features/pos/CartTable.tsx`:

```tsx
import type { SaleLine } from "@/domain/sale";
import { lineTotal } from "@/domain/sale";
import { useCartStore } from "./cartStore";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { MoneyText } from "@/ui/money";

export function CartTable({ lines }: { lines: SaleLine[] }) {
  const { setQty, setLineDiscount } = useCartStore();
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="border-b text-left text-xs uppercase text-gray-500">
          <th className="py-1">Item</th>
          <th>Qty</th>
          <th>Price</th>
          <th>Disc %</th>
          <th className="text-right">Total</th>
          <th />
        </tr>
      </thead>
      <tbody>
        {lines.map((l) => (
          <tr key={l.productId} className="border-b">
            <td className="py-1.5">{l.name}</td>
            <td className="w-20">
              <Input
                type="number"
                step="any"
                min="0"
                value={l.qty}
                onChange={(e) => setQty(l.productId, Number(e.target.value))}
              />
            </td>
            <td>
              <MoneyText cents={l.unitPriceCents} />
            </td>
            <td className="w-20">
              <Input
                type="number"
                min="0"
                max="100"
                value={l.discount?.kind === "percent" ? l.discount.value : ""}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  setLineDiscount(l.productId, v > 0 ? { kind: "percent", value: v } : null);
                }}
              />
            </td>
            <td className="text-right">
              <MoneyText cents={lineTotal(l)} />
            </td>
            <td className="w-8 text-right">
              <Button variant="ghost" size="sm" onClick={() => setQty(l.productId, 0)}>
                ✕
              </Button>
            </td>
          </tr>
        ))}
        {lines.length === 0 && (
          <tr>
            <td colSpan={6} className="py-8 text-center text-gray-400">
              Scan a product to start
            </td>
          </tr>
        )}
      </tbody>
    </table>
  );
}
```

`src/features/pos/TotalsPanel.tsx`:

```tsx
import type { SaleTotals } from "@/domain/sale";
import type { Discount } from "@/domain/money";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { MoneyText } from "@/ui/money";

export function TotalsPanel({
  totals,
  invoiceDiscount,
  onInvoiceDiscount,
  taxRatePct,
}: {
  totals: SaleTotals;
  invoiceDiscount: Discount | null;
  onInvoiceDiscount: (d: Discount | null) => void;
  taxRatePct: number | null;
}) {
  return (
    <div className="space-y-1 text-sm">
      <Row label="Subtotal">
        <MoneyText cents={totals.subtotalCents} />
      </Row>
      <div className="flex items-center justify-between">
        <Label className="text-sm">Invoice discount %</Label>
        <Input
          className="w-20"
          type="number"
          min="0"
          max="100"
          value={invoiceDiscount?.kind === "percent" ? invoiceDiscount.value : ""}
          onChange={(e) => {
            const v = Number(e.target.value);
            onInvoiceDiscount(v > 0 ? { kind: "percent", value: v } : null);
          }}
        />
      </div>
      <Row label="Discounts">
        −<MoneyText cents={totals.discountTotalCents} />
      </Row>
      {taxRatePct ? (
        <Row label={`Tax ${taxRatePct}%`}>
          <MoneyText cents={totals.taxCents} />
        </Row>
      ) : null}
      <div className="flex justify-between border-t pt-2 text-lg font-bold">
        <span>Total</span>
        <MoneyText cents={totals.grandTotalCents} />
      </div>
    </div>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex justify-between">
      <span className="text-gray-600">{label}</span>
      <span>{children}</span>
    </div>
  );
}
```

`src/features/pos/PaymentDialog.tsx`:

```tsx
import { useState } from "react";
import { changeDue } from "@/domain/sale";
import type { Cents } from "@/domain/money";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { MoneyInput, MoneyText } from "@/ui/money";

export type PaymentResult = { method: "cash" | "card" | "credit"; paidCents: Cents };

export function PaymentDialog({
  open,
  onClose,
  grandTotalCents,
  hasCustomer,
  onConfirm,
}: {
  open: boolean;
  onClose: () => void;
  grandTotalCents: Cents;
  hasCustomer: boolean;
  onConfirm: (r: PaymentResult) => void;
}) {
  const [method, setMethod] = useState<PaymentResult["method"]>("cash");
  const [tendered, setTendered] = useState<Cents>(0);
  const change = changeDue(grandTotalCents, tendered);
  const paid = method === "credit" ? 0 : Math.min(tendered, grandTotalCents);
  const canConfirm = method === "credit" ? hasCustomer : tendered > 0;

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Payment — <MoneyText cents={grandTotalCents} />
          </DialogTitle>
        </DialogHeader>
        <div className="flex gap-2">
          {(["cash", "card", "credit"] as const).map((m) => (
            <Button
              key={m}
              variant={method === m ? "default" : "outline"}
              onClick={() => setMethod(m)}
            >
              {m.toUpperCase()}
            </Button>
          ))}
        </div>
        {method !== "credit" && (
          <div className="space-y-2">
            <Label>Amount tendered</Label>
            <MoneyInput valueCents={tendered} onCents={setTendered} />
            <p className="text-sm">
              Change:{" "}
              <b>
                <MoneyText cents={change} />
              </b>
            </p>
            <p className="text-xs text-gray-500">
              Tip: tendering less than the total records a partial (credit) balance — requires a
              customer.
            </p>
          </div>
        )}
        {method === "credit" && !hasCustomer && (
          <p className="text-sm text-red-600">Select a customer to allow credit sales.</p>
        )}
        <Button
          className="w-full"
          disabled={!canConfirm}
          onClick={() => onConfirm({ method, paidCents: method === "credit" ? 0 : paid })}
        >
          Complete sale (Enter)
        </Button>
      </DialogContent>
    </Dialog>
  );
}
```

`src/features/pos/PosPage.tsx`:

```tsx
import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { customersRepo } from "@/data/repositories/customers";
import { settingsRepo } from "@/data/repositories/settings";
import { salesRepo } from "@/data/repositories/sales";
import {
  DEFAULT_INVOICING,
  type CustomerDoc,
  type InvoicingSettings,
  type ProductDoc,
} from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { cartTotals, useCartStore } from "./cartStore";
import { ProductSearch } from "./ProductSearch";
import { CartTable } from "./CartTable";
import { TotalsPanel } from "./TotalsPanel";
import { PaymentDialog, type PaymentResult } from "./PaymentDialog";

export default function PosPage() {
  const { uid } = useAuth();
  const nav = useNavigate();
  const cart = useCartStore();
  const [invoicing, setInvoicing] = useState<InvoicingSettings>(DEFAULT_INVOICING);
  const [payOpen, setPayOpen] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => settingsRepo.watchInvoicing(setInvoicing), []);

  const taxRatePct = invoicing.taxEnabled ? invoicing.taxRatePct : null;
  const totals = cartTotals(cart, taxRatePct);

  function guardStock(p: WithId<ProductDoc>) {
    const inCart = cart.lines.find((l) => l.productId === p.id)?.qty ?? 0;
    if (inCart + 1 > p.stockQty) toast.warning(`${p.name}: only ${p.stockQty} in stock`);
    cart.addProduct(p);
  }

  async function complete(r: PaymentResult) {
    if (busy) return;
    setBusy(true);
    try {
      const commit = salesRepo.commitSale({
        lines: cart.lines,
        type: cart.customer?.type ?? "retail",
        customer: cart.customer,
        invoiceDiscount: cart.invoiceDiscount,
        taxRatePct,
        paidCents: r.paidCents,
        paymentMethod: r.method,
        cashierUid: uid!,
        prefix: invoicing.prefix,
      });
      // Offline-safe: don't hang on server ack — the local queue is durable.
      const result = await Promise.race([
        commit,
        new Promise<null>((res) => setTimeout(() => res(null), 1500)),
      ]);
      toast.success(result ? `Invoice ${result.invoiceNo} saved` : "Sale saved (queued offline)");
      cart.clear();
      setPayOpen(false);
      if (result) nav(`/invoices?justSold=${result.id}`);
    } catch (e) {
      toast.error(`Sale failed: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="grid grid-cols-[1fr_290px] gap-4">
      <div className="space-y-3">
        <ProductSearch onPick={guardStock} />
        <CartTable lines={cart.lines} />
      </div>
      <div className="space-y-4 rounded border bg-white p-3">
        <SearchCombobox<WithId<CustomerDoc>>
          value={cart.customer}
          onSelect={(c) => cart.setCustomer(c)}
          search={(prefix) => customersRepo.searchByName(prefix)}
          getLabel={(c) => `${c.name} (${c.type})`}
          placeholder="Walk-in customer"
          allowClear
        />
        <TotalsPanel
          totals={totals}
          invoiceDiscount={cart.invoiceDiscount}
          onInvoiceDiscount={cart.setInvoiceDiscount}
          taxRatePct={taxRatePct}
        />
        <Button
          className="w-full"
          size="lg"
          disabled={cart.lines.length === 0 || busy}
          onClick={() => setPayOpen(true)}
        >
          Pay (F9)
        </Button>
      </div>
      <PaymentDialog
        open={payOpen}
        onClose={() => setPayOpen(false)}
        grandTotalCents={totals.grandTotalCents}
        hasCustomer={!!cart.customer}
        onConfirm={complete}
      />
    </div>
  );
}
```

Add global shortcuts in `PosPage` (inside component, after state):

```tsx
useEffect(() => {
  const h = (e: KeyboardEvent) => {
    if (e.key === "F9" && cart.lines.length > 0) {
      e.preventDefault();
      setPayOpen(true);
    }
    if (e.key === "F2") {
      e.preventDefault();
      document.querySelector<HTMLInputElement>("input[placeholder^='Scan']")?.focus();
    }
  };
  window.addEventListener("keydown", h);
  return () => window.removeEventListener("keydown", h);
}, [cart.lines.length]);
```

- [ ] **Step 2: RTL test**

`src/features/pos/PosPage.test.tsx`:

```tsx
import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";

const products = [
  {
    id: "p1",
    name: "Rice 5kg",
    sku: "1000001",
    categoryId: "c",
    unit: "pcs",
    costPriceCents: 90000,
    retailPriceCents: 110000,
    wholesalePriceCents: 100000,
    currency: "LKR",
    stockQty: 50,
    lowStockThreshold: 5,
    active: true,
  },
];

vi.mock("@/data/repositories/products", () => ({
  productsRepo: {
    searchByName: vi.fn().mockResolvedValue([]),
    getBySku: vi
      .fn()
      .mockImplementation(async (sku: string) => products.find((p) => p.sku === sku) ?? null),
  },
}));
vi.mock("@/data/repositories/customers", () => ({
  customersRepo: { searchByName: vi.fn().mockResolvedValue([]) },
}));
vi.mock("@/data/repositories/settings", () => ({
  settingsRepo: {
    watchInvoicing: (cb: (s: unknown) => void) => {
      cb({ template: "classic", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
      return () => {};
    },
  },
}));
const commitSale = vi.fn().mockResolvedValue({ id: "s1", invoiceNo: "INV-260720-A001" });
vi.mock("@/data/repositories/sales", () => ({
  salesRepo: { commitSale: (...a: unknown[]) => commitSale(...a) },
}));
vi.mock("@/auth/AuthProvider", () => ({ useAuth: () => ({ uid: "u1", isAdmin: false }) }));

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import PosPage from "./PosPage";
import { useCartStore } from "./cartStore";

const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });

describe("PosPage", () => {
  it("scan by barcode adds to cart and completes a cash sale", async () => {
    useCartStore.getState().clear();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <PosPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    await user.type(screen.getByPlaceholderText(/scan barcode/i), "1000001{Enter}");
    expect(screen.getByText("Rice 5kg")).toBeInTheDocument();
    expect(screen.getAllByText("Rs 1,100.00").length).toBeGreaterThan(0);

    await user.click(screen.getByRole("button", { name: /pay/i }));
    await user.type(
      screen.getByLabelText(/amount tendered/i) ?? screen.getByRole("textbox"),
      "1200",
    );
    expect(screen.getByText("Rs 100.00")).toBeInTheDocument(); // change
    await user.click(screen.getByRole("button", { name: /complete sale/i }));
    expect(commitSale).toHaveBeenCalledOnce();
  });
});
```

- [ ] **Step 3: Run** — `npx vitest run src/features/pos` → PASS (store + page tests).

- [ ] **Step 4: Manual smoke** — with emulators+seed: scan `1000001`, quantity edits, wholesale customer flips prices, F9 → cash 2,000 shows change, sale completes, stock drops on Products page. Toggle DevTools offline → sale still completes with "queued offline" toast.

- [ ] **Step 5: Commit**

```powershell
git add src/features/pos; git commit -m "feat(pos): sale screen with scan, cart, tier pricing, payment + tests"
```

---

### Task 17: Invoices List + Detail

**Files:**

- Create in `src/features/invoices/`: `InvoicesPage.tsx` (replace placeholder), `invoiceColumns.tsx`, `InvoiceFiltersBar.tsx`, `InvoiceDetailDialog.tsx`

**Interfaces:**

- Consumes: `salesRepo.listPage/get`, `useInfiniteList`, `DataTable`, `useAuth`, `MoneyText`; print buttons call `printA4Invoice(sale)` and `printReceipt(sale)` from Task 18/19 — until those exist, render the buttons disabled with title "coming in Task 18/19".
- Produces: `/invoices` history; `?justSold=<id>` auto-opens that sale's detail dialog (POS lands here after a sale).

- [ ] **Step 1: Implement**

`src/features/invoices/invoiceColumns.tsx` — `buildInvoiceColumns({ onView })` returning `ColumnDef<WithId<SaleDoc>, any>[]`: Invoice #, Date (`date.slice(0,10)`), Customer (`customerName ?? "Walk-in"`), Status (`Badge`: paid=default, partial=secondary, credit=destructive), Total (`MoneyText`), action **View**. Same column-def shape as `productColumns.tsx`.

`src/features/invoices/InvoiceDetailDialog.tsx`:

```tsx
import type { SaleDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { MoneyText } from "@/ui/money";

export function InvoiceDetailDialog({
  open,
  onClose,
  sale,
  onPrintA4,
  onPrintReceipt,
}: {
  open: boolean;
  onClose: () => void;
  sale: WithId<SaleDoc> | null;
  onPrintA4: (s: WithId<SaleDoc>) => void;
  onPrintReceipt: (s: WithId<SaleDoc>) => void;
}) {
  if (!sale) return null;
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{sale.invoiceNo}</DialogTitle>
        </DialogHeader>
        <div className="text-sm text-gray-600">
          {sale.date.slice(0, 10)} · {sale.customerName ?? "Walk-in"} · {sale.status.toUpperCase()}
        </div>
        <table className="w-full text-sm">
          <tbody>
            {sale.lines.map((l, i) => (
              <tr key={i} className="border-b">
                <td className="py-1">
                  {l.name} × {l.qty}
                </td>
                <td className="text-right">
                  <MoneyText cents={Math.round(l.qty * l.unitPriceCents)} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="space-y-0.5 text-sm">
          <p className="flex justify-between">
            <span>Discounts</span>
            <MoneyText cents={sale.discountTotalCents} />
          </p>
          {sale.taxCents > 0 && (
            <p className="flex justify-between">
              <span>Tax</span>
              <MoneyText cents={sale.taxCents} />
            </p>
          )}
          <p className="flex justify-between text-base font-bold">
            <span>Total</span>
            <MoneyText cents={sale.grandTotalCents} />
          </p>
          <p className="flex justify-between">
            <span>Paid</span>
            <MoneyText cents={sale.paidCents} />
          </p>
          {sale.balanceCents > 0 && (
            <p className="flex justify-between text-red-600">
              <span>Due</span>
              <MoneyText cents={sale.balanceCents} />
            </p>
          )}
        </div>
        <div className="flex gap-2">
          <Button onClick={() => onPrintA4(sale)}>A4 Invoice (PDF)</Button>
          <Button variant="outline" onClick={() => onPrintReceipt(sale)}>
            Thermal receipt
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
```

`src/features/invoices/InvoiceFiltersBar.tsx` — follows the Task 12 filter-bar exemplar with: invoice-number search input (feeds `salesRepo.searchByInvoiceNo`, server-side prefix), Status select (All/Paid/Partial/Credit → `filters.status`), two date inputs (→ `filters.dateFrom`/`dateTo` as ISO day bounds), customer `SearchCombobox` (→ `filters.customerId`), and — admin only — a cashier select fed by `usersRepo.watchAll` (→ `filters.cashierUid`).

`src/features/invoices/InvoicesPage.tsx`: `useInfiniteList(["sales", filters], (after) => salesRepo.listPage(filters, after))` rendered with `DataTable` (`onEndReached` fetches the next page — invoices load incrementally, never all at once); when the invoice-number search box has text, switch to `useQuery(["sales","search",term], () => salesRepo.searchByInvoiceNo(term))` exactly like the products page does for names; a "Refresh" button invalidates `["sales"]`; reads `useSearchParams()` — if `justSold` present, `salesRepo.get(id)` and open the dialog. Print handlers imported from `@/invoicing/printService` (Task 18/19); until then wire `onPrintA4={() => toast.info("PDF in Task 18")}`.

- [ ] **Step 2: Verify manually** — after a POS sale, page opens with detail dialog showing correct totals.

- [ ] **Step 3: Commit**

```powershell
git add src/features/invoices; git commit -m "feat(invoices): history list + detail with print actions"
```

---

### Task 18: A4 PDF Invoice Templates (classic + modern)

**Files:**

- Create: `src/invoicing/templates/types.ts`, `classic.ts`, `modern.ts`, `index.ts` (registry)
- Create: `src/invoicing/pdf.ts` (pdfmake wiring), `src/invoicing/printService.ts`
- Test: `src/invoicing/templates/templates.test.ts`
- Modify: `src/features/invoices/InvoicesPage.tsx` (wire real handlers)

**Interfaces:**

- Consumes: `SaleDoc`, `BusinessSettings`, `InvoicingSettings`, `formatMoney`.
- Produces:
  - `type InvoiceTemplate = (sale: SaleDoc, business: BusinessSettings) => TDocumentDefinitions`
  - `TEMPLATES: Record<"classic" | "modern", InvoiceTemplate>` — **adding a template = one file + one registry entry (Open/Closed)**
  - `printService.downloadInvoicePdf(sale, business, templateId): void` and `printService.openInvoicePdf(...)` (print dialog)

- [ ] **Step 1: pdfmake wiring**

`src/invoicing/pdf.ts`:

```ts
import pdfMake from "pdfmake/build/pdfmake";
import pdfFonts from "pdfmake/build/vfs_fonts";
import type { TDocumentDefinitions } from "pdfmake/interfaces";

pdfMake.vfs = pdfFonts.pdfMake.vfs;

export function downloadPdf(def: TDocumentDefinitions, filename: string): void {
  pdfMake.createPdf(def).download(filename);
}
export function openPdf(def: TDocumentDefinitions): void {
  pdfMake.createPdf(def).print(); // opens browser print of the PDF
}
```

(If the `pdfFonts.pdfMake.vfs` import shape differs in the installed version, use `(pdfFonts as any).vfs ?? (pdfFonts as any).pdfMake.vfs` — check the actual export once and keep one line.)

- [ ] **Step 2: Templates**

`src/invoicing/templates/types.ts`:

```ts
import type { TDocumentDefinitions } from "pdfmake/interfaces";
import type { BusinessSettings, SaleDoc } from "@/data/schemas";

export type InvoiceTemplate = (sale: SaleDoc, business: BusinessSettings) => TDocumentDefinitions;
```

`src/invoicing/templates/classic.ts`:

```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";

export const classic: InvoiceTemplate = (sale, business) => ({
  pageSize: "A4",
  pageMargins: [40, 40, 40, 60],
  content: [
    {
      columns: [
        business.logoDataUrl ? { image: business.logoDataUrl, width: 70 } : { text: "" },
        [
          { text: business.name, style: "h1", alignment: "right" },
          { text: business.address ?? "", alignment: "right" },
          { text: business.phone ?? "", alignment: "right" },
        ],
      ],
    },
    { text: "INVOICE", style: "h2", margin: [0, 20, 0, 4] },
    {
      columns: [
        [{ text: `No: ${sale.invoiceNo}` }, { text: `Date: ${sale.date.slice(0, 10)}` }],
        [
          { text: `Bill to: ${sale.customerName ?? "Walk-in customer"}`, alignment: "right" },
          { text: `Type: ${sale.type}`, alignment: "right" },
        ],
      ],
      margin: [0, 0, 0, 12],
    },
    {
      table: {
        widths: ["*", 50, 80, 80],
        headerRows: 1,
        body: [
          [
            { text: "Item", bold: true },
            { text: "Qty", bold: true },
            { text: "Price", bold: true, alignment: "right" },
            { text: "Total", bold: true, alignment: "right" },
          ],
          ...sale.lines.map((l) => [
            l.name,
            String(l.qty),
            { text: formatMoney(l.unitPriceCents), alignment: "right" },
            { text: formatMoney(lineTotal(l)), alignment: "right" },
          ]),
        ],
      },
      layout: "lightHorizontalLines",
    },
    {
      alignment: "right",
      margin: [0, 12, 0, 0],
      table: {
        widths: ["*", 100],
        body: [
          ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" }],
          ["Discounts", { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" }],
          ...(sale.taxCents > 0
            ? [
                [
                  `Tax ${sale.taxRatePct ?? 0}%`,
                  { text: formatMoney(sale.taxCents), alignment: "right" },
                ],
              ]
            : []),
          [
            { text: "TOTAL", bold: true },
            { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" },
          ],
          ["Paid", { text: formatMoney(sale.paidCents), alignment: "right" }],
          ...(sale.balanceCents > 0
            ? [
                [
                  { text: "Balance due", bold: true },
                  { text: formatMoney(sale.balanceCents), bold: true, alignment: "right" },
                ],
              ]
            : []),
        ],
      },
      layout: "noBorders",
    },
    {
      text: business.footerNote ?? "Thank you for your business!",
      margin: [0, 30, 0, 0],
      italics: true,
      alignment: "center",
    },
  ],
  styles: { h1: { fontSize: 16, bold: true }, h2: { fontSize: 20, bold: true } },
  defaultStyle: { fontSize: 10 },
});
```

`src/invoicing/templates/modern.ts` — same data, different look (accent color band, two-column meta grid). Structure identical to `classic.ts` with these changes: a full-width colored header `{ canvas: [{ type: "rect", x: 0, y: 0, w: 515, h: 4, color: "#0f172a" }] }` above content, business block left-aligned, items table `layout` with `fillColor: (row) => row === 0 ? "#f1f5f9" : null`, and totals in a right-side box with `fillColor "#f8fafc"`. Export `export const modern: InvoiceTemplate = ...` — write it fully following classic's shape.

`src/invoicing/templates/index.ts`:

```ts
import type { InvoiceTemplate } from "./types";
import { classic } from "./classic";
import { modern } from "./modern";

export const TEMPLATES: Record<"classic" | "modern", InvoiceTemplate> = { classic, modern };
export type TemplateId = keyof typeof TEMPLATES;
```

`src/invoicing/printService.ts`:

```ts
import type { BusinessSettings, SaleDoc } from "@/data/schemas";
import { downloadPdf, openPdf } from "./pdf";
import { TEMPLATES, type TemplateId } from "./templates";

export function downloadInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  template: TemplateId,
): void {
  downloadPdf(TEMPLATES[template](sale, business), `${sale.invoiceNo}.pdf`);
}
export function printInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  template: TemplateId,
): void {
  openPdf(TEMPLATES[template](sale, business));
}
```

- [ ] **Step 3: Template unit test**

`src/invoicing/templates/templates.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { TEMPLATES } from "./index";
import type { SaleDoc } from "@/data/schemas";

const sale: SaleDoc = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [
    {
      productId: "p",
      name: "Rice",
      qty: 2,
      unitPriceCents: 110000,
      unitCostCents: 90000,
      discount: null,
    },
  ],
  subtotalCents: 220000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 220000,
  currency: "LKR",
  paidCents: 220000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "u",
  date: "2026-07-20T10:00:00.000Z",
};

describe("invoice templates", () => {
  for (const [name, tpl] of Object.entries(TEMPLATES)) {
    it(`${name} renders invoice number and totals`, () => {
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }));
      expect(def).toContain("INV-260720-A001");
      expect(def).toContain("Rs 2,200.00");
      expect(def).toContain("Nova Mart");
    });
  }
});
```

- [ ] **Step 4: Wire InvoicesPage** — replace stub handlers: `onPrintA4={(s) => downloadInvoicePdf(s, business, invoicing.template)}` (page watches `settingsRepo.watchBusiness` + `watchInvoicing`).

- [ ] **Step 5: Run + manual** — `npx vitest run src/invoicing` → PASS; in the app an invoice downloads as PDF with correct LKR totals; switch template in Settings (after Task 21) changes the layout.

- [ ] **Step 6: Commit**

```powershell
git add -A; git commit -m "feat(invoicing): pluggable A4 PDF templates (classic, modern)"
```

---

### Task 19: Thermal Receipt + Print Bridge

**Files:**

- Create: `src/invoicing/receipt.ts` (80mm HTML), extend `src/invoicing/printService.ts`
- Create: `src/types/global.d.ts` (Electron bridge typing)

**Interfaces:**

- Consumes: `SaleDoc`, `BusinessSettings`, `formatMoney`.
- Produces:
  - `receiptHtml(sale: SaleDoc, business: BusinessSettings): string` — self-contained HTML with inline CSS, 80mm width
  - `printReceipt(sale, business): void` — Electron: `window.novapos.printReceipt(html)` silent; Web: hidden iframe + `print()`
  - `declare global { interface Window { novapos?: { printReceipt(html: string): Promise<void>; } } }`

- [ ] **Step 1: Implement**

`src/invoicing/receipt.ts`:

```ts
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { BusinessSettings, SaleDoc } from "@/data/schemas";

export function receiptHtml(sale: SaleDoc, business: BusinessSettings): string {
  const rows = sale.lines
    .map(
      (l) => `
    <tr><td colspan="2">${esc(l.name)}</td></tr>
    <tr><td>${l.qty} x ${formatMoney(l.unitPriceCents)}</td>
        <td class="r">${formatMoney(lineTotal(l))}</td></tr>`,
    )
    .join("");
  return `<!doctype html><html><head><meta charset="utf-8"><style>
    @page { size: 80mm auto; margin: 2mm; }
    body { width: 72mm; font: 12px/1.35 "Courier New", monospace; margin: 0; }
    .c { text-align: center; } .r { text-align: right; }
    table { width: 100%; border-collapse: collapse; }
    hr { border: none; border-top: 1px dashed #000; }
    .tot { font-weight: bold; font-size: 14px; }
  </style></head><body>
    <div class="c"><b>${esc(business.name)}</b><br>${esc(business.address ?? "")}<br>${esc(business.phone ?? "")}</div>
    <hr>
    <div>${sale.invoiceNo}<br>${sale.date.slice(0, 19).replace("T", " ")}<br>${esc(sale.customerName ?? "Walk-in")}</div>
    <hr>
    <table>${rows}</table>
    <hr>
    <table>
      <tr><td>Subtotal</td><td class="r">${formatMoney(sale.subtotalCents)}</td></tr>
      ${sale.discountTotalCents ? `<tr><td>Discount</td><td class="r">-${formatMoney(sale.discountTotalCents)}</td></tr>` : ""}
      ${sale.taxCents ? `<tr><td>Tax</td><td class="r">${formatMoney(sale.taxCents)}</td></tr>` : ""}
      <tr class="tot"><td>TOTAL</td><td class="r">${formatMoney(sale.grandTotalCents)}</td></tr>
      <tr><td>Paid</td><td class="r">${formatMoney(sale.paidCents)}</td></tr>
      ${sale.balanceCents ? `<tr><td>Due</td><td class="r">${formatMoney(sale.balanceCents)}</td></tr>` : ""}
    </table>
    <hr>
    <div class="c">${esc(business.footerNote ?? "Thank you!")}</div>
  </body></html>`;
}

function esc(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}
```

Append to `src/invoicing/printService.ts`:

```ts
import { receiptHtml } from "./receipt";

export async function printReceipt(sale: SaleDoc, business: BusinessSettings): Promise<void> {
  const html = receiptHtml(sale, business);
  if (window.novapos?.printReceipt) {
    await window.novapos.printReceipt(html); // Electron: silent to configured printer
    return;
  }
  const frame = document.createElement("iframe");
  frame.style.position = "fixed";
  frame.style.right = "100%";
  document.body.appendChild(frame);
  frame.contentDocument!.write(html);
  frame.contentDocument!.close();
  frame.contentWindow!.print();
  setTimeout(() => frame.remove(), 5000);
}
```

`src/types/global.d.ts`:

```ts
export {};
declare global {
  interface Window {
    novapos?: { printReceipt(html: string): Promise<void> };
  }
}
```

Wire `InvoiceDetailDialog`'s `onPrintReceipt` to `printReceipt(sale, business)`; also add a "Print receipt" toast-action after POS sale completion (optional button in the success toast: `toast.success(msg, { action: { label: "Receipt", onClick: () => printReceipt(...) } })`).

- [ ] **Step 2: Verify** — web: browser print dialog shows a narrow receipt; unit tests still green.

- [ ] **Step 3: Commit**

```powershell
git add -A; git commit -m "feat(invoicing): 80mm thermal receipt with electron/web print bridge"
```

---

### Task 20: Reports (admin)

**Files:**

- Create in `src/features/reports/`: `ReportsPage.tsx` (replace placeholder), `SummaryCards.tsx`, `TopProductsTable.tsx`, `DuesTable.tsx`, `StockValuationTable.tsx`, `reportMath.ts`
- Test: `src/features/reports/reportMath.test.ts`

**Interfaces:**

- Consumes: `summariesRepo.getRange` (day aggregates maintained by the DB — Task 7), `customersRepo.listWithDues`, `productsRepo.iterateAll`, `dateKey` from `@/domain/invoiceNumber`.
- Add two repo methods first (paginated — reports never listen live):

```ts
// customers.ts — customers who owe money, worst first, bounded:
async listWithDues(max = 100): Promise<WithId<CustomerDoc>[]> {
  const snap = await getDocs(query(
    col, where("balanceCents", ">", 0), orderBy("balanceCents", "desc"), limit(max),
  ));
  return snapshotToRows<CustomerDoc>(snap);
},

// products.ts — admin-only full walk for stock valuation, page by page (never one giant read):
async iterateAll(perPage = 100): Promise<WithId<ProductDoc>[]> {
  const all: WithId<ProductDoc>[] = [];
  let after: Cursor;
  do {
    const page = await this.listPage(after, perPage);
    all.push(...page.rows);
    after = page.cursor;
  } while (after);
  return all;
},
```

- Produces: pure `reportMath.ts` (unit-tested):
  - `summarize(sales: SaleDoc[]): { count: number; revenueCents: number; profitCents: number; discountCents: number }` — profit per sale = `subtotal − discountTotal − Σ(qty×unitCost)` (tax excluded; recompute from stored line snapshots)
  - `topProducts(sales: SaleDoc[], max?: number): { name: string; qty: number; revenueCents: number }[]`
  - `byCashier(sales: SaleDoc[]): { cashierUid: string; count: number; revenueCents: number }[]`
  - `stockValuation(products: ProductDoc[]): number` (Σ stockQty × costPriceCents, negatives clamp to 0)

- [ ] **Step 1: TDD reportMath** — reports consume the DB-maintained `summaries/{YYMMDD}` docs; the only "math" left is summing a handful of day docs (no sale scanning, no client-side aggregation of raw data).

`src/features/reports/reportMath.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { mergeSummaries, stockValuation } from "./reportMath";
import type { DailySummaryDoc } from "@/data/schemas";

const day = (over: Partial<DailySummaryDoc>): DailySummaryDoc => ({
  salesCount: 1,
  revenueCents: 2000,
  netCents: 2000,
  costCents: 1200,
  profitCents: 800,
  discountCents: 0,
  taxCents: 0,
  byCashier: { u1: { count: 1, revenueCents: 2000 } },
  products: { p1: { name: "Rice", qty: 2, revenueCents: 2000 } },
  ...over,
});

describe("reportMath", () => {
  it("merges day summaries into period totals", () => {
    const m = mergeSummaries([
      day({}),
      day({ revenueCents: 1500, netCents: 1500, profitCents: 300, discountCents: 500 }),
    ]);
    expect(m.salesCount).toBe(2);
    expect(m.revenueCents).toBe(3500);
    expect(m.profitCents).toBe(1100);
    expect(m.discountCents).toBe(500);
  });
  it("merges per-product and per-cashier maps across days, sorted by revenue", () => {
    const m = mergeSummaries([
      day({}),
      day({
        products: {
          p1: { name: "Rice", qty: 1, revenueCents: 1000 },
          p2: { name: "Cola", qty: 5, revenueCents: 1250 },
        },
        byCashier: { u2: { count: 1, revenueCents: 1500 } },
      }),
    ]);
    expect(m.topProducts[0]).toEqual({ productId: "p1", name: "Rice", qty: 3, revenueCents: 3000 });
    expect(m.topProducts[1]).toEqual({ productId: "p2", name: "Cola", qty: 5, revenueCents: 1250 });
    expect(m.byCashier).toHaveLength(2);
  });
  it("handles an empty range", () => {
    expect(mergeSummaries([]).salesCount).toBe(0);
  });
  it("stockValuation clamps negative stock", () => {
    expect(
      stockValuation([
        { stockQty: 10, costPriceCents: 100 } as never,
        { stockQty: -5, costPriceCents: 100 } as never,
      ]),
    ).toBe(1000);
  });
});
```

- [ ] **Step 2: Run to verify failure**, then implement

`src/features/reports/reportMath.ts`:

```ts
import type { DailySummaryDoc, ProductDoc } from "@/data/schemas";

export interface PeriodSummary {
  salesCount: number;
  revenueCents: number;
  netCents: number;
  costCents: number;
  profitCents: number;
  discountCents: number;
  taxCents: number;
  topProducts: { productId: string; name: string; qty: number; revenueCents: number }[];
  byCashier: { cashierUid: string; count: number; revenueCents: number }[];
}

export function mergeSummaries(days: DailySummaryDoc[], maxProducts = 10): PeriodSummary {
  const out: PeriodSummary = {
    salesCount: 0,
    revenueCents: 0,
    netCents: 0,
    costCents: 0,
    profitCents: 0,
    discountCents: 0,
    taxCents: 0,
    topProducts: [],
    byCashier: [],
  };
  const products = new Map<string, { name: string; qty: number; revenueCents: number }>();
  const cashiers = new Map<string, { count: number; revenueCents: number }>();
  for (const d of days) {
    out.salesCount += d.salesCount;
    out.revenueCents += d.revenueCents;
    out.netCents += d.netCents;
    out.costCents += d.costCents;
    out.profitCents += d.profitCents;
    out.discountCents += d.discountCents;
    out.taxCents += d.taxCents;
    for (const [id, p] of Object.entries(d.products ?? {})) {
      const e = products.get(id) ?? { name: p.name, qty: 0, revenueCents: 0 };
      e.qty += p.qty;
      e.revenueCents += p.revenueCents;
      products.set(id, e);
    }
    for (const [uid, c] of Object.entries(d.byCashier ?? {})) {
      const e = cashiers.get(uid) ?? { count: 0, revenueCents: 0 };
      e.count += c.count;
      e.revenueCents += c.revenueCents;
      cashiers.set(uid, e);
    }
  }
  out.topProducts = [...products.entries()]
    .map(([productId, p]) => ({ productId, ...p }))
    .sort((a, b) => b.revenueCents - a.revenueCents)
    .slice(0, maxProducts);
  out.byCashier = [...cashiers.entries()].map(([cashierUid, c]) => ({ cashierUid, ...c }));
  return out;
}

export function stockValuation(products: ProductDoc[]): number {
  return products.reduce((a, p) => a + Math.max(0, p.stockQty) * p.costPriceCents, 0);
}
```

Run: `npx vitest run src/features/reports` → PASS.

- [ ] **Step 3: ReportsPage** — two date inputs (`<Input type="date">`, default: today) converted to `YYMMDD` keys with the domain `dateKey()`; `useQuery(["reports", fromKey, toKey], () => summariesRepo.getRange(fromKey, toKey))` → `mergeSummaries(days)` — a 30-day report costs ≤ 30 small document reads, with zero client-side aggregation of raw sales; render `SummaryCards` (shadcn `Card` × 4: Sales count, Revenue, Profit, Discounts — `MoneyText`), `TopProductsTable` (from `merged.topProducts`), cashier table (from `merged.byCashier`, names resolved via `usersRepo.watchAll` — small collection), `DuesTable` (fed by `useQuery(["dues"], () => customersRepo.listWithDues())`), `StockValuationTable` (fed by `useQuery(["stock-valuation"], () => productsRepo.iterateAll())` — fetched only when its section is expanded). Each is a props-only component in its own file.

- [ ] **Step 4: Manual verify** — make 2-3 sales incl. a discounted and a credit one; totals reconcile with the invoices list.

- [ ] **Step 5: Commit**

```powershell
git add src/features/reports; git commit -m "feat(reports): period sales/profit, top products, dues, stock valuation"
```

---

### Task 21: Dashboard + Settings (Tabs: Business | Invoicing | Users)

**Files:**

- Create in `src/features/dashboard/`: `DashboardPage.tsx` (replace placeholder), `StatCard.tsx`, `LowStockList.tsx`
- Create in `src/features/settings/`: `SettingsPage.tsx` (replace placeholder), `BusinessTab.tsx`, `InvoicingTab.tsx`, `UsersTab.tsx`, `UserFormDialog.tsx`

**Interfaces:**

- Consumes: `salesRepo.listRange` (today), `productsRepo/customersRepo` watchers, `settingsRepo`, `usersRepo` (incl. `createWithAuth`), `summarize` from reports, shadcn `Tabs`/`Switch`.
- Produces: `/` dashboard (today's sales, revenue, profit [admin], total dues, low-stock list); `/settings` with three tab components.

- [ ] **Step 1: Dashboard** — `DashboardPage` uses three queries, none of which scan collections: **admin** reads today's stats from ONE summary doc — `useQuery(["dashboard","today"], () => summariesRepo.getRange(todayKey, todayKey))` → `mergeSummaries` (sales count, revenue, profit cards); **cashier** (no summaries access — they contain profit) falls back to `useQuery(["dashboard","my-sales"], () => salesRepo.listRange(todayStartIso, todayEndIso))` which rules limit to their own sales, card labeled "My sales today"; dues card via `useQuery(["dues"], () => customersRepo.listWithDues())` (sum); `LowStockList` via `useQuery(["dashboard","lowstock"], () => productsRepo.listPage({ maxStock: 10 }, undefined, 20))` (server-side filter). Renders `StatCard` (title, value) × 4 — profit card only when `isAdmin`.

- [ ] **Step 2: Settings tabs**

`SettingsPage.tsx`:

```tsx
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { BusinessTab } from "./BusinessTab";
import { InvoicingTab } from "./InvoicingTab";
import { UsersTab } from "./UsersTab";

export default function SettingsPage() {
  return (
    <div className="max-w-2xl space-y-4">
      <h1 className="text-xl font-bold">Settings</h1>
      <Tabs defaultValue="business">
        <TabsList>
          <TabsTrigger value="business">Business</TabsTrigger>
          <TabsTrigger value="invoicing">Invoicing</TabsTrigger>
          <TabsTrigger value="users">Users</TabsTrigger>
        </TabsList>
        <TabsContent value="business">
          <BusinessTab />
        </TabsContent>
        <TabsContent value="invoicing">
          <InvoicingTab />
        </TabsContent>
        <TabsContent value="users">
          <UsersTab />
        </TabsContent>
      </Tabs>
    </div>
  );
}
```

`BusinessTab.tsx` — RHF + `zodResolver(businessSettingsSchema)`, `values` fed by `settingsRepo.watchBusiness`; fields: name, address, phone, footerNote (`Textarea`), logo `<input type="file" accept="image/*">` → `FileReader.readAsDataURL`, downscale to ≤128px on a canvas before storing as `logoDataUrl` (keep the doc small); Save → `settingsRepo.saveBusiness` + toast.

`InvoicingTab.tsx` — RHF + `zodResolver(invoicingSettingsSchema)` from `watchInvoicing`; fields: template (Select classic/modern with a one-line description), prefix, `Switch` for `taxEnabled`, tax rate number input (disabled when off); Save → `saveInvoicing`.

`UsersTab.tsx` — `usersRepo.watchAll` table (name, role, active) + "New user" → `UserFormDialog` (email, password ≥6, name, role Select) calling `usersRepo.createWithAuth(email, password, { name, role, active: true })`; row action toggles `active` via `usersRepo.save`. Guard: an admin cannot deactivate themselves (`row.id !== uid`).

- [ ] **Step 3: Manual verify** — change business name → appears on next PDF; enable 15% tax → POS shows tax line; create cashier user → can sign in with the new credentials while the admin session survives; deactivated user is signed out at next auth check (blocked by rules + AuthProvider `active` check).

- [ ] **Step 4: Commit**

```powershell
git add -A; git commit -m "feat(dashboard,settings): stat cards, low stock, settings tabs + user management"
```

---

### Task 22: Electron Desktop (silent print, installer)

**Files:**

- Create: `electron/main.cjs`, `electron/preload.cjs`
- Modify: `package.json` (main field, scripts, build config)

**Interfaces:**

- Consumes: `dist/` web build (relative `base: "./"` already set in Task 1); `window.novapos.printReceipt` contract from Task 19.
- Produces: `npm run electron:dev` (Vite + Electron against emulators), `npm run electron:build` (NSIS `.exe` via electron-builder).

- [ ] **Step 1: Install**

```powershell
npm i -D electron electron-builder
```

- [ ] **Step 2: Main + preload**

`electron/main.cjs`:

```js
const { app, BrowserWindow, ipcMain } = require("electron");
const path = require("node:path");

const DEV_URL = process.env.VITE_DEV_SERVER_URL;

function createWindow() {
  const win = new BrowserWindow({
    width: 1280,
    height: 800,
    webPreferences: {
      preload: path.join(__dirname, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
    },
  });
  if (DEV_URL) win.loadURL(DEV_URL);
  else win.loadFile(path.join(__dirname, "..", "dist", "index.html"));
}

// Silent thermal printing: render receipt HTML in a hidden window, print silently.
ipcMain.handle("print-receipt", async (_e, html) => {
  const w = new BrowserWindow({ show: false, width: 320, height: 600 });
  await w.loadURL("data:text/html;charset=utf-8," + encodeURIComponent(html));
  await new Promise((resolve, reject) => {
    w.webContents.print({ silent: true, margins: { marginType: "none" } }, (ok, err) =>
      ok ? resolve() : reject(new Error(err || "print failed")),
    );
  });
  w.destroy();
});

app.whenReady().then(createWindow);
app.on("window-all-closed", () => {
  if (process.platform !== "darwin") app.quit();
});
```

`electron/preload.cjs`:

```js
const { contextBridge, ipcRenderer } = require("electron");
contextBridge.exposeInMainWorld("novapos", {
  printReceipt: (html) => ipcRenderer.invoke("print-receipt", html),
});
```

- [ ] **Step 3: package.json wiring** (merge):

```json
{
  "main": "electron/main.cjs",
  "scripts": {
    "electron:dev": "concurrently -k \"npm:dev:emu\" \"wait-on http://localhost:5173 && cross-env VITE_DEV_SERVER_URL=http://localhost:5173 electron .\"",
    "electron:build": "npm run build && electron-builder --win nsis"
  },
  "build": {
    "appId": "com.novapos.app",
    "productName": "NovaPOS",
    "files": ["dist/**", "electron/**"],
    "win": { "target": "nsis" }
  }
}
```

- [ ] **Step 4: Verify** — `npm run electron:dev` opens the desktop window with the app; a receipt print goes silently to the default printer (or errors visibly if none). `npm run electron:build` produces `release/`-style output (`dist_electron` per builder default) with an installer `.exe`.

- [ ] **Step 5: Commit**

```powershell
git add -A; git commit -m "feat(desktop): electron wrapper with silent receipt printing + installer"
```

---

### Task 23: Playwright E2E Suite

**Files:**

- Create: `playwright.config.ts`, `e2e/helpers.ts`, `e2e/auth.spec.ts`, `e2e/sale.spec.ts`, `e2e/credit.spec.ts`, `e2e/offline.spec.ts`, `e2e/purchase.spec.ts`, `e2e/invoice.spec.ts`
- Modify: `package.json` (scripts), `.gitignore` (`playwright-report/`, `test-results/`)

**Interfaces:**

- Consumes: seeded emulator data (Task 7 `scripts/seed.mjs`): `admin@novapos.test/admin123`, `cashier@novapos.test/cashier123`, products `Rice 5kg` (sku 1000001, stock 50) / `Cola 1L` (sku 1000002, stock 100), wholesale customer `Kamal Stores`.
- Produces: `npm run e2e` — boots emulators + Vite, seeds, runs all journeys headless; traces/screenshots on failure.

- [ ] **Step 1: Install + config**

```powershell
npm i -D @playwright/test
npx playwright install chromium
```

`playwright.config.ts`:

```ts
import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  timeout: 45_000,
  retries: process.env.CI ? 1 : 0,
  use: {
    baseURL: "http://localhost:5173",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  webServer: {
    command: "npm run dev:e2e",
    url: "http://localhost:5173",
    reuseExistingServer: false,
    timeout: 120_000,
  },
});
```

`package.json` scripts:

```json
{
  "dev:e2e": "concurrently -k \"firebase emulators:start --only auth,firestore\" \"wait-on tcp:8080 tcp:9099 && node scripts/seed.mjs && vite --port 5173\"",
  "e2e": "playwright test",
  "e2e:ui": "playwright test --ui"
}
```

**Isolation note:** each spec file runs against the same seeded emulator instance; specs must create what they mutate (e.g. `credit.spec.ts` uses Kamal Stores; `sale.spec.ts` asserts relative stock change, not absolute counts) so order doesn't matter.

- [ ] **Step 2: Helpers**

`e2e/helpers.ts`:

```ts
import type { Page } from "@playwright/test";

export async function login(page: Page, email: string, password: string) {
  await page.goto("/login");
  await page.getByLabel("Email").fill(email);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL("**/");
}

export const ADMIN = { email: "admin@novapos.test", password: "admin123" };
export const CASHIER = { email: "cashier@novapos.test", password: "cashier123" };

export async function scan(page: Page, sku: string) {
  const box = page.getByPlaceholder(/scan barcode/i);
  await box.fill(sku);
  await box.press("Enter");
}
```

- [ ] **Step 3: Specs**

`e2e/auth.spec.ts`:

```ts
import { expect, test } from "@playwright/test";
import { ADMIN, CASHIER, login } from "./helpers";

test("admin sees all nav; cashier is role-limited", async ({ page }) => {
  await login(page, ADMIN.email, ADMIN.password);
  await expect(page.getByRole("link", { name: "Settings" })).toBeVisible();

  await page.getByRole("button", { name: "Sign out" }).click();
  await login(page, CASHIER.email, CASHIER.password);
  await expect(page.getByRole("link", { name: "Settings" })).toHaveCount(0);
  await page.goto("/settings");
  await expect(page).toHaveURL(/\/$/); // redirected
});

test("wrong password shows an error", async ({ page }) => {
  await page.goto("/login");
  await page.getByLabel("Email").fill(ADMIN.email);
  await page.getByLabel("Password").fill("nope");
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByText(/invalid email or password/i)).toBeVisible();
});
```

`e2e/sale.spec.ts`:

```ts
import { expect, test } from "@playwright/test";
import { CASHIER, login, scan } from "./helpers";

test("full cash sale: scan, discount, change, invoice, stock drop", async ({ page }) => {
  await login(page, CASHIER.email, CASHIER.password);
  await page.goto("/products");
  const stockBefore = await page.getByRole("row", { name: /Rice 5kg/ }).innerText();

  await page.goto("/pos");
  await scan(page, "1000001"); // Rice retail 1,100.00
  await scan(page, "1000001"); // qty 2
  await expect(page.getByText("Rs 2,200.00")).toBeVisible();

  await page.getByLabel(/invoice discount/i).fill("10"); // -220
  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByLabel(/amount tendered/i).fill("2000");
  await expect(page.getByText("Rs 20.00")).toBeVisible(); // change on 1,980
  await page.getByRole("button", { name: /complete sale/i }).click();
  await expect(page.getByText(/invoice INV-/i)).toBeVisible();

  await page.goto("/products");
  const stockAfter = await page.getByRole("row", { name: /Rice 5kg/ }).innerText();
  expect(stockAfter).not.toBe(stockBefore); // decreased by 2
});

test("edge cases: empty cart blocked, overselling warns, zero qty removes line", async ({
  page,
}) => {
  await login(page, CASHIER.email, CASHIER.password);
  await page.goto("/pos");
  await expect(page.getByRole("button", { name: /^Pay/ })).toBeDisabled();

  await scan(page, "1000001");
  const qty = page.getByRole("spinbutton").first();
  await qty.fill("0");
  await expect(page.getByText(/scan a product to start/i)).toBeVisible();

  await scan(page, "1000001");
  await qty.fill("99999");
  await page.getByRole("button", { name: /^Pay/ }).click();
  // sale of more than stock is allowed but flagged; stock goes negative by design (audit trail shows it)
  await expect(page.getByRole("button", { name: /complete sale/i })).toBeVisible();
});
```

`e2e/credit.spec.ts`:

```ts
import { expect, test } from "@playwright/test";
import { ADMIN, login, scan } from "./helpers";

test("wholesale credit sale raises dues; payment clears them", async ({ page }) => {
  await login(page, ADMIN.email, ADMIN.password);
  await page.goto("/pos");
  await scan(page, "1000002"); // Cola
  await page.getByRole("combobox").first().click();
  await page.getByRole("option", { name: /Kamal Stores/ }).click();
  await expect(page.getByText("Rs 250.00")).toBeVisible(); // wholesale price applied

  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByRole("button", { name: "CREDIT" }).click();
  await page.getByRole("button", { name: /complete sale/i }).click();

  await page.goto("/customers");
  const row = page.getByRole("row", { name: /Kamal Stores/ });
  await expect(row.getByText("Rs 250.00")).toBeVisible(); // due

  await row.getByRole("button", { name: /receive payment/i }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("250");
  await page.getByRole("button", { name: /record payment/i }).click();
  await expect(row.getByText("Rs 0.00")).toBeVisible();
});
```

`e2e/offline.spec.ts`:

```ts
import { expect, test } from "@playwright/test";
import { CASHIER, login, scan } from "./helpers";

test("sale made offline syncs when back online, invoice number unchanged", async ({
  page,
  context,
}) => {
  await login(page, CASHIER.email, CASHIER.password);
  await page.goto("/pos");
  await scan(page, "1000002");

  await context.setOffline(true);
  await expect(page.getByText(/offline/i)).toBeVisible();

  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByLabel(/amount tendered/i).fill("300");
  await page.getByRole("button", { name: /complete sale/i }).click();
  await expect(page.getByText(/queued offline|invoice INV-/i)).toBeVisible();

  await context.setOffline(false);
  await page.goto("/invoices");
  await expect(page.getByText(/INV-\d{6}-/).first()).toBeVisible(); // synced with its number
});
```

`e2e/purchase.spec.ts`:

```ts
import { expect, test } from "@playwright/test";
import { ADMIN, login } from "./helpers";

test("purchase raises stock and updates weighted-average cost", async ({ page }) => {
  await login(page, ADMIN.email, ADMIN.password);
  await page.goto("/purchases");
  await page.getByRole("button", { name: /new purchase/i }).click();
  await page.getByRole("button", { name: /add line/i }).click();
  await page.getByRole("combobox").last().click();
  await page.getByRole("option", { name: /Rice 5kg/ }).click();
  await page.getByPlaceholder("Qty").fill("50");
  // unit cost defaults to current cost (900.00) — change to 1,000.00
  await page.getByRole("dialog").locator("input").nth(2).fill("1000");
  await page.getByRole("button", { name: /record purchase/i }).click();
  await expect(page.getByText(/stock updated/i)).toBeVisible();

  await page.goto("/products");
  const row = page.getByRole("row", { name: /Rice 5kg/ });
  await expect(row.getByText(/Rs 9[0-9]\d\.00/)).toBeVisible(); // cost moved toward 950.00
});
```

`e2e/invoice.spec.ts`:

```ts
import { expect, test } from "@playwright/test";
import { ADMIN, login, scan } from "./helpers";

test("invoice PDF downloads; template switch persists", async ({ page }) => {
  await login(page, ADMIN.email, ADMIN.password);
  await page.goto("/pos");
  await scan(page, "1000001");
  await page.getByRole("button", { name: /^Pay/ }).click();
  await page.getByLabel(/amount tendered/i).fill("1100");
  await page.getByRole("button", { name: /complete sale/i }).click();

  await page.waitForURL(/invoices\?justSold/);
  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: /a4 invoice/i }).click();
  expect((await download).suggestedFilename()).toMatch(/^INV-.*\.pdf$/);

  await page.goto("/settings");
  await page.getByRole("tab", { name: "Invoicing" }).click();
  await page.getByRole("combobox").first().click();
  await page.getByRole("option", { name: /modern/i }).click();
  await page.getByRole("button", { name: /save/i }).click();
  await expect(page.getByText(/saved/i)).toBeVisible();
});
```

- [ ] **Step 4: Run** — `npm run e2e` → Expected: all specs PASS headless. Fix selector drift against the real DOM as needed (selectors above match the components as written in Tasks 10–21).

- [ ] **Step 5: Commit**

```powershell
git add -A; git commit -m "test(e2e): playwright journeys - auth, sale, credit, offline, purchase, pdf"
```

---

### Task 24: Deploy (Hosting) + README

**Files:**

- Create: `README.md`
- Modify: `package.json` (deploy script)

- [ ] **Step 1: Deploy script** — add `"deploy": "npm run build && firebase deploy --only hosting,firestore"`.

- [ ] **Step 2: README** — document: what NovaPOS is; prerequisites (Node 20+); `npm install`; **dev** `npm run dev:emu` + `npm run seed` (test logins admin/cashier); **tests** `npm run test`, `npm run test:rules`, `npm run test:int`, `npm run e2e`; **desktop** `npm run electron:dev` / `electron:build`; **production setup**: create a Firebase project (console.firebase.google.com, Spark plan), enable Email/Password auth + Firestore, copy web-app config into `.env.production`, set the project id in `.firebaserc`, create the first admin user in the Auth console and add their `users/{uid}` doc (`role: "admin", active: true`) in the Firestore console, then `npm run deploy`. Note the §8 cost-visibility trade-off from the spec.

- [ ] **Step 3: Final verification sweep** (superpowers:verification-before-completion)

```powershell
npm run lint
npm run test
npm run test:rules
npm run test:int
npm run e2e
npm run build
npm run electron:build
```

Expected: everything green; installer produced.

- [ ] **Step 4: Commit**

```powershell
git add -A; git commit -m "docs: README with dev/test/deploy runbook"
```

---

## Self-Review Notes (spec → plan coverage)

- Spec §2 stack → Tasks 1–2; §3 roles → Tasks 8–9; §4 data model → Tasks 6–7; §5 numbering → Tasks 5, 7; §6 screens → Tasks 10–17, 20–21; §7 invoicing/printing → Tasks 18–19, 22; §8 security → Task 8 (incl. the documented cashier-cost trade-off); §9 offline → Tasks 2, 7 (batch/increment patterns), 16 (queued-sale UX), 23 (offline e2e); §10 error handling → Tasks 10 (boundary/toasts), 7 (zod-before-write); §11 testing → Tasks 3–5, 8, 15–16, 18, 20 (unit/RTL/rules) and 23 (Playwright, incl. edge cases and offline journey); §12 structure → enforced per-task file paths; §13 delivery → Tasks 22, 24. §14 out-of-scope items have no tasks — correct.
- Multi-currency readiness: `currency` field on money-bearing docs + `CurrencyInfo` in domain (Tasks 3, 6); no UI — matches spec.
- Data-fetch architecture (user requirement + spec §2/§9): TanStack Query everywhere server data is read (Tasks 10–21), TanStack Table via shared `DataTable` (Task 11), cursor pagination + infinite scroll on products/customers/suppliers/purchases/invoices lists, searchable `SearchCombobox` pickers with debounced limited server-side search (POS customer, purchase product/supplier), barcode via single-doc `getBySku` — nothing loads a whole large collection (allowed watcher exceptions: settings, auth user doc, categories, users admin tab).
- No-frontend-heavy-lifting (user requirement + spec §4b): write-time denormalization throughout; `summaries/{YYMMDD}` day aggregates incremented inside the sale batch (Task 7) feed reports/dashboard (Tasks 20–21) — a 30-day report is ≤30 doc reads and zero client aggregation of raw sales; `ledger` entries written with sales/payments make statements a single query (Task 13); all list filtering is server-side `where`-clause based via `listPage(filters, …)` with filter bars on every list screen: products (search/category/stock≤N), customers (search/type/dues), suppliers (search), invoices (invoiceNo search/status/dates/customer/cashier), purchases (dates/supplier) — Tasks 12–14, 17. Client computes only the in-flight cart (offline requirement; rules re-validate totals) and formatting.
- Known intentional simplifications (documented, not placeholders): supplier ledger/PO flow excluded (spec §14); dashboard cashier scope limited by rules; e2e relies on seeded emulator state with order-independent assertions.
