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
