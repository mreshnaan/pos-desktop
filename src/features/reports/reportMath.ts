import type { ProductDoc } from "@/data/schemas";

export function stockValuation(products: ProductDoc[]): number {
  return products.reduce((a, p) => a + Math.max(0, p.stockQty) * p.costPriceCents, 0);
}
