import { invoke } from "@tauri-apps/api/core";
import { productSchema, type ProductDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

// ProductDoc.currency is a client-only concern (see src/data/schemas.ts) — it is
// never stored or synced on the Rust/Postgres side (src-tauri/src/models.rs's
// Product struct has no currency field), so toDoc() below stamps every row with
// this single literal rather than trusting anything off the wire.
const CURRENCY_LKR = "LKR" as const;

// create_product's `created_by` param is only ever actually used by Rust when
// initialStockQty is nonzero (do_create_product skips the opening-stock
// stock_movements/outbox entries entirely for a zero delta, see final-review
// Fix 4) — so this placeholder only ever reaches Rust in that dead case,
// never as a real (FK-checked-on-push) audit value.
const UNATTRIBUTED_CREATE_PLACEHOLDER = "";

export interface ProductFilters {
  categoryId?: string;
  maxStock?: number; // "stock ≤ N" low-stock filter
}

interface ProductRustRow {
  id: string;
  name: string;
  sku: string;
  categoryId: string;
  unit: string;
  costPriceCents: number;
  retailPriceCents: number;
  wholesalePriceCents: number;
  stockQty: number;
  lowStockThreshold: number;
  stockValueCents: number;
  active: boolean;
  updatedAt: string;
}

function toDoc(row: ProductRustRow): WithId<ProductDoc> {
  return {
    id: row.id,
    name: row.name,
    // nameLower exists only to support Firestore's case-insensitive prefix
    // query (see the Firestore repo's prefixSearch on "nameLower") — SQLite
    // has no such column (search_products_by_name uses LIKE ... COLLATE
    // NOCASE directly on `name`), so it's derived here rather than read off
    // the wire, the same deterministic derivation save() uses below.
    nameLower: row.name.toLowerCase(),
    sku: row.sku,
    categoryId: row.categoryId,
    unit: row.unit,
    costPriceCents: row.costPriceCents,
    retailPriceCents: row.retailPriceCents,
    wholesalePriceCents: row.wholesalePriceCents,
    currency: CURRENCY_LKR,
    stockQty: row.stockQty,
    lowStockThreshold: row.lowStockThreshold,
    stockValueCents: row.stockValueCents,
    active: row.active,
  };
}

// Resolves the acting user id for a create's opening-stock stock_movements
// row. There is no module-level "current user" export this repo file can
// import: AuthProvider.tsx's `user` (and its `uid`) lives only in React
// component state, and save()'s public signature -- `save(id, data)`, called
// exactly that way by the real, unmodified ProductFormDialog.tsx -- cannot
// grow a third parameter to carry it explicitly (that signature is this
// phase's core "zero changes to feature code" promise).
//
// Instead this reads the SAME source AuthProvider itself resolves "who was
// last signed in" from: the OS-keyring-backed get_remembered_user command
// (src-tauri/src/auth.rs). signIn() calls `remember_user(loggedIn.id)` --
// awaited, with a real Postgres users.id -- before the app can navigate
// anywhere a product create is reachable from, so in every real flow this
// resolves to a genuine, FK-valid user id, not a guess.
async function resolveCreatedByForOpeningStock(initialStockQty: number): Promise<string> {
  const rememberedUserId = await invoke<string | null>("get_remembered_user");
  if (rememberedUserId) return rememberedUserId;
  if (initialStockQty === 0) return UNATTRIBUTED_CREATE_PLACEHOLDER;
  throw new Error(
    "productsRepo.save: cannot record opening stock without a signed-in user (no remembered user id available)",
  );
}

export const productsRepo = {
  async listPage(filters: ProductFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<ProductDoc>> {
    const [rows, cursor] = await invoke<[ProductRustRow[], unknown]>("list_products", {
      filters: { categoryId: filters.categoryId, maxStock: filters.maxStock },
      after,
      pageSize,
    });
    return { rows: rows.map(toDoc), cursor };
  },

  async searchByName(prefix: string, max = 10): Promise<WithId<ProductDoc>[]> {
    const rows = await invoke<ProductRustRow[]>("search_products_by_name", { prefix, max });
    return rows.map(toDoc);
  },

  // Not in the task brief's method list, but present on the Firestore repo and
  // consumed by src/features/reports/ReportsPage.tsx via the same
  // "@/data/repositories/products" import path this file will later be
  // aliased to for Tauri builds — omitting it would silently break that page.
  // Implementation is identical to the Firestore version: a generic
  // page-by-page walk built purely on top of listPage, so it needs no new
  // Tauri command.
  /** Admin-only full walk for stock valuation, page by page (never one giant read). */
  async iterateAll(perPage = 100): Promise<WithId<ProductDoc>[]> {
    const all: WithId<ProductDoc>[] = [];
    let after: Cursor;
    do {
      const page = await this.listPage({}, after, perPage);
      all.push(...page.rows);
      after = page.cursor;
    } while (after);
    return all;
  },

  async getBySku(sku: string): Promise<WithId<ProductDoc> | null> {
    const row = await invoke<ProductRustRow | null>("get_product_by_sku", { sku });
    return row ? toDoc(row) : null;
  },

  async get(id: string): Promise<WithId<ProductDoc> | null> {
    const row = await invoke<ProductRustRow | null>("get_product", { id });
    return row ? toDoc(row) : null;
  },

  async save(id: string | null, data: ProductDoc): Promise<string> {
    // `currency` falls back to CURRENCY_LKR here because it is a client-only
    // literal never round-tripped through Rust/Postgres — a caller passing a
    // plain object that omits it (as the UI's own RHF form state may, since
    // the field never appears as an input) must still pass schema validation
    // the same way the Firestore-backed repo's callers do.
    const clean = productSchema.parse({
      ...data,
      currency: data.currency ?? CURRENCY_LKR,
      nameLower: data.name.toLowerCase(),
      // Math.round: stockQty may be fractional for weight-based units ("kg");
      // cents must stay int. Mirrors the Firestore-based repo's save() exactly
      // (src/data/repositories/products.ts) -- this value is never sent to
      // create_product/update_product's invoke() payloads below, it exists
      // purely to satisfy this Zod gate the same way the real form's resolver
      // output does (ProductFormDialog.tsx's resolver omits both nameLower
      // and stockValueCents, so a real caller never supplies either).
      stockValueCents: Math.round((data.stockQty ?? 0) * data.costPriceCents),
    });
    if (id) {
      const row = await invoke<ProductRustRow>("update_product", {
        id,
        name: clean.name,
        sku: clean.sku,
        categoryId: clean.categoryId,
        unit: clean.unit,
        costPriceCents: clean.costPriceCents,
        retailPriceCents: clean.retailPriceCents,
        wholesalePriceCents: clean.wholesalePriceCents,
        lowStockThreshold: clean.lowStockThreshold,
        active: clean.active,
      });
      return row.id;
    }
    // Opening stock (ProductFormDialog.tsx's "Opening stock" input) used to be
    // silently discarded here -- create_product hardcoded stock_qty to 0 and
    // this call never even sent it. Fixed by forwarding it as
    // initialStockQty; do_create_product writes it directly into the local
    // INSERT and, if nonzero, records it as a real "Opening stock"
    // stock_movements row attributed to createdBy (final-review Fix 4).
    const initialStockQty = clean.stockQty ?? 0;
    const createdBy = await resolveCreatedByForOpeningStock(initialStockQty);
    const row = await invoke<ProductRustRow>("create_product", {
      name: clean.name,
      sku: clean.sku,
      categoryId: clean.categoryId,
      unit: clean.unit,
      costPriceCents: clean.costPriceCents,
      retailPriceCents: clean.retailPriceCents,
      wholesalePriceCents: clean.wholesalePriceCents,
      lowStockThreshold: clean.lowStockThreshold,
      initialStockQty,
      createdBy,
    });
    return row.id;
  },

  async deactivate(id: string): Promise<void> {
    await invoke<void>("deactivate_product", { id });
  },

  async adjustStock(id: string, qtyDelta: number, note: string, by: string): Promise<void> {
    await invoke<void>("adjust_stock", { productId: id, qtyDelta, note, by });
  },

  /** Cheap single-command total; Rust sums the generated stock_value_cents column locally. */
  async getTotalStockValue(): Promise<number> {
    return invoke<number>("get_total_stock_value");
  },
};
