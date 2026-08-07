import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { MoneyText } from "@/ui/money";

/**
 * Props-only: the walk over every product (`productsRepo.iterateAll()`) is expensive on a large
 * catalog, so ReportsPage only runs that query once this section is expanded (`expanded`/`onToggle`
 * drive a `useQuery({ enabled: expanded })` up there) — this component just renders whatever it's given.
 * The grand total, though, comes from a cheap SQL SUM over a generated column (`totalValueCents`,
 * via get_total_stock_value) that ReportsPage fetches eagerly, independent of this section's expand state.
 */
export function StockValuationTable({
  expanded,
  onToggle,
  loading,
  products,
  totalValueCents,
}: {
  expanded: boolean;
  onToggle: () => void;
  loading: boolean;
  products: WithId<ProductDoc>[];
  totalValueCents: number | undefined;
}) {
  return (
    <Card>
      <CardHeader className="flex flex-row items-center justify-between space-y-0 pb-2">
        <CardTitle>Stock valuation</CardTitle>
        <Button variant="outline" size="sm" onClick={onToggle}>
          {expanded ? "Hide" : "Show"}
        </Button>
      </CardHeader>
      {expanded && (
        <CardContent>
          {loading ? (
            <p className="text-sm text-muted-foreground">Loading…</p>
          ) : (
            <>
              <p className="mb-2 text-sm text-muted-foreground">
                Total value: <MoneyText cents={totalValueCents ?? 0} />
              </p>
              <table className="w-full text-sm">
                <thead>
                  <tr className="border-b text-left text-muted-foreground">
                    <th className="py-1.5 font-medium">Product</th>
                    <th className="py-1.5 text-right font-medium">Stock qty</th>
                    <th className="py-1.5 text-right font-medium">Value</th>
                  </tr>
                </thead>
                <tbody>
                  {products.map((p) => (
                    <tr key={p.id} className="border-b">
                      <td className="py-1.5">{p.name}</td>
                      <td className="text-right tabular-nums">{p.stockQty}</td>
                      <td className="text-right">
                        <MoneyText cents={p.stockValueCents} />
                      </td>
                    </tr>
                  ))}
                  {products.length === 0 && (
                    <tr>
                      <td className="py-4 text-muted-foreground" colSpan={3}>
                        No products
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </>
          )}
        </CardContent>
      )}
    </Card>
  );
}
