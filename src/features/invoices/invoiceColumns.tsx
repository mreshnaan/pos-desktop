import type { ColumnDef } from "@tanstack/react-table";
import type { SaleDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

const STATUS_VARIANT: Record<SaleDoc["status"], "default" | "secondary" | "destructive"> = {
  paid: "default",
  partial: "secondary",
  credit: "destructive",
};

export function buildInvoiceColumns(opts: {
  onView: (r: WithId<SaleDoc>) => void;
}): ColumnDef<WithId<SaleDoc>, any>[] {
  return [
    { accessorKey: "invoiceNo", header: "Invoice #" },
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
      accessorKey: "status",
      header: "Status",
      cell: ({ getValue }) => {
        const status = getValue<SaleDoc["status"]>();
        return <Badge variant={STATUS_VARIANT[status]}>{status}</Badge>;
      },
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
        <div className="text-right">
          <Button size="sm" variant="outline" onClick={() => opts.onView(row.original)}>
            View
          </Button>
        </div>
      ),
    },
  ];
}
