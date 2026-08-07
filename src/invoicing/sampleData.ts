import type { SaleDoc } from "@/data/schemas";

export const SAMPLE_SALE: SaleDoc = {
  invoiceNo: "INV-260101-A001",
  type: "retail",
  customerName: "Sample Customer",
  lines: [
    { productId: "sample-1", name: "Sample Item A", qty: 2, unitPriceCents: 50000, unitCostCents: 30000, discount: null },
    { productId: "sample-2", name: "Sample Item B", qty: 1, unitPriceCents: 150000, unitCostCents: 100000, discount: null },
  ],
  subtotalCents: 250000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxRatePct: 10,
  taxCents: 25000,
  grandTotalCents: 275000,
  currency: "LKR",
  paidCents: 275000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "sample-cashier",
  date: "2026-01-01T10:00:00.000Z",
};

export const SAMPLE_CASHIER_NAME = "Sample Cashier";
