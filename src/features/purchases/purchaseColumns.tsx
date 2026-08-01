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
      id: "supplier",
      header: "Supplier",
      cell: ({ row }) => row.original.supplierName ?? "Walk-in",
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
