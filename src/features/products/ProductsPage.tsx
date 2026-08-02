import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { productsRepo, type ProductFilters } from "@/data/repositories/products";
import { SEARCH_RESULT_LIMIT } from "@/data/repositories/constants";
import { categoriesRepo } from "@/data/repositories/categories";
import type { CategoryDoc, ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { useDebounced } from "@/ui/useDebounced";
import { useInfiniteList } from "@/data/useInfiniteList";
import { buildProductColumns } from "./productColumns";
import { ProductFormDialog } from "./ProductFormDialog";
import { StockAdjustDialog } from "./StockAdjustDialog";
import { ProductFiltersBar } from "./ProductFiltersBar";

export default function ProductsPage() {
  const { isAdmin } = useAuth();
  const qc = useQueryClient();
  const [filter, setFilter] = useState("");
  const search = useDebounced(filter.trim());
  const [categories, setCategories] = useState<WithId<CategoryDoc>[]>([]);
  const [editing, setEditing] = useState<WithId<ProductDoc> | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [adjusting, setAdjusting] = useState<WithId<ProductDoc> | null>(null);

  useEffect(() => categoriesRepo.watchAll(setCategories), []);

  const [filters, setFilters] = useState<ProductFilters>({});
  // Paginated browse (infinite scroll) when not searching — filters run server-side,
  // and being part of the queryKey they reset pagination when changed:
  const paged = useInfiniteList(["products", filters], (after) =>
    productsRepo.listPage(filters, after),
  );
  // …server-side prefix search when the box has text (limited, debounced — never full loads)
  const searched = useQuery({
    queryKey: ["products", "search", search],
    queryFn: () => productsRepo.searchByName(search, SEARCH_RESULT_LIMIT),
    enabled: search.length > 0,
  });

  const rows = search ? (searched.data ?? []) : paged.rows;
  const invalidate = () => void qc.invalidateQueries({ queryKey: ["products"] });

  const columns = useMemo(
    () =>
      buildProductColumns({
        showCost: isAdmin,
        isAdmin,
        onEdit: (r) => {
          setEditing(r);
          setFormOpen(true);
        },
        onAdjust: (r) => setAdjusting(r),
        onDeactivate: (r) => {
          void (async () => {
            try {
              await productsRepo.deactivate(r.id);
              toast.success("Removed");
              invalidate();
            } catch {
              toast.error("Failed to remove product");
            }
          })();
        },
      }),
    [isAdmin],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Products</h1>
        {isAdmin && (
          <Button
            onClick={() => {
              setEditing(null);
              setFormOpen(true);
            }}
          >
            New product
          </Button>
        )}
      </div>
      <ProductFiltersBar
        search={filter}
        onSearch={setFilter}
        filters={filters}
        onFilters={setFilters}
        categories={categories}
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
      <ProductFormDialog
        open={formOpen}
        onClose={() => {
          setFormOpen(false);
          invalidate();
        }}
        editing={editing}
        categories={categories}
      />
      <StockAdjustDialog
        open={!!adjusting}
        onClose={() => {
          setAdjusting(null);
          invalidate();
        }}
        product={adjusting}
      />
    </div>
  );
}
