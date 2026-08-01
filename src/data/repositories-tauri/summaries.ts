import { invoke } from "@tauri-apps/api/core";
import type { DailySummaryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

interface CashierSummaryRow {
  cashierId: string;
  count: number;
  revenueCents: number;
}
interface ProductSummaryRow {
  productId: string;
  name: string;
  qty: number;
  revenueCents: number;
}
interface DailySummaryRustRow {
  dateKey: string;
  salesCount: number;
  revenueCents: number;
  netCents: number;
  costCents: number;
  profitCents: number;
  discountCents: number;
  taxCents: number;
  byCashier: CashierSummaryRow[];
  products: ProductSummaryRow[];
}

// Rust returns byCashier/products as arrays (no ordering/dedup ambiguity
// concerns in Rust); the real DailySummaryDoc type expects nested
// Record<id, {...}> maps (mirroring Firestore's native map-field shape) --
// converted here, once, at the repo boundary.
function toDoc(row: DailySummaryRustRow): WithId<DailySummaryDoc> {
  return {
    id: row.dateKey,
    salesCount: row.salesCount,
    revenueCents: row.revenueCents,
    netCents: row.netCents,
    costCents: row.costCents,
    profitCents: row.profitCents,
    discountCents: row.discountCents,
    taxCents: row.taxCents,
    byCashier: Object.fromEntries(
      row.byCashier.map((c) => [c.cashierId, { count: c.count, revenueCents: c.revenueCents }]),
    ),
    products: Object.fromEntries(
      row.products.map((p) => [p.productId, { name: p.name, qty: p.qty, revenueCents: p.revenueCents }]),
    ),
  };
}

export const summariesRepo = {
  async getRange(fromKey: string, toKey: string): Promise<WithId<DailySummaryDoc>[]> {
    const rows = await invoke<DailySummaryRustRow[]>("get_daily_summaries", { fromKey, toKey });
    return rows.map(toDoc);
  },
};
