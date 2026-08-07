import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { MoneyText } from "@/ui/money";

export function DuesTable({ customers }: { customers: WithId<CustomerDoc>[] }) {
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="border-b text-left text-muted-foreground">
          <th className="py-1.5 font-medium">Customer</th>
          <th className="py-1.5 text-right font-medium">Balance due</th>
        </tr>
      </thead>
      <tbody>
        {customers.map((c) => (
          <tr key={c.id} className="border-b">
            <td className="py-1.5">{c.name}</td>
            <td className="text-right text-red-600">
              <MoneyText cents={c.balanceCents} />
            </td>
          </tr>
        ))}
        {customers.length === 0 && (
          <tr>
            <td className="py-4 text-muted-foreground" colSpan={2}>
              No outstanding dues
            </td>
          </tr>
        )}
      </tbody>
    </table>
  );
}
