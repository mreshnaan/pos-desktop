import type { PeriodSummary } from "@/data/repositories/summaries";
import { MoneyText } from "@/ui/money";

export function TopProductsTable({ products }: { products: PeriodSummary["topProducts"] }) {
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="border-b text-left text-muted-foreground">
          <th className="py-1.5 font-medium">Product</th>
          <th className="py-1.5 text-right font-medium">Qty</th>
          <th className="py-1.5 text-right font-medium">Revenue</th>
        </tr>
      </thead>
      <tbody>
        {products.map((p) => (
          <tr key={p.productId} className="border-b">
            <td className="py-1.5">{p.name}</td>
            <td className="text-right tabular-nums">{p.qty}</td>
            <td className="text-right">
              <MoneyText cents={p.revenueCents} />
            </td>
          </tr>
        ))}
        {products.length === 0 && (
          <tr>
            <td className="py-4 text-muted-foreground" colSpan={3}>
              No sales in this range
            </td>
          </tr>
        )}
      </tbody>
    </table>
  );
}
