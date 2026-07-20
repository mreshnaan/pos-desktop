import { useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { salesRepo, type SaleFilters } from "@/data/repositories/sales";
import { settingsRepo } from "@/data/repositories/settings";
import {
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type InvoicingSettings,
  type SaleDoc,
} from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { useDebounced } from "@/ui/useDebounced";
import { useInfiniteList } from "@/data/useInfiniteList";
import { downloadInvoicePdf } from "@/invoicing/printService";
import { buildInvoiceColumns } from "./invoiceColumns";
import { InvoiceFiltersBar } from "./InvoiceFiltersBar";
import { InvoiceDetailDialog } from "./InvoiceDetailDialog";

export default function InvoicesPage() {
  const qc = useQueryClient();
  const [searchParams, setSearchParams] = useSearchParams();
  const [filter, setFilter] = useState("");
  const search = useDebounced(filter.trim());
  const [filters, setFilters] = useState<SaleFilters>({});
  const [viewing, setViewing] = useState<WithId<SaleDoc> | null>(null);
  const [business, setBusiness] = useState<BusinessSettings>(DEFAULT_BUSINESS);
  const [invoicing, setInvoicing] = useState<InvoicingSettings>(DEFAULT_INVOICING);

  useEffect(() => settingsRepo.watchBusiness(setBusiness), []);
  useEffect(() => settingsRepo.watchInvoicing(setInvoicing), []);

  // Paginated browse (infinite scroll) when not searching — filters run server-side,
  // and being part of the queryKey they reset pagination when changed:
  const paged = useInfiniteList(["sales", filters], (after) =>
    salesRepo.listPage(filters, after),
  );
  // …server-side invoice-number prefix search when the box has text (debounced — never full loads)
  const searched = useQuery({
    queryKey: ["sales", "search", search],
    queryFn: () => salesRepo.searchByInvoiceNo(search),
    enabled: search.length > 0,
  });

  const rows = search ? (searched.data ?? []) : paged.rows;
  const invalidate = () => void qc.invalidateQueries({ queryKey: ["sales"] });

  // POS (Task 16) navigates here as /invoices?justSold=<saleId> right after a completed sale;
  // load that sale and auto-open its detail dialog, then drop the param so it doesn't reopen
  // on refresh/back-navigation.
  useEffect(() => {
    const justSold = searchParams.get("justSold");
    if (!justSold) return;
    void (async () => {
      const sale = await salesRepo.get(justSold);
      if (sale) {
        setViewing(sale);
      } else {
        toast.error("Could not find that invoice");
      }
      const next = new URLSearchParams(searchParams);
      next.delete("justSold");
      setSearchParams(next, { replace: true });
    })();
  }, [searchParams]);

  const columns = useMemo(
    () =>
      buildInvoiceColumns({
        onView: (r) => setViewing(r),
      }),
    [],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Invoices</h1>
        <Button variant="outline" onClick={invalidate}>
          Refresh
        </Button>
      </div>
      <InvoiceFiltersBar
        search={filter}
        onSearch={setFilter}
        filters={filters}
        onFilters={setFilters}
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
      <InvoiceDetailDialog
        open={!!viewing}
        onClose={() => setViewing(null)}
        sale={viewing}
        onPrintA4={(s) => downloadInvoicePdf(s, business, invoicing.template)}
        onPrintReceipt={() => toast.info("Receipt printing coming in Task 19")}
      />
    </div>
  );
}
