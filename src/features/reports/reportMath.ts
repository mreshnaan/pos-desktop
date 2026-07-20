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
