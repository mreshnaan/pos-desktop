import { Badge } from "@/components/ui/badge";

export function StockBadge({ stockQty, lowStockThreshold }: { stockQty: number; lowStockThreshold: number }) {
  if (stockQty <= 0) return <Badge variant="destructive">Out of stock</Badge>;
  if (stockQty <= lowStockThreshold) return <Badge variant="destructive">Low</Badge>;
  return null;
}
