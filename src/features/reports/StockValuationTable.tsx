import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { MoneyText } from "@/ui/money";
import { stockValuation } from "./reportMath";

/**
 * Props-only: the walk over every product (`productsRepo.iterateAll()`) is expensive on a large
 * catalog, so ReportsPage only runs that query once this section is expanded (`expanded`/`onToggle`
 * drive a `useQuery({ enabled: expanded })` up there) — this component just renders whatever it's given.
 */
export function StockValuationTable({
  expanded,
  onToggle,
  loading,
  products,
}: {
  expanded: boolean;
  onToggle: () => void;
  loading: boolean;
  products: WithId<ProductDoc>[];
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
            <p className="text-sm text-gray-500">Loading…</p>
          ) : (
            <>
              <p className="mb-2 text-sm text-gray-600">
                Total value: <MoneyText cents={stockValuation(products)} />
              </p>
              <table className="w-full text-sm">
                <thead>
                  <tr className="border-b text-left text-gray-500">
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
                        <MoneyText cents={Math.max(0, p.stockQty) * p.costPriceCents} />
                      </td>
                    </tr>
                  ))}
                  {products.length === 0 && (
                    <tr>
                      <td className="py-4 text-gray-500" colSpan={3}>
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
