import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { suppliersRepo } from "@/data/repositories/suppliers";
import { SEARCH_RESULT_LIMIT } from "@/data/repositories/constants";
import type { SupplierDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { DataTable } from "@/ui/DataTable";
import { useDebounced } from "@/ui/useDebounced";
import { useInfiniteList } from "@/data/useInfiniteList";
import { buildSupplierColumns } from "./supplierColumns";
import { SupplierFormDialog } from "./SupplierFormDialog";

export default function SuppliersPage() {
  const qc = useQueryClient();
  const [filter, setFilter] = useState("");
  const search = useDebounced(filter.trim());
  const [editing, setEditing] = useState<WithId<SupplierDoc> | null>(null);
  const [formOpen, setFormOpen] = useState(false);

  // Paginated browse (infinite scroll) when not searching — suppliersRepo.listPage
  // takes no filters, just cursor pagination.
  const paged = useInfiniteList(["suppliers"], (after) => suppliersRepo.listPage(after));
  // …server-side prefix search when the box has text (limited, debounced — never full loads)
  const searched = useQuery({
    queryKey: ["suppliers", "search", search],
    queryFn: () => suppliersRepo.searchByName(search, SEARCH_RESULT_LIMIT),
    enabled: search.length > 0,
  });

  const rows = search ? (searched.data ?? []) : paged.rows;
  const invalidate = () => void qc.invalidateQueries({ queryKey: ["suppliers"] });

  const columns = useMemo(
    () =>
      buildSupplierColumns({
        onEdit: (r) => {
          setEditing(r);
          setFormOpen(true);
        },
      }),
    [],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Suppliers</h1>
        <Button
          onClick={() => {
            setEditing(null);
            setFormOpen(true);
          }}
        >
          New supplier
        </Button>
      </div>
      <Input
        className="max-w-xs"
        placeholder="Search name…"
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
      />
      <DataTable
        columns={columns}
        data={rows}
        onEndReached={
          search
            ? undefined
            : () => {
                if (paged.hasNextPage && !paged.isFetchingNextPage) void paged.fetchNextPage();
              }
        }
        loadingMore={paged.isFetchingNextPage}
      />
      <SupplierFormDialog
        open={formOpen}
        onClose={() => {
          setFormOpen(false);
          invalidate();
        }}
        editing={editing}
      />
    </div>
  );
}
