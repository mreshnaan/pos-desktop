import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import type { ColumnDef } from "@tanstack/react-table";
import { categoriesRepo, orderCategoriesForDisplay } from "@/data/repositories/categories";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { CategoryFormDialog } from "./CategoryFormDialog";

export default function CategoriesPage() {
  const [rows, setRows] = useState<WithId<CategoryDoc>[]>([]);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<WithId<CategoryDoc> | null>(null);

  useEffect(() => categoriesRepo.watchAll(setRows), []);

  const orderedRows = useMemo(() => orderCategoriesForDisplay(rows), [rows]);

  const columns = useMemo<ColumnDef<WithId<CategoryDoc>, any>[]>(
    () => [
      {
        accessorKey: "name",
        header: "Name",
        cell: ({ row }) => (
          <span className={row.original.parentId ? "pl-6 text-muted-foreground" : "font-medium"}>
            {row.original.name}
          </span>
        ),
      },
      { accessorKey: "sortOrder", header: "Order" },
      {
        id: "actions",
        header: "",
        cell: ({ row }) => (
          <div className="space-x-2 text-right">
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                setEditing(row.original);
                setDialogOpen(true);
              }}
            >
              Edit
            </Button>
            <Button
              size="sm"
              variant="destructive"
              onClick={() =>
                void categoriesRepo
                  .deactivate(row.original.id)
                  .then(
                    () => toast.success("Removed"),
                    (e: unknown) => toast.error(e instanceof Error ? e.message : String(e)),
                  )
              }
            >
              Remove
            </Button>
          </div>
        ),
      },
    ],
    [],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <h1 className="text-xl font-bold">Categories</h1>
        <Button
          onClick={() => {
            setEditing(null);
            setDialogOpen(true);
          }}
        >
          New category
        </Button>
      </div>
      <DataTable columns={columns} data={orderedRows} />
      <CategoryFormDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        editing={editing}
        categories={rows}
      />
    </div>
  );
}
