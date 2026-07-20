import { describe, expect, it } from "vitest";
import { TEMPLATES } from "./index";
import type { SaleDoc } from "@/data/schemas";

const sale: SaleDoc = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [
    {
      productId: "p",
      name: "Rice",
      qty: 2,
      unitPriceCents: 110000,
      unitCostCents: 90000,
      discount: null,
    },
  ],
  subtotalCents: 220000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 220000,
  currency: "LKR",
  paidCents: 220000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "u",
  date: "2026-07-20T10:00:00.000Z",
};

describe("invoice templates", () => {
  for (const [name, tpl] of Object.entries(TEMPLATES)) {
    it(`${name} renders invoice number and totals`, () => {
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }));
      expect(def).toContain("INV-260720-A001");
      expect(def).toContain("Rs 2,200.00");
      expect(def).toContain("Nova Mart");
    });
  }
});
