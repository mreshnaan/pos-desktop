import { invoke } from "@tauri-apps/api/core";
import { productSchema, type ProductDoc } from "@/data/schemas";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

// ProductDoc.currency is a client-only concern (see src/data/schemas.ts) — it is
// never stored or synced on the Rust/Postgres side (src-tauri/src/models.rs's
// Product struct has no currency field), so toDoc() below stamps every row with
// this single literal rather than trusting anything off the wire.
const CURRENCY_LKR = "LKR" as const;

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
    const row = await invoke<ProductRustRow>("create_product", {
      name: clean.name,
      sku: clean.sku,
      categoryId: clean.categoryId,
      unit: clean.unit,
      costPriceCents: clean.costPriceCents,
      retailPriceCents: clean.retailPriceCents,
      wholesalePriceCents: clean.wholesalePriceCents,
      lowStockThreshold: clean.lowStockThreshold,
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
