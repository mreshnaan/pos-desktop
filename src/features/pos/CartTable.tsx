import { toast } from "sonner";
import type { SaleLine } from "@/domain/sale";
import { lineTotal } from "@/domain/sale";
import { useCartStore } from "./cartStore";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { MoneyText } from "@/ui/money";

export function CartTable({
  lines,
  stockByProduct,
}: {
  lines: SaleLine[];
  stockByProduct: Record<string, number>;
}) {
  const { setQty, setLineDiscount } = useCartStore();
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="border-b text-left text-xs uppercase text-muted-foreground">
          <th className="py-1">Item</th>
          <th>Qty</th>
          <th>Price</th>
          <th>Disc %</th>
          <th className="text-right">Total</th>
          <th />
        </tr>
      </thead>
      <tbody>
        {lines.map((l) => (
          <tr key={l.productId} className="border-b">
            <td className="py-1.5">{l.name}</td>
            <td className="w-20">
              <Input
                type="number"
                step="any"
                min="0"
                max={stockByProduct[l.productId]}
                value={l.qty}
                onChange={(e) => {
                  const stock = stockByProduct[l.productId];
                  const wanted = Number(e.target.value);
                  if (stock !== undefined && wanted > stock) {
                    toast.error(`${l.name}: only ${stock} in stock`);
                    setQty(l.productId, stock);
                    return;
                  }
                  setQty(l.productId, wanted);
                }}
              />
            </td>
            <td>
              <MoneyText cents={l.unitPriceCents} />
            </td>
            <td className="w-20">
              <Input
                type="number"
                min="0"
                max="100"
                value={l.discount?.kind === "percent" ? l.discount.value : ""}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  setLineDiscount(l.productId, v > 0 ? { kind: "percent", value: v } : null);
                }}
              />
            </td>
            <td className="text-right">
              <MoneyText cents={lineTotal(l)} />
            </td>
            <td className="w-8 text-right">
              <Button variant="ghost" size="sm" onClick={() => setQty(l.productId, 0)}>
                ✕
              </Button>
            </td>
          </tr>
        ))}
        {lines.length === 0 && (
          <tr>
            <td colSpan={6} className="py-8 text-center text-muted-foreground">
              Scan a product to start
            </td>
          </tr>
        )}
      </tbody>
    </table>
  );
}
