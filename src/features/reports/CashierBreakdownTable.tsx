import { MoneyText } from "@/ui/money";

export function CashierBreakdownTable({
  rows,
}: {
  rows: { cashierUid: string; name: string; count: number; revenueCents: number }[];
}) {
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="border-b text-left text-muted-foreground">
          <th className="py-1.5 font-medium">Cashier</th>
          <th className="py-1.5 text-right font-medium">Sales</th>
          <th className="py-1.5 text-right font-medium">Revenue</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.cashierUid} className="border-b">
            <td className="py-1.5">{r.name}</td>
            <td className="text-right tabular-nums">{r.count}</td>
            <td className="text-right">
              <MoneyText cents={r.revenueCents} />
            </td>
          </tr>
        ))}
        {rows.length === 0 && (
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
