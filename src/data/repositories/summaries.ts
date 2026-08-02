import { invoke } from "@tauri-apps/api/core";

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

export const EMPTY_PERIOD_SUMMARY: PeriodSummary = {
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
interface PeriodSummaryRustRow {
  salesCount: number;
  revenueCents: number;
  netCents: number;
  costCents: number;
  profitCents: number;
  discountCents: number;
  taxCents: number;
  topProducts: ProductSummaryRow[];
  byCashier: CashierSummaryRow[];
}

function toPeriodSummary(row: PeriodSummaryRustRow): PeriodSummary {
  return {
    salesCount: row.salesCount,
    revenueCents: row.revenueCents,
    netCents: row.netCents,
    costCents: row.costCents,
    profitCents: row.profitCents,
    discountCents: row.discountCents,
    taxCents: row.taxCents,
    topProducts: row.topProducts.map((p) => ({
      productId: p.productId,
      name: p.name,
      qty: p.qty,
      revenueCents: p.revenueCents,
    })),
    byCashier: row.byCashier.map((c) => ({
      cashierUid: c.cashierId,
      count: c.count,
      revenueCents: c.revenueCents,
    })),
  };
}

export const summariesRepo = {
  // SUM/GROUP BY already happens in SQL (see get_summary_range in
  // src-tauri/src/commands/reports.rs) -- this just reshapes the Rust
  // response's field names, it does not merge/aggregate anything itself.
  async getSummaryRange(fromKey: string, toKey: string, maxProducts = 10): Promise<PeriodSummary> {
    const row = await invoke<PeriodSummaryRustRow>("get_summary_range", {
      fromKey,
      toKey,
      maxProducts,
    });
    return toPeriodSummary(row);
  },
};
