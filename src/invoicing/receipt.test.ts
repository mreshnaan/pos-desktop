import { describe, expect, it } from "vitest";
import { receiptHtml } from "./receipt";
import { DEFAULT_INVOICING } from "@/data/schemas";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";

const business: BusinessSettings = { name: "Nova Mart", address: "123 Main St", phone: "0771234567", footerNote: "Custom footer" };

const sale: SaleDoc = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [{ productId: "p", name: "Rice", qty: 1, unitPriceCents: 100000, unitCostCents: 80000, discount: null }],
  subtotalCents: 100000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 100000,
  currency: "LKR",
  paidCents: 100000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "u",
  date: "2026-07-20T10:00:00.000Z",
};

describe("receiptHtml", () => {
  it("includes business contact and footer note by default", () => {
    const html = receiptHtml(sale, business, DEFAULT_INVOICING);
    expect(html).toContain("123 Main St");
    expect(html).toContain("0771234567");
    expect(html).toContain("Custom footer");
  });

  it("omits business contact when showBusinessContact is false", () => {
    const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showBusinessContact: false };
    const html = receiptHtml(sale, business, invoicing);
    expect(html).not.toContain("123 Main St");
    expect(html).not.toContain("0771234567");
  });

  it("omits the footer note when showFooterNote is false", () => {
    const invoicing: InvoicingSettings = { ...DEFAULT_INVOICING, showFooterNote: false };
    const html = receiptHtml(sale, business, invoicing);
    expect(html).not.toContain("Custom footer");
  });
});
