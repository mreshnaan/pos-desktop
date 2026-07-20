import type { ColumnDef } from "@tanstack/react-table";
import type { SupplierDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";

export function buildSupplierColumns(opts: {
  onEdit: (r: WithId<SupplierDoc>) => void;
}): ColumnDef<WithId<SupplierDoc>, any>[] {
  return [
    { accessorKey: "name", header: "Name" },
    { accessorKey: "phone", header: "Phone" },
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <div className="space-x-1 text-right">
          <Button size="sm" variant="outline" onClick={() => opts.onEdit(row.original)}>
            Edit
          </Button>
        </div>
      ),
    },
  ];
}
