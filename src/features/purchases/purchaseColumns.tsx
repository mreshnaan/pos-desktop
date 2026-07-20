import type { ColumnDef } from "@tanstack/react-table";
import type { PurchaseDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { MoneyText } from "@/ui/money";

export function buildPurchaseColumns(): ColumnDef<WithId<PurchaseDoc>, any>[] {
  return [
    {
      accessorKey: "date",
      header: "Date",
      cell: ({ getValue }) => new Date(getValue<string>()).toLocaleString(),
    },
    {
      accessorKey: "supplierId",
      header: "Supplier",
      // PurchaseDoc stores only a supplierId (no denormalized supplier name,
      // unlike SaleDoc.customerName) — resolving it to a name would require
      // an ad-hoc cross-collection join in the table, which is out of scope
      // here. Show the raw id, or a walk-in fallback when absent.
      cell: ({ getValue }) => {
        const id = getValue<string | undefined>();
        return id ? <span className="font-mono text-xs">{id}</span> : "Walk-in";
      },
    },
    {
      id: "lineCount",
      header: "Lines",
      cell: ({ row }) => row.original.lines.length,
    },
    {
      accessorKey: "totalCents",
      header: "Total",
      cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
    },
  ];
}
