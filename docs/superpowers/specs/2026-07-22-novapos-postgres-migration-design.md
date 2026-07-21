# NovaPOS: Postgres + Custom Outbox Sync — Design Spec

**Status:** Draft, pending user review
**Branch:** `experiment/postgres-outbox-sync` (off `dev`)
**Supersedes:** nothing — this is a parallel architecture, not a modification of the existing Firestore-based `dev` branch, which remains untouched and fully functional.

## 1. Why

The existing `dev` branch (24-task implementation, reviewed and merge-ready) runs on Firebase Auth + Firestore. That system works, is free at this project's scale, and its offline-first behavior is solid — none of this document is a criticism of that build. This effort exists because the product owner wants:

1. A **real relational database** (Postgres) so reporting is genuine SQL — `JOIN`/`GROUP BY`/`SUM` — instead of the Firestore-era workaround of hand-maintained increment-based summary documents.
2. **No dependency on a third-party BaaS vendor** for data or auth — self-hosted Postgres, connection string owned by the business, not a Google-managed service.
3. Offline-first behavior at least as good as the current system — a cashier must be able to keep completing sales with zero network connectivity, with no data loss, syncing automatically once connectivity returns.

Two off-the-shelf sync engines were evaluated and rejected, with reasoning on record (see prior conversation): **ElectricSQL** has no first-class offline-write support by design — ruled out immediately, since offline writes are the core requirement. **PowerSync** was the leading candidate, but real production evidence (a team's first-hand account of rolling PowerSync back out of their *web* frontend specifically, citing single-threaded-SQLite-in-the-browser blocking, UI-thread-blocking watchers, and poor query performance against its JSON-in-views internal storage) directly conflicts with NovaPOS's deployment target (web + Electron, both Chromium) and its stated reporting-performance goal. The closest analogous real-world use case (another local-first POS builder) independently converged on the same conclusion this spec reaches: build a scoped custom outbox pattern rather than adopt a generic sync product.

## 2. Scope of "offline" — narrower than a generic sync engine, and why that's fine

The existing Firestore-based app already reveals what genuinely needs to be live/reactive versus what doesn't:

- **Needs real offline-write durability:** completing a sale, recording a purchase, receiving a payment, adjusting stock — a cashier or admin must be able to do these with zero connectivity, and the write must not be lost.
- **Needs to be readable offline, refreshed when possible, but not live-reactive:** products, customers, suppliers, invoices, reports — fetched/cached, refreshed on reconnect or a manual refresh action. Nothing in the current app requires sub-second cross-device reactivity on these.
- **Currently uses live listeners, but only because Firestore made it free — genuinely low-frequency in practice:** categories, business/invoicing settings, the current user's own doc. These change rarely (an admin editing settings, a category being added). Short-interval polling is more than sufficient and avoids building a push infrastructure for something that doesn't need it.

This distinction is why a scoped outbox pattern is the right size of solution, not a generic multi-device live-sync product: NovaPOS's actual requirement is **durable offline writes with eventual sync**, not **live collaborative reactivity**. Building the former is a well-understood, bounded problem. Building the latter generically is what PowerSync/ElectricSQL/Firestore exist to sell as a whole product.

## 3. Architecture

```
┌─────────────────────────────┐         ┌──────────────────────────┐
│  React app (web + Electron) │         │   Express API (Node/TS)  │
│                              │  HTTPS  │                          │
│  ┌────────────────────────┐ │ ──────► │  - auth (sessions)       │
│  │ Repository layer        │ │         │  - business rules        │
│  │ (same interface shape   │ │ ◄────── │  - validation (Zod)      │
│  │ as today's Firestore    │ │  JSON   │  - Drizzle ORM queries   │
│  │ repos — swap impl only) │ │         └───────────┬──────────────┘
│  └────────────────────────┘ │                      │
│              │               │                      │ pg wire protocol
│  ┌───────────▼────────────┐ │                      ▼
│  │ Outbox (IndexedDB via   │ │              ┌───────────────┐
│  │ Dexie.js): queued       │ │              │   Postgres    │
│  │ writes + cached reads   │ │              │ (self-hosted, │
│  └─────────────────────────┘ │              │  own conn str)│
└─────────────────────────────┘              └───────────────┘
```

- The **repository layer's public interface stays the same shape** as today's Firestore repos (`productsRepo.listPage(filters, after, pageSize)`, `salesRepo.commitSale(input)`, etc.) — only the implementation swaps from direct Firestore SDK calls to HTTP calls against the new Express API (for online-required reads) or local Dexie operations (for the outbox). This keeps every feature screen (Products, Customers, POS, Reports, etc.) unchanged in principle — they already only ever import repositories, never Firestore directly, which is exactly the boundary that makes this swap tractable.
- **Auth** moves to Express-issued sessions (httpOnly cookie or bearer token), backed by a `users` table with argon2-hashed passwords. No third-party auth vendor.
- **Business-rule enforcement** (today's Firestore Security Rules) moves into the Express API as real TypeScript request handlers — strictly more expressive than the rules DSL, and directly testable with normal integration tests instead of a separate rules-testing toolchain.

## 4. Data model

A normalized relational schema derived directly from the existing Zod schemas (`src/data/schemas.ts`), which already define the authoritative shape of every document. Tables (Drizzle schema, Postgres):

- `users` (id, name, role, active, password_hash)
- `categories` (id, name, sort_order, active)
- `products` (id, name, sku, category_id FK, unit, cost_price_cents, retail_price_cents, wholesale_price_cents, currency, stock_qty, low_stock_threshold, active) — `stock_value_cents` becomes a **generated column or view expression** (`stock_qty * cost_price_cents`), not a manually maintained field — a genuine simplification versus the Firestore-era increment-juggling.
- `customers` (id, name, phone, email, address, type, balance_cents, notes, active)
- `suppliers` (id, name, phone, address, active)
- `purchases` (id, supplier_id FK nullable, total_cents, date, created_by FK) + `purchase_lines` (purchase_id FK, product_id FK, name, qty, unit_cost_cents)
- `sales` (id, invoice_no, type, customer_id FK **not null** — the "every sale requires a customer" rule becomes a real NOT NULL foreign-key constraint, enforced by the database itself, not application code or a rules-language conditional) + `sale_lines` (sale_id FK, product_id FK, name, qty, unit_price_cents, unit_cost_cents, discount_kind, discount_value)
- `payments` (id, customer_id FK, sale_id FK nullable, amount_cents, method, date, received_by FK)
- `stock_movements` (id, product_id FK, kind, qty_delta, ref_id, note, date, by FK)
- `ledger` (id, customer_id FK, kind, ref_id, label, amount_cents, date)
- `settings_business`, `settings_invoicing` (singleton rows)
- **`summaries` table is eliminated entirely.** Day/period aggregates, top products, cashier breakdowns, dues totals, stock valuation — all become real SQL `SUM`/`GROUP BY`/`JOIN` queries against `sales`/`sale_lines`/`customers`/`products` directly. This removes an entire class of bug this project hit repeatedly (increment-math correctness at every write site) — Postgres computes these correctly by construction, every time, with no hand-maintained aggregate to keep in sync.

Money stays integer cents throughout, matching the existing domain layer exactly — `src/domain/{money,sale,costing,pricing,invoiceNumber}.ts` are reused completely unchanged.

## 5. Outbox / offline-write mechanism

- **Storage:** IndexedDB via Dexie.js, one shared implementation for both the web build and Electron (same "one codebase" principle the project already follows for its Vite build).
- **Write path:** any mutating repo call (`commitSale`, `purchasesRepo.record`, `paymentsRepo.receive`, `productsRepo.adjustStock`, etc.) writes an outbox entry locally first (operation type + payload + client-generated idempotency key + timestamp) and returns immediately — the UI never blocks on network for these, exactly matching today's "queued offline" UX in `PosPage.tsx`.
- **Sync process:** a background loop (runs on an interval, and immediately on regaining connectivity via the browser's `online` event) drains the outbox in order, POSTing each entry to its corresponding Express endpoint. The idempotency key lets the server safely ignore a duplicate if a request was retried after a dropped response.
- **Conflict handling:** every write in this domain is already expressed as a commutative operation (stock ±qty, balance ±amount) rather than a full-document overwrite — this property, already present in the Firestore version's `increment()` usage, carries over directly: the server applies each queued operation as a real SQL `UPDATE ... SET x = x + $delta`, which is safe to apply in any order and requires no merge/conflict UI. Invoice numbering keeps its existing device-code + local sequence-counter scheme (already offline-safe by design) rather than needing a database-generated ID that would require a round-trip.
- **Read cache:** reference data (products, customers, etc.) is fetched via the API when online and cached in Dexie for offline reads; a manual "Refresh" action (already present on the Invoices page today) or reconnect event triggers a refetch.

## 5b. Online / offline / reconnect flow

```
 ONLINE                                    OFFLINE                                RECONNECT
 ───────────────────────────────────       ───────────────────────────────────    ───────────────────────────────────
 Cashier scans product                     Cashier scans product                  navigator "online" event fires
   │                                          │                                      │
   ▼                                          ▼                                      ▼
 ProductsRepo.searchByName()               ProductsRepo.searchByName()            ConnectivityMonitor notifies
   │                                          │                                      │
   ├─► ILocalStore (read cache) ◄─instant─┘   ├─► ILocalStore (read cache) ◄─instant─┘  SyncEngine.drain() starts
   │                                          │                                      │
 Cashier completes sale                     Cashier completes sale                 for each queued op, oldest first:
   │                                          │                                      │
   ▼                                          ▼                                      ▼
 SalesRepo.commitSale(input)               SalesRepo.commitSale(input)            IApiClient.send(op, idempotencyKey)
   │                                          │                                      │
   ├─► IOutboxQueue.enqueue(op) ─instant─┘    ├─► IOutboxQueue.enqueue(op) ─instant─┘    │
   │        │                                 │        │                                ├─success─► IOutboxQueue.remove(op)
   │        └─► UI shows "sale saved"          │        └─► UI shows "queued offline"    │
   │                                           │                                         └─failure─► retry with backoff,
   ▼                                           ▼                                                      op stays queued
 SyncEngine (already online) drains         SyncEngine has nothing reachable;
 the op to the API within ~1s               op sits in the queue                    once queue empty:
                                                                                    ILocalStore refreshed from API
                                                                                    (picks up other devices' changes)
```

The cashier-facing behavior is identical in the "online" and "offline" columns — every operation the cashier performs completes instantly against the local store, regardless of connectivity. The only difference invisible to the cashier is *when* the `SyncEngine` actually reaches the server. This is the same guarantee the current Firestore-based app already provides; the mechanism is just self-built instead of provided by the Firebase SDK.

## 5c. Local storage layer — SOLID structure

The local IndexedDB/outbox code is the highest-risk new subsystem in this migration (per §7's testing priority), so it gets the most deliberate structure. Each piece has one job, and every dependency crosses an interface, not a concrete implementation — this is what makes it maintainable and testable in isolation.

```
src/data/local/
  ILocalStore.ts        // interface: get, getAll, query, put, delete — one entity type per instance
  IOutboxQueue.ts        // interface: enqueue, drain, peekPending, remove
  IApiClient.ts          // interface: typed request methods per entity/operation
  IConnectivityMonitor.ts // interface: isOnline(), onChange(cb)

  dexie/
    DexieLocalStore.ts    // ILocalStore implementation, one Dexie table per entity
    DexieOutboxQueue.ts   // IOutboxQueue implementation, backed by its own Dexie table

  http/
    HttpApiClient.ts       // IApiClient implementation, thin fetch wrapper against the Express API

  browser/
    BrowserConnectivityMonitor.ts // IConnectivityMonitor implementation, wraps navigator.onLine + online/offline events

  SyncEngine.ts   // orchestrator: depends only on IOutboxQueue + IApiClient + IConnectivityMonitor
                  // (never imports Dexie or fetch directly — testable with fakes for all three)
```

**How this maps to SOLID, concretely:**

- **Single Responsibility** — `DexieLocalStore` only persists/reads cached entities; `DexieOutboxQueue` only manages pending-write ordering; `SyncEngine` only orchestrates *when* draining happens; `HttpApiClient` only knows how to speak to the Express API. None of these classes has more than one reason to change.
- **Open/Closed** — adding a new syncable entity (e.g., a future "expenses" feature) means adding a new Dexie table + a new repository that composes the existing interfaces — `SyncEngine`, `DexieOutboxQueue`, and `HttpApiClient`'s core logic never need to change.
- **Liskov Substitution** — every feature-facing repository (`ProductsRepo`, `SalesRepo`, etc.) keeps the *exact* public method shape the current Firestore-backed repositories already have (`listPage(filters, after, pageSize)`, `commitSale(input)`, ...) — feature/UI code (Products page, POS screen, etc.) does not change at all; only the repository's internals are swapped.
- **Interface Segregation** — `IOutboxQueue` exposes only queue operations, `ILocalStore` only cache operations; a repository that never needs offline writes (e.g., a read-only reference table) only depends on `ILocalStore`, not the queue interface it has no use for.
- **Dependency Inversion** — `SyncEngine` and every repository depend on the `I*` interfaces above, never on `Dexie`, `fetch`, or `navigator.onLine` directly. This is what makes the sync logic unit-testable with in-memory fakes (no real IndexedDB or network needed in tests) and keeps a future storage-engine swap (if Dexie is ever replaced) contained to the `dexie/` folder alone.

## 6. What's explicitly out of scope for this spec

- Live push updates (WebSockets/SSE) for anything — settings/categories/current-user use polling, everything else uses fetch-on-demand. Can be added later if a real need emerges; not built preemptively.
- Data migration tooling — there is no real production data anywhere yet (the Firestore `dev` branch has only run against emulator/demo data), so this is a fresh build with its own seed script, not a live cutover.
- Multi-region/high-availability Postgres setup — single instance, whatever the user's own connection string points at.

## 7. Testing strategy

- **Backend (Express/Drizzle):** integration tests against a real test Postgres (Vitest + a test database, or Testcontainers if available in the dev environment) — mirrors the rigor of the existing project's domain-layer tests, but now runs against the actual database engine instead of a mocked/emulated one.
- **Outbox/sync logic:** unit tests for queue-write, drain-on-reconnect, and idempotency-key deduplication — this is the highest-risk new code in the whole system and gets the most direct test coverage.
- **Domain layer:** entirely reused, already has full TDD coverage from the original build (Tasks 3-5) — no changes needed.
- **E2E:** the existing Playwright suite's *scenarios* (auth, sale, credit, offline, purchase, invoice) are the right acceptance criteria to re-target at this new backend — same user journeys, new implementation underneath.

## 8. Self-review

- No placeholders/TBDs remain in the sections above.
- Internal consistency check: the repository-layer-interface-preservation principle (§3) and the data model (§4) agree — every field referenced in §4's tables maps to an existing Zod schema field, nothing invented.
- Scope check: this spec covers architecture + data model + sync mechanism + testing strategy for the whole migration. Given the size (equivalent to redoing the data/auth layer under all 21 feature areas), the implementation plan that follows this spec should be decomposed into phases (infra + auth + one feature end-to-end first, then the remaining features) rather than one flat task list — that decomposition decision belongs in the planning step, not this spec.
- Ambiguity check: "industrial level" (the user's stated bar) is operationalized concretely in this spec as: real DB constraints replacing app-level-only invariants (§4's NOT NULL customer_id), integration tests against a real Postgres rather than mocks, and idempotency-safe sync rather than best-effort — not left as a vague qualifier.
