import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

export function LowStockList({ products }: { products: WithId<ProductDoc>[] }) {
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="border-b text-left text-gray-500">
          <th className="py-1.5 font-medium">Product</th>
          <th className="py-1.5 text-right font-medium">In stock</th>
          <th className="py-1.5 text-right font-medium">Threshold</th>
        </tr>
      </thead>
      <tbody>
        {products.map((p) => (
          <tr key={p.id} className="border-b">
            <td className="py-1.5">{p.name}</td>
            <td className="text-right text-red-600 tabular-nums">{p.stockQty}</td>
            <td className="text-right text-gray-500 tabular-nums">{p.lowStockThreshold}</td>
          </tr>
        ))}
        {products.length === 0 && (
          <tr>
            <td className="py-4 text-gray-500" colSpan={3}>
              No low-stock products
            </td>
          </tr>
        )}
      </tbody>
    </table>
  );
}
