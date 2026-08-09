import { describe, expect, it } from "vitest";
import { TEMPLATES } from "./index";
import type { InvoicingSettings } from "@/data/schemas";
import { DEFAULT_INVOICING } from "@/data/schemas";
import type { PrintableSale } from "./types";

const sale: PrintableSale = {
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
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 220000,
  paidCents: 220000,
  balanceCents: 0,
  date: "2026-07-20T10:00:00.000Z",
};

const quote: PrintableSale = { ...sale, invoiceNo: "QUO-260720-A001" };
delete (quote as { paidCents?: number }).paidCents;
delete (quote as { balanceCents?: number }).balanceCents;

describe("invoice templates", () => {
  for (const [name, tpl] of Object.entries(TEMPLATES)) {
    it(`${name} renders invoice number and totals`, () => {
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, DEFAULT_INVOICING, undefined, "invoice"));
      expect(def).toContain("INV-260720-A001");
      expect(def).toContain("Rs 2,200.00");
      expect(def).toContain("Nova Mart");
    });

    it(`${name} respects showBusinessContact = false`, () => {
      const business = { name: "Nova Mart", address: "Hidden Address", phone: "0000000000" };
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showBusinessContact: false };
      const def = JSON.stringify(tpl(sale, business, invoicing, undefined, "invoice"));
      expect(def).not.toContain("Hidden Address");
      expect(def).not.toContain("0000000000");
    });

    it(`${name} respects showCashierName = true with a provided name`, () => {
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showCashierName: true };
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, invoicing, "Jane Cashier", "invoice"));
      expect(def).toContain("Jane Cashier");
    });

    it(`${name} uses the accent color`, () => {
      const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, accentColor: "#ff5500" };
      const def = JSON.stringify(tpl(sale, { name: "Nova Mart" }, invoicing, undefined, "invoice"));
      expect(def).toContain("#ff5500");
    });

    it(`${name} renders the business logo when set`, () => {
      const business = { name: "Nova Mart", logoDataUrl: "data:image/png;base64,FAKE_LOGO_BYTES" };
      const def = JSON.stringify(tpl(sale, business, DEFAULT_INVOICING, undefined, "invoice"));
      expect(def).toContain("FAKE_LOGO_BYTES");
    });

    it(`${name} renders QUOTATION (not INVOICE) for a quotation document`, () => {
      const def = JSON.stringify(tpl(quote, { name: "Nova Mart" }, DEFAULT_INVOICING, undefined, "quotation"));
      expect(def.toUpperCase()).toContain("QUOTATION");
      expect(def).toContain("QUO-260720-A001");
      expect(def).not.toContain("Balance due");
      expect(def).not.toContain("\"Paid\"");
    });
  }
});
