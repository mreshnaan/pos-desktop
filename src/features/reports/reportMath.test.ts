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
