import { create } from "zustand";
import type { Discount } from "@/domain/money";
import { computeTotals, type SaleLine, type SaleTotals } from "@/domain/sale";
import { pickUnitPrice } from "@/domain/pricing";
import type { CustomerDoc, ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

interface CartState {
  lines: SaleLine[];
  customer: WithId<CustomerDoc> | null;
  invoiceDiscount: Discount | null;
  addProduct(p: WithId<ProductDoc>, qty?: number): void;
  setQty(productId: string, qty: number): void;
  setUnitPrice(productId: string, cents: number): void;
  setLineDiscount(productId: string, d: Discount | null): void;
  setCustomer(c: WithId<CustomerDoc> | null): void;
  setInvoiceDiscount(d: Discount | null): void;
  clear(): void;
}

export const useCartStore = create<CartState>((set, get) => ({
  lines: [],
  customer: null,
  invoiceDiscount: null,

  addProduct(p, qty = 1) {
    rememberPrices(p);
    const tier = get().customer?.type ?? "retail";
    const existing = get().lines.find((l) => l.productId === p.id);
    if (existing) {
      set({
        lines: get().lines.map((l) => (l.productId === p.id ? { ...l, qty: l.qty + qty } : l)),
      });
    } else {
      set({
        lines: [
          ...get().lines,
          {
            productId: p.id,
            name: p.name,
            qty,
            unitPriceCents: pickUnitPrice(p, tier),
            unitCostCents: p.costPriceCents,
            discount: null,
          },
        ],
      });
    }
  },
  setQty(productId, qty) {
    set({
      lines:
        qty <= 0
          ? get().lines.filter((l) => l.productId !== productId)
          : get().lines.map((l) => (l.productId === productId ? { ...l, qty } : l)),
    });
  },
  setUnitPrice(productId, cents) {
    set({
      lines: get().lines.map((l) =>
        l.productId === productId ? { ...l, unitPriceCents: cents } : l,
      ),
    });
  },
  setLineDiscount(productId, d) {
    set({ lines: get().lines.map((l) => (l.productId === productId ? { ...l, discount: d } : l)) });
  },
  setCustomer(c) {
    // Re-price: only lines still at a standard tier price get swapped, custom prices stay.
    set({ customer: c });
    const tier = c?.type ?? "retail";
    set({ lines: get().lines.map((l) => ({ ...l, unitPriceCents: repriceIfStandard(l, tier) })) });
  },
  setInvoiceDiscount(d) {
    set({ invoiceDiscount: d });
  },
  clear() {
    set({ lines: [], customer: null, invoiceDiscount: null });
  },
}));

// Custom-priced lines can't be detected without the product, so store keeps a map of
// last-known standard prices per product for accurate re-pricing.
const standardPrices = new Map<string, { retail: number; wholesale: number }>();
export function rememberPrices(p: WithId<ProductDoc>) {
  standardPrices.set(p.id, { retail: p.retailPriceCents, wholesale: p.wholesalePriceCents });
}
function repriceIfStandard(l: SaleLine, tier: "retail" | "wholesale"): number {
  const std = standardPrices.get(l.productId);
  if (!std) return l.unitPriceCents;
  const wasStandard = l.unitPriceCents === std.retail || l.unitPriceCents === std.wholesale;
  return wasStandard ? (tier === "wholesale" ? std.wholesale : std.retail) : l.unitPriceCents;
}

export function cartTotals(
  s: Pick<CartState, "lines" | "invoiceDiscount">,
  taxRatePct?: number | null,
): SaleTotals {
  return computeTotals({ lines: s.lines, invoiceDiscount: s.invoiceDiscount, taxRatePct });
}
