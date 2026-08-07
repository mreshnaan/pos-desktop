import { ledgerRepo } from "@/data/repositories/ledger";
import { useInfiniteList } from "@/data/useInfiniteList";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

export function StatementTab({ customerId }: { customerId: string }) {
  const q = useInfiniteList(["ledger", customerId], (after) =>
    ledgerRepo.listForCustomer(customerId, after),
  );

  return (
    <div>
      <table className="w-full text-sm">
        <tbody>
          {q.rows.map((r) => (
            <tr key={r.id} className="border-b">
              <td className="py-1.5">{r.date.slice(0, 10)}</td>
              <td>{r.label}</td>
              <td className={`text-right ${r.amountCents < 0 ? "text-green-700" : ""}`}>
                <MoneyText cents={r.amountCents} />
              </td>
            </tr>
          ))}
          {q.rows.length === 0 && (
            <tr>
              <td className="py-4 text-muted-foreground">No activity yet</td>
            </tr>
          )}
        </tbody>
      </table>
      {q.hasNextPage && (
        <Button
          variant="ghost"
          size="sm"
          className="mt-2 w-full"
          disabled={q.isFetchingNextPage}
          onClick={() => void q.fetchNextPage()}
        >
          Load more
        </Button>
      )}
    </div>
  );
}
