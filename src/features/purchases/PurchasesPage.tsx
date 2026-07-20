import { useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { purchasesRepo, type PurchaseFilters } from "@/data/repositories/purchases";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { useInfiniteList } from "@/data/useInfiniteList";
import { buildPurchaseColumns } from "./purchaseColumns";
import { PurchaseFormDialog } from "./PurchaseFormDialog";
import { PurchaseFiltersBar } from "./PurchaseFiltersBar";

export default function PurchasesPage() {
  const qc = useQueryClient();
  const [formOpen, setFormOpen] = useState(false);
  const [filters, setFilters] = useState<PurchaseFilters>({});

  // Paginated browse (infinite scroll) — filters run server-side, and being part
  // of the queryKey they reset pagination when changed.
  const paged = useInfiniteList(["purchases", filters], (after) =>
    purchasesRepo.listPage(filters, after),
  );

  const invalidate = () => {
    void qc.invalidateQueries({ queryKey: ["purchases"] });
    // A purchase updates product stock + weighted-average cost, so any screen
    // reading products (Products page, POS) must refetch too.
    void qc.invalidateQueries({ queryKey: ["products"] });
  };

  const columns = useMemo(() => buildPurchaseColumns(), []);

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Purchases</h1>
        <Button onClick={() => setFormOpen(true)}>New purchase</Button>
      </div>
      <PurchaseFiltersBar filters={filters} onFilters={setFilters} />
      <DataTable
        columns={columns}
        data={paged.rows}
        onEndReached={() => {
          if (paged.hasNextPage && !paged.isFetchingNextPage) void paged.fetchNextPage();
        }}
        loadingMore={paged.isFetchingNextPage}
      />
      <PurchaseFormDialog
        open={formOpen}
        onClose={() => setFormOpen(false)}
        onSaved={invalidate}
      />
    </div>
  );
}
