import { useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { salesRepo, type SaleFilters } from "@/data/repositories/sales";
import { useAuth } from "@/auth/AuthProvider";
import { usersRepo } from "@/data/repositories/users";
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
import { downloadInvoicePdf, printReceipt } from "@/invoicing/printService";
import { buildInvoiceColumns } from "./invoiceColumns";
import { InvoiceFiltersBar } from "./InvoiceFiltersBar";
import { InvoiceDetailDialog } from "./InvoiceDetailDialog";

export default function InvoicesPage() {
  const qc = useQueryClient();
  const { isAdmin, uid, user } = useAuth();
  const [searchParams, setSearchParams] = useSearchParams();
  const [filter, setFilter] = useState("");
  const search = useDebounced(filter.trim());
  const [filters, setFilters] = useState<SaleFilters>({});
  const [viewing, setViewing] = useState<WithId<SaleDoc> | null>(null);
  const [business, setBusiness] = useState<BusinessSettings>(DEFAULT_BUSINESS);
  const [invoicing, setInvoicing] = useState<InvoicingSettings>(DEFAULT_INVOICING);

  const [cashierNames, setCashierNames] = useState<Record<string, string>>({});

  useEffect(() => settingsRepo.watchBusiness(setBusiness), []);
  useEffect(() => settingsRepo.watchInvoicing(setInvoicing), []);

  useEffect(() => {
    if (!isAdmin) return;
    // list_users (behind usersRepo.watchAll) is require_admin-gated server-side --
    // a cashier session can only ever see their own sales here anyway (see
    // effectiveFilters above), so their own name from useAuth() below covers
    // that case without needing this admin-only lookup.
    return usersRepo.watchAll((users) => {
      setCashierNames(Object.fromEntries(users.map((u) => [u.id, u.name])));
    });
  }, [isAdmin]);

  function resolveCashierName(cashierUid: string): string | undefined {
    if (!isAdmin) return cashierUid === uid ? (user?.name ?? undefined) : undefined;
    return cashierNames[cashierUid];
  }

  // do_list_sales's cashier_id filter is now also enforced server-side (scope_cashier_filter in
  // auth.rs rejects a cashier session requesting anyone else's id), so this frontend-side scoping
  // is defense in depth, not the only boundary. Still force cashierUid to the caller's own uid for
  // non-admins regardless of what the (admin-only-visible) Cashier filter dropdown produces, so a
  // non-admin never even sends a mismatched request. See the server-side-auth-enforcement design doc.
  const effectiveFilters: SaleFilters = isAdmin ? filters : { ...filters, cashierUid: uid! };

  // Paginated browse (infinite scroll) when not searching — filters run server-side,
  // and being part of the queryKey they reset pagination when changed:
  const paged = useInfiniteList(["sales", effectiveFilters], (after) =>
    salesRepo.listPage(effectiveFilters, after),
  );
  // …server-side invoice-number prefix search when the box has text (debounced — never full loads)
  const searched = useQuery({
    queryKey: ["sales", "search", search, effectiveFilters.cashierUid],
    queryFn: () => salesRepo.searchByInvoiceNo(search, 10, isAdmin ? undefined : uid!),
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
        onPrintA4={(s) => void downloadInvoicePdf(s, business, invoicing, resolveCashierName(s.cashierUid))}
        onPrintReceipt={(s) => void printReceipt(s, business, invoicing)}
      />
    </div>
  );
}
