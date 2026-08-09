import type { ColumnDef } from "@tanstack/react-table";
import type { QuotationDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

type DisplayStatus = "Open" | "Expired" | "Converted";

function displayStatus(q: WithId<QuotationDoc>): DisplayStatus {
  if (q.status === "converted") return "Converted";
  return q.expiresAt < new Date().toISOString() ? "Expired" : "Open";
}

const STATUS_VARIANT: Record<DisplayStatus, "default" | "secondary" | "destructive"> = {
  Open: "default",
  Expired: "destructive",
  Converted: "secondary",
};

export function buildQuotationColumns(opts: {
  onView: (r: WithId<QuotationDoc>) => void;
  onConvert: (r: WithId<QuotationDoc>) => void;
}): ColumnDef<WithId<QuotationDoc>, any>[] {
  return [
    { accessorKey: "quoteNo", header: "Quote #" },
    {
      accessorKey: "date",
      header: "Date",
      cell: ({ getValue }) => getValue<string>().slice(0, 10),
    },
    {
      accessorKey: "customerName",
      header: "Customer",
      cell: ({ getValue }) => getValue<string | undefined>() ?? "Walk-in",
    },
    {
      id: "status",
      header: "Status",
      cell: ({ row }) => {
        const s = displayStatus(row.original);
        return <Badge variant={STATUS_VARIANT[s]}>{s}</Badge>;
      },
    },
    {
      accessorKey: "expiresAt",
      header: "Expires",
      cell: ({ getValue }) => getValue<string>().slice(0, 10),
    },
    {
      accessorKey: "grandTotalCents",
      header: "Total",
      cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
    },
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <div className="flex justify-end gap-2">
          <Button size="sm" variant="outline" onClick={() => opts.onView(row.original)}>
            View
          </Button>
          {row.original.status === "open" && (
            <Button size="sm" onClick={() => opts.onConvert(row.original)}>
              Convert to Sale
            </Button>
          )}
        </div>
      ),
    },
  ];
}
