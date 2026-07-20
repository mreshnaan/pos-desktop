import { assertCents, discountAmount, percentOf, type Cents, type Discount } from "./money";

export interface SaleLine {
  productId: string;
  name: string;
  qty: number; // fractional allowed (kg etc.)
  unitPriceCents: Cents;
  unitCostCents: Cents;
  discount?: Discount | null;
}

export interface SaleTotals {
  subtotalCents: Cents;
  lineDiscountCents: Cents;
  invoiceDiscountCents: Cents;
  discountTotalCents: Cents;
  taxCents: Cents;
  grandTotalCents: Cents;
  costTotalCents: Cents;
  profitCents: Cents;
}

export function lineSubtotal(l: SaleLine): Cents {
  assertCents(l.unitPriceCents);
  if (l.qty <= 0) throw new Error("qty must be > 0");
  return Math.round(l.qty * l.unitPriceCents);
}

export function lineTotal(l: SaleLine): Cents {
  const sub = lineSubtotal(l);
  return sub - discountAmount(sub, l.discount);
}

export function computeTotals(i: {
  lines: SaleLine[];
  invoiceDiscount?: Discount | null;
  taxRatePct?: number | null;
}): SaleTotals {
  const subtotalCents = i.lines.reduce((s, l) => s + lineSubtotal(l), 0);
  const lineDiscountCents = i.lines.reduce(
    (s, l) => s + discountAmount(lineSubtotal(l), l.discount),
    0,
  );
  const afterLine = subtotalCents - lineDiscountCents;
  const invoiceDiscountCents = discountAmount(afterLine, i.invoiceDiscount);
  const net = afterLine - invoiceDiscountCents;
  const taxCents = i.taxRatePct ? percentOf(net, i.taxRatePct) : 0;
  const costTotalCents = i.lines.reduce((s, l) => s + Math.round(l.qty * l.unitCostCents), 0);
  return {
    subtotalCents,
    lineDiscountCents,
    invoiceDiscountCents,
    discountTotalCents: lineDiscountCents + invoiceDiscountCents,
    taxCents,
    grandTotalCents: net + taxCents,
    costTotalCents,
    profitCents: net - costTotalCents,
  };
}

export function changeDue(grandTotalCents: Cents, tenderedCents: Cents): Cents {
  return Math.max(0, tenderedCents - grandTotalCents);
}

export function paymentStatus(
  grandTotalCents: Cents,
  paidCents: Cents,
): "paid" | "partial" | "credit" {
  if (paidCents >= grandTotalCents) return "paid";
  if (paidCents > 0) return "partial";
  return "credit";
}
