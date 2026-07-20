import { describe, expect, it } from "vitest";
import { productSchema, saleSchema } from "./schemas";

describe("schemas", () => {
  it("accepts a valid product and rejects negative prices/non-integer cents", () => {
    const ok = {
      name: "Rice 5kg",
      nameLower: "rice 5kg",
      sku: "4791234567890",
      categoryId: "c1",
      unit: "pcs",
      costPriceCents: 90000,
      retailPriceCents: 110000,
      wholesalePriceCents: 100000,
      currency: "LKR",
      stockQty: 10,
      lowStockThreshold: 5,
      stockValueCents: 900000,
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
