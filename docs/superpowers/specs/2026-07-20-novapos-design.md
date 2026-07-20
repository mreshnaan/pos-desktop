# NovaPOS — Design Specification

**Date:** 2026-07-20
**Status:** Approved by user (brainstorming session)

## 1. Purpose

NovaPOS is an industrial-grade point-of-sale and invoicing system for a business that sells
both retail and wholesale. It handles products, categories, customers, stock and purchases,
discounts, credit sales with customer dues, profit tracking, and invoice generation with
selectable templates. It runs as a web app and as a Windows desktop app (Electron) from a
single codebase, and works fully offline with automatic sync when back online.

**Primary currency:** LKR (Sri Lankan Rupee). Tax is optional/configurable. The data model
must allow additional currencies later without a rewrite.

**Cost constraint:** Runs on the Firebase free (Spark) tier. The design is cache-first so
Firestore reads stay well inside free limits for a single shop.

## 2. Tech Stack

| Concern      | Choice                                                                          | Rationale                                                                                          |
| ------------ | ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Build/UI     | Vite + React 18 + TypeScript (strict)                                           | One codebase for web + desktop                                                                     |
| Desktop      | Electron + electron-builder                                                     | Windows installer, silent thermal printing, kiosk-friendly                                         |
| Backend      | Firebase: Auth, Firestore, Hosting                                              | Free tier; offline/online sync built in                                                            |
| Offline      | Firestore `persistentLocalCache` (multi-tab)                                    | Local cache is source for reads; writes queue offline                                              |
| Dev backend  | Firebase Emulator Suite                                                         | Full local dev without cloud usage                                                                 |
| Styling      | Tailwind CSS + shadcn/ui                                                        | Professional, keyboard-friendly components                                                         |
| Server state | TanStack Query (react-query)                                                    | Caching, invalidation, `useInfiniteQuery` for cursor pagination                                    |
| UI state     | Zustand (cart/UI state)                                                         | Server data lives in TanStack Query, never duplicated in a store                                   |
| Tables       | TanStack Table + shadcn/ui Table                                                | One generic `DataTable` component: sorting, column defs, infinite scroll                           |
| Data access  | Repository layer (`src/data/repositories/`)                                     | Screens never call Firestore directly; enables cache-first discipline, testing, future portability |
| Forms        | react-hook-form + Zod                                                           | Same Zod schemas validate forms and documents before write                                         |
| PDF          | pdfmake                                                                         | A4 invoices generated on-device; works offline; $0                                                 |
| Testing      | Vitest, React Testing Library, `@firebase/rules-unit-testing`, Playwright (e2e) | Heaviest coverage on money math and security rules; e2e covers full user journeys                  |
| Quality      | ESLint, Prettier, strict TS                                                     |                                                                                                    |

**Money rule:** all monetary amounts are stored as integer cents (e.g. LKR 1,250.50 →
`125050`) with a `currency` code field (`"LKR"` in v1). Never floats. A single
`Money` utility module owns all arithmetic and formatting; multi-currency later means
extending settings + formatting, not rewriting documents.

## 3. Users & Roles

- **admin** — everything: products (incl. cost price), purchases, reports/profit, settings, user management.
- **cashier** — sell, print, view products (without cost price), manage customers, receive payments.

Roles are stored on `users/{uid}` documents and enforced by **Firestore Security Rules**
(Cloud Functions are not available on the Spark plan, so rules read the user doc via
`get()` for role checks). UI hiding is convenience only; rules are the real boundary —
cashiers cannot read cost/profit data via the API at all (see §8 Security).

## 4. Data Model (Firestore)

All documents carry `createdAt`, `updatedAt` (server timestamps) and soft-delete flag
`active: boolean` where noted.

- **`users/{uid}`** — `name`, `role: "admin" | "cashier"`, `active`
- **`categories/{id}`** — `name`, `sortOrder`, `active`
- **`products/{id}`** — `name`, `sku` (barcode, unique-by-convention), `categoryId`, `unit`
  (pcs/kg/etc.), `costPriceCents`, `retailPriceCents`, `wholesalePriceCents`, `currency`,
  `stockQty`, `lowStockThreshold`, `active`
- **`customers/{id}`** — `name`, `phone`, `email?`, `address?`, `type: "retail" | "wholesale"`,
  `balanceCents` (denormalized running dues, maintained by increments), `notes?`, `active`
- **`suppliers/{id}`** — `name`, `phone?`, `address?`, `active`
- **`purchases/{id}`** — `supplierId?`, `lines: [{productId, name, qty, unitCostCents}]`,
  `totalCents`, `date`, `createdBy`. Recording a purchase increments product `stockQty` and
  recalculates `costPriceCents` as **weighted average**:
  `newCost = (oldQty*oldCost + purchQty*purchCost) / (oldQty + purchQty)` (rounded to int; if `oldQty <= 0`, newCost = purchCost)
- **`sales/{id}`** — the invoice:
  - `invoiceNo` (see §5), `type: "retail" | "wholesale"`, `customerId?` (walk-in allowed for retail)
  - `lines: [{productId, name, qty, unitPriceCents, unitCostCents, lineDiscount: {kind: "percent" | "fixed", value}}]`
    — price **and cost are snapshots** at sale time so profit reports never drift when prices change
  - `invoiceDiscount: {kind, value}`, `subtotalCents`, `discountTotalCents`,
    `taxRatePct?`, `taxCents`, `grandTotalCents`, `currency`
  - `paidCents`, `balanceCents`, `paymentMethod: "cash" | "card" | "credit"`,
    `status: "paid" | "partial" | "credit"`, `cashierUid`, `date`
- **`payments/{id}`** — customer settling dues: `customerId`, `saleId?` (optional allocation),
  `amountCents`, `method`, `date`, `receivedBy`
- **`stockMovements/{id}`** — audit trail: `productId`, `kind: "sale" | "purchase" | "adjustment"`,
  `qtyDelta` (±), `refId` (sale/purchase id), `note?`, `date`, `by`
- **`summaries/{YYMMDD}`** — day-level aggregates maintained **by the database at write time**
  (the sale batch increments them): `salesCount`, `revenueCents`, `netCents`, `costCents`,
  `profitCents`, `discountCents`, `taxCents`, `byCashier: {uid: {count, revenueCents}}`,
  `products: {productId: {name, qty, revenueCents}}`. Dashboard/reports read one small doc
  per day — no scanning or client-side aggregation of sales.
- **`ledger/{id}`** — customer account entries written alongside their source (sale batch /
  payment batch): `customerId`, `kind: "sale" | "payment"`, `refId`, `label`, `amountCents`
  (+charge/−payment), `date`. Customer statements are a single paginated query — no
  client-side merging of sales and payments.
- **`settings/business`** — name, logo (base64/small), address, phone, footer note
- **`settings/invoicing`** — `template: "classic" | "modern"`, numbering prefix,
  `taxEnabled`, `taxRatePct`, `currency: "LKR"`, `currencies: {LKR: {symbol, decimals}}`
  (map ready for future currencies)

### Offline-safe write patterns

- Stock and customer balances change via `FieldValue.increment()` — safe when two offline
  devices sell simultaneously; no transactions (transactions require connectivity).
- A sale is committed as a single **batched write**: sale doc + N stock increments +
  N stockMovements + optional customer balance increment. Batches queue offline.

## 4b. Computation Strategy — no heavy lifting in the frontend

There is no app server on the Spark plan (Cloud Functions require Blaze), so the industrial
pattern here is **the database does the work at write time**:

- **Write-time denormalization:** every document is stored read-ready (sales carry customer
  name, price/cost snapshots, and all computed totals). Screens never join, merge, or map
  across collections at read time.
- **DB-maintained aggregates:** sale batches increment `summaries/{YYMMDD}`; dashboards and
  reports read one small doc per day instead of downloading sales and aggregating in JS.
- **DB-maintained ledgers:** `ledger` entries are written with their source transaction;
  statements are a single query.
- **Server-side filtering/search:** all list filtering happens in Firestore queries
  (`where` + `orderBy` + indexes), never by filtering big arrays in the client.
- The only frontend computation is the **in-flight cart** (must work offline; Security
  Rules re-validate its totals on write) and display formatting.
- Future upgrade path: moving aggregation to Cloud Functions/BigQuery when off the free tier.

## 5. Invoice Numbering (offline-safe)

Printed numbers must never change after sync, and two offline devices must never collide.

Format: `{prefix}-{YYMMDD}-{deviceCode}{seq}` → e.g. `INV-260720-A014`.

- `deviceCode`: single letter assigned per device at first login (stored in `settings/devices` and locally).
- `seq`: per-device, per-day counter kept locally (and mirrored to Firestore for visibility).
- Prefix configurable in Settings.

## 6. Screens

- **Login** — email/password (Firebase Auth), persistent session.
- **Dashboard** — today's sales count/total, profit (admin), total customer dues, low-stock list.
- **POS / New Sale** — search-as-you-type + barcode scan (USB HID scanners type like keyboards;
  Enter-terminated scan adds product), cart (qty, unit price editable within role limits, line
  discount), customer picker → auto price tier (retail/wholesale), invoice discount (% or fixed),
  optional tax line, payment dialog (tendered/change; method cash/card/credit; credit requires a
  customer), then print thermal receipt or A4 invoice. Fully keyboard-drivable (shortcuts for
  search, qty, pay, print).
- **Products** — CRUD, category assignment, barcode, prices (cost visible to admin only),
  stock qty + adjustment action (writes stockMovement), low-stock filter.
- **Categories** — CRUD, ordering.
- **Customers** — CRUD, type retail/wholesale, balance, statement view (invoices + payments
  interleaved), **Receive Payment** action.
- **Purchases** — stock-in entry (supplier, lines, costs) → stock + weighted-average cost update.
- **Suppliers** — simple CRUD.
- **Invoices** — history with search (number, customer, date range, status), detail view,
  reprint receipt, regenerate/download PDF.
- **Reports** (admin) — period sales & profit, top products, cashier-wise sales, customer dues
  aging, stock valuation (qty × cost), low stock. Computed client-side from ranged queries.
- **Settings** (admin) — business profile + logo, tax toggle/rate, invoice template picker with
  preview, numbering prefix, user management (create user, set role, deactivate).

### Search & filters (all list screens, all server-side)

Every list screen has a search box and the filters relevant to it, executed as Firestore
queries (with composite indexes), combined with cursor pagination:

- **Products:** name search (prefix), category filter, "stock ≤ N" low-stock filter.
- **Customers:** name search, type filter (retail/wholesale), "has dues" filter.
- **Suppliers:** name search.
- **Invoices:** invoice-number search (prefix), status filter (paid/partial/credit),
  date range, customer filter (searchable picker); admin additionally filters by cashier.
- **Purchases:** date range, supplier filter.
- **Reports:** date range (always).
- All entity pickers everywhere are searchable comboboxes (server-side prefix search).

## 7. Invoicing & Printing

- **A4 PDF templates:** `Classic` and `Modern`, implemented as pure functions
  `(sale, business, settings) → pdfmake docDefinition` in `src/invoicing/templates/`.
  Pluggable: adding a template = adding one file + registry entry. Shows logo, business
  details, customer, lines, discounts, tax, totals, amount paid/due, footer note.
- **Thermal receipt:** dedicated 80mm HTML/CSS layout. Electron prints silently to the
  configured receipt printer (`webContents.print({silent: true})`); web falls back to the
  browser print dialog. Printer selection stored per device.
- **Sharing:** save/download invoice PDF for WhatsApp/email.

## 8. Security

Firestore Security Rules enforce:

- Only authenticated, `active` users read/write anything.
- Role checks via `get(/users/$(request.auth.uid))`.
- Cashiers: cannot read `purchases` or `suppliers`, cannot write `products`, `categories`,
  or `settings`, cannot manage users; sales reads are limited to sales they created
  (admins read all).
- **Accepted v1 trade-off:** `costPriceCents` on products is readable by any authenticated
  active user, because cashier devices must snapshot cost onto sale lines while offline
  (profit tracking). The cashier UI never displays cost or profit anywhere. True
  field-level cost secrecy requires a server component (Cloud Functions → Blaze plan) and
  is deferred; the rules still hard-block everything listed above.
- Validation in rules: required fields, correct types, non-negative amounts,
  `grandTotal = subtotal − discounts + tax` consistency.

## 9. Offline Behavior

- Firestore persistent cache (multi-tab) → all reads served locally after first sync;
  listeners keep hot data (products, categories, settings, open customer list) live.
- All cashier flows work with zero connectivity: selling, printing, customer create,
  payments. Writes queue and sync automatically; increments merge safely.
- Online/offline indicator in the app shell; queued-writes count shown when offline.
- Cache-first discipline (free-tier guard): **nothing loads a whole collection.** List
  screens use Firestore cursor pagination (`orderBy` + `limit` + `startAfter`) through
  TanStack `useInfiniteQuery`, rendered with infinite scroll (next page fetches when the
  sentinel row becomes visible). All entity pickers are **searchable comboboxes**
  (shadcn Command + Popover) that run debounced, `limit`ed prefix queries server-side and
  paginate on scroll. Barcode scans resolve via a single `where("sku","==",…) limit 1`
  query. Reports query by date range only. Small config data (settings, categories) may
  use live listeners; large collections (products, customers, sales) never do.

## 10. Error Handling

- Zod schema validation on every form and on every document before write.
- Repository layer maps Firestore errors to typed app errors; UI shows toast messages.
- App-level React error boundary — a crash in one screen never blanks the register.
- Print failures surface a retry dialog and never lose the sale (sale is committed first,
  printing is a separate step).

## 11. Testing Strategy

Money math is where bugs cost real money — heaviest coverage there.

- **Unit (Vitest):** pricing tier selection, line/invoice discount math, tax, change
  calculation, weighted-average cost, profit computation, invoice numbering, Money utils.
  Domain logic lives in pure functions (`src/domain/`) with no Firebase imports.
- **Component (RTL):** POS flow (scan → cart → pay → totals), payment dialog, product form.
- **Rules tests:** `@firebase/rules-unit-testing` against the emulator — cashier cannot read
  cost, cannot write settings, etc.
- **Emulator-based integration:** sale batch writes stock movement + increments correctly.
- **End-to-end (Playwright):** full user journeys against the app running on the Firebase
  emulators (isolated, seeded data per run — never the real project). Covers the flows and
  edge cases where regressions hurt most:
  - login as admin and cashier; role-gated screens actually blocked
  - full sale: search/scan → cart → discounts → pay cash with change → invoice appears in
    history, stock decremented
  - credit sale to a wholesale customer → dues increase → receive payment → dues clear
  - edge cases: selling more than stock, zero/negative qty and price inputs, 100% + fixed
    discounts, walk-in vs customer sale, tax on/off, empty-cart checkout blocked
  - offline journey: simulate offline (network interception) → make a sale → back online →
    data synced, invoice number unchanged
  - purchase entry updates stock and weighted-average cost visible to admin
  - invoice PDF generated and download triggered; template switch reflected
    Runs headless in CI (`npm run e2e`); trace/screenshot on failure for debugging.

## 12. Project Structure

```
novapos/
├─ electron/            # main process, preload (silent print, printer list)
├─ src/
│  ├─ app/              # routing, providers, app shell, error boundary
│  ├─ auth/             # login, session, role guard
│  ├─ domain/           # PURE business logic: money, pricing, discounts, tax,
│  │                    # profit, weighted cost, invoice numbering (fully unit-tested)
│  ├─ data/             # firebase init, repositories, zod schemas
│  ├─ features/         # pos/, products/, categories/, customers/, suppliers/,
│  │                    # purchases/, invoices/, payments/, reports/, settings/, dashboard/
│  ├─ invoicing/        # pdf templates registry, thermal layout, print service
│  └─ ui/               # shared components (shadcn), layout, toasts
├─ firebase/            # firestore.rules, indexes, emulator config
└─ docs/superpowers/specs/
```

## 13. Delivery

- **Web:** Firebase Hosting (free) — usable from any browser, installable.
- **Desktop:** electron-builder Windows `.exe` installer (NSIS) using the same `dist/`.
- Environments: dev (emulators) / prod (Firebase project). Config via `.env` files.

## 14. Out of Scope (v1)

- Multiple branches/warehouses; promotions engine (BOGO, scheduled offers);
  purchase orders/GRN/supplier ledgers; FIFO batch costing; multi-currency UI
  (model is ready, UI is not); barcode label printing; accounting exports.
