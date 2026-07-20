import type { ColumnDef } from "@tanstack/react-table";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

export function buildProductColumns(opts: {
  showCost: boolean; // admin only — cashiers never see cost (spec §8)
  isAdmin: boolean;
  onEdit: (r: WithId<ProductDoc>) => void;
  onAdjust: (r: WithId<ProductDoc>) => void;
  onDeactivate: (r: WithId<ProductDoc>) => void;
}): ColumnDef<WithId<ProductDoc>, any>[] {
  return [
    { accessorKey: "name", header: "Name" },
    {
      accessorKey: "sku",
      header: "SKU",
      cell: ({ getValue }) => <span className="font-mono text-xs">{getValue<string>()}</span>,
    },
    ...(opts.showCost
      ? [
          {
            accessorKey: "costPriceCents",
            header: "Cost",
            cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
          } as ColumnDef<WithId<ProductDoc>, any>,
        ]
      : []),
    {
      accessorKey: "retailPriceCents",
      header: "Retail",
      cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
    },
    {
      accessorKey: "wholesalePriceCents",
      header: "Wholesale",
      cell: ({ getValue }) => <MoneyText cents={getValue<number>()} />,
    },
    {
      accessorKey: "stockQty",
      header: "Stock",
      cell: ({ row }) => (
        <>
          {row.original.stockQty}{" "}
          {row.original.stockQty <= row.original.lowStockThreshold && (
            <Badge variant="destructive">Low</Badge>
          )}
        </>
      ),
    },
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <div className="space-x-1 text-right">
          {opts.isAdmin && (
            <Button size="sm" variant="outline" onClick={() => opts.onEdit(row.original)}>
              Edit
            </Button>
          )}
          <Button size="sm" variant="outline" onClick={() => opts.onAdjust(row.original)}>
            Stock
          </Button>
          {opts.isAdmin && (
            <Button size="sm" variant="destructive" onClick={() => opts.onDeactivate(row.original)}>
              Remove
            </Button>
          )}
        </div>
      ),
    },
  ];
}
