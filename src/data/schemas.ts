import { z } from "zod";

export const cents = z.number().int().min(0);
const centsAny = z.number().int(); // may be negative (balances, deltas, profit)
const isoDate = z.string().min(20); // ISO 8601 strings; deterministic offline

export const discountSchema = z.object({
  kind: z.enum(["percent", "fixed"]),
  value: z.number().min(0),
});

export const userSchema = z.object({
  name: z.string().min(1),
  role: z.enum(["admin", "cashier"]),
  active: z.boolean(),
});

export const categorySchema = z.object({
  name: z.string().min(1),
  sortOrder: z.number().int().min(0),
  active: z.boolean(),
});

export const productSchema = z.object({
  name: z.string().min(1),
  nameLower: z.string().min(1),
  sku: z.string().min(1),
  categoryId: z.string().min(1),
  unit: z.string().min(1), // "pcs", "kg", ...
  costPriceCents: cents,
  retailPriceCents: cents,
  wholesalePriceCents: cents,
  currency: z.literal("LKR"),
  stockQty: z.number(),
  lowStockThreshold: z.number().min(0),
  stockValueCents: cents,
  active: z.boolean(),
});

export const customerSchema = z.object({
  name: z.string().min(1),
  nameLower: z.string().min(1),
  phone: z.string().min(3),
  email: z.email().optional(),
  address: z.string().optional(),
  type: z.enum(["retail", "wholesale"]),
  balanceCents: centsAny,
  notes: z.string().optional(),
  active: z.boolean(),
});

export const supplierSchema = z.object({
  name: z.string().min(1),
  nameLower: z.string().min(1),
  phone: z.string().optional(),
  address: z.string().optional(),
  active: z.boolean(),
});

export const purchaseLineSchema = z.object({
  productId: z.string().min(1),
  name: z.string().min(1),
  qty: z.number().positive(),
  unitCostCents: cents,
});

export const purchaseSchema = z.object({
  supplierId: z.string().optional(),
  supplierName: z.string().optional(),
  lines: z.array(purchaseLineSchema).min(1),
  totalCents: cents,
  date: isoDate,
  createdBy: z.string().min(1),
});

export const saleLineSchema = z.object({
  productId: z.string().min(1),
  name: z.string().min(1),
  qty: z.number().positive(),
  unitPriceCents: cents,
  unitCostCents: cents,
  discount: discountSchema.nullish(),
});

export const saleSchema = z
  .object({
    invoiceNo: z.string().min(1),
    type: z.enum(["retail", "wholesale"]),
    customerId: z.string().optional(),
    customerName: z.string().optional(),
    lines: z.array(saleLineSchema).min(1),
    invoiceDiscount: discountSchema.nullish(),
    subtotalCents: cents,
    lineDiscountCents: cents,
    invoiceDiscountCents: cents,
    discountTotalCents: cents,
    taxRatePct: z.number().min(0).max(100).optional(),
    taxCents: cents,
    grandTotalCents: cents,
    currency: z.literal("LKR"),
    paidCents: cents,
    balanceCents: cents,
    paymentMethod: z.enum(["cash", "card", "credit"]),
    status: z.enum(["paid", "partial", "credit"]),
    cashierUid: z.string().min(1),
    date: isoDate,
  })
  .refine((s) => s.grandTotalCents === s.subtotalCents - s.discountTotalCents + s.taxCents, {
    message: "grand total inconsistent with subtotal/discounts/tax",
  })
  .refine((s) => s.balanceCents === Math.max(0, s.grandTotalCents - s.paidCents), {
    message: "balance inconsistent",
  });

export const paymentSchema = z.object({
  customerId: z.string().min(1),
  saleId: z.string().optional(),
  amountCents: z.number().int().positive(),
  method: z.enum(["cash", "card"]),
  date: isoDate,
  receivedBy: z.string().min(1),
});

export const stockMovementSchema = z.object({
  productId: z.string().min(1),
  kind: z.enum(["sale", "purchase", "adjustment"]),
  qtyDelta: z.number(),
  refId: z.string().optional(),
  note: z.string().optional(),
  date: isoDate,
  by: z.string().min(1),
});

export const businessSettingsSchema = z.object({
  name: z.string().min(1),
  address: z.string().optional(),
  phone: z.string().optional(),
  logoDataUrl: z.string().optional(),
  footerNote: z.string().optional(),
});

export const invoicingSettingsSchema = z.object({
  template: z.enum(["classic", "modern"]),
  prefix: z.string().min(1).max(6),
  taxEnabled: z.boolean(),
  taxRatePct: z.number().min(0).max(100),
  currency: z.literal("LKR"),
});

export type UserDoc = z.infer<typeof userSchema>;
export type CategoryDoc = z.infer<typeof categorySchema>;
export type ProductDoc = z.infer<typeof productSchema>;
export type CustomerDoc = z.infer<typeof customerSchema>;
export type SupplierDoc = z.infer<typeof supplierSchema>;
export type PurchaseDoc = z.infer<typeof purchaseSchema>;
export type SaleDoc = z.infer<typeof saleSchema>;
export type PaymentDoc = z.infer<typeof paymentSchema>;
export type StockMovementDoc = z.infer<typeof stockMovementSchema>;
export type BusinessSettings = z.infer<typeof businessSettingsSchema>;
export type InvoicingSettings = z.infer<typeof invoicingSettingsSchema>;

export const ledgerSchema = z.object({
  customerId: z.string().min(1),
  kind: z.enum(["sale", "payment"]),
  refId: z.string().min(1),
  label: z.string().min(1), // e.g. "Invoice INV-260720-A014" / "Payment (cash)"
  amountCents: z.number().int(), // +charge / -payment
  date: isoDate,
});
export type LedgerDoc = z.infer<typeof ledgerSchema>;

/** summaries/{YYMMDD} — written only via FieldValue.increment merges, so typed (not zod-parsed). */
export interface DailySummaryDoc {
  salesCount: number;
  revenueCents: number;
  netCents: number; // subtotal - discounts (tax excluded)
  costCents: number;
  profitCents: number; // netCents - costCents
  discountCents: number;
  taxCents: number;
  byCashier: Record<string, { count: number; revenueCents: number }>;
  products: Record<string, { name: string; qty: number; revenueCents: number }>;
}

export const DEFAULT_BUSINESS: BusinessSettings = { name: "My Shop" };
export const DEFAULT_INVOICING: InvoicingSettings = {
  template: "classic",
  prefix: "INV",
  taxEnabled: false,
  taxRatePct: 0,
  currency: "LKR",
};
