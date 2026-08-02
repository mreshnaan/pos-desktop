import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { customersRepo, type CustomerFilters } from "@/data/repositories/customers";
import { SEARCH_RESULT_LIMIT } from "@/data/repositories/constants";
import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { useDebounced } from "@/ui/useDebounced";
import { useInfiniteList } from "@/data/useInfiniteList";
import { buildCustomerColumns } from "./customerColumns";
import { CustomerFormDialog } from "./CustomerFormDialog";
import { CustomerDetailDialog } from "./CustomerDetailDialog";
import { ReceivePaymentDialog } from "./ReceivePaymentDialog";
import { CustomerFiltersBar } from "./CustomerFiltersBar";

export default function CustomersPage() {
  const qc = useQueryClient();
  const [filter, setFilter] = useState("");
  const search = useDebounced(filter.trim());
  const [editing, setEditing] = useState<WithId<CustomerDoc> | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [viewing, setViewing] = useState<WithId<CustomerDoc> | null>(null);
  const [paying, setPaying] = useState<WithId<CustomerDoc> | null>(null);

  const [filters, setFilters] = useState<CustomerFilters>({});
  // Paginated browse (infinite scroll) when not searching — filters run server-side,
  // and being part of the queryKey they reset pagination when changed:
  const paged = useInfiniteList(["customers", filters], (after) =>
    customersRepo.listPage(filters, after),
  );
  // …server-side prefix search when the box has text (limited, debounced — never full loads)
  const searched = useQuery({
    queryKey: ["customers", "search", search],
    queryFn: () => customersRepo.searchByName(search, SEARCH_RESULT_LIMIT),
    enabled: search.length > 0,
  });

  const rows = search ? (searched.data ?? []) : paged.rows;
  const invalidate = () => {
    void qc.invalidateQueries({ queryKey: ["customers"] });
    // StatementTab.tsx keys its ledger query as ["ledger", customerId] --
    // react-query's partial key matching means invalidating the unqualified
    // ["ledger"] prefix covers every customer's statement regardless of
    // which one changed, so a payment recorded here doesn't leave an
    // already-open Statement tab showing a stale balance/history.
    void qc.invalidateQueries({ queryKey: ["ledger"] });
  };

  const columns = useMemo(
    () =>
      buildCustomerColumns({
        onView: (r) => setViewing(r),
        onEdit: (r) => {
          setEditing(r);
          setFormOpen(true);
        },
        onReceivePayment: (r) => setPaying(r),
      }),
    [],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Customers</h1>
        <Button
          onClick={() => {
            setEditing(null);
            setFormOpen(true);
          }}
        >
          New customer
        </Button>
      </div>
      <CustomerFiltersBar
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
      <CustomerFormDialog
        open={formOpen}
        onClose={() => {
          setFormOpen(false);
          invalidate();
        }}
        editing={editing}
      />
      <CustomerDetailDialog
        open={!!viewing}
        onClose={() => {
          setViewing(null);
          invalidate();
        }}
        customer={viewing}
      />
      <ReceivePaymentDialog
        open={!!paying}
        onClose={() => {
          setPaying(null);
          invalidate();
        }}
        customer={paying}
      />
    </div>
  );
}
