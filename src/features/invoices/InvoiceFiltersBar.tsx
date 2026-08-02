import { useEffect, useState } from "react";
import type { CustomerDoc, UserDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import type { SaleFilters } from "@/data/repositories/sales";
import { customersRepo } from "@/data/repositories/customers";
import { usersRepo } from "@/data/repositories/users";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { SearchCombobox } from "@/ui/SearchCombobox";

const ALL = "__all__";

export function InvoiceFiltersBar({
  search,
  onSearch,
  filters,
  onFilters,
}: {
  search: string;
  onSearch: (v: string) => void;
  filters: SaleFilters;
  onFilters: (f: SaleFilters) => void;
}) {
  // Role gate lives here (rather than an `isAdmin` prop from InvoicesPage) because it directly
  // controls whether usersRepo.watchAll fires: list_users has no server-side admin check (it
  // returns every user to any caller), so this `isAdmin` gate is the only thing preventing a
  // cashier session from firing that call — purely to avoid a pointless fetch, not a security
  // boundary. See the code-quality-refactor design doc's "Follow-up" section for the
  // known gap this reflects.
  const { isAdmin } = useAuth();
  const [customer, setCustomer] = useState<WithId<CustomerDoc> | null>(null);
  const [cashiers, setCashiers] = useState<WithId<UserDoc>[]>([]);

  // Keep the combobox's displayed label in sync when filters are cleared elsewhere
  // (e.g. the "Clear" button below resets filters.customerId without going through onSelect).
  useEffect(() => {
    if (!filters.customerId) setCustomer(null);
  }, [filters.customerId]);

  useEffect(() => {
    if (!isAdmin) return;
    return usersRepo.watchAll(setCashiers);
  }, [isAdmin]);

  const hasFilters =
    search ||
    filters.status ||
    filters.customerId ||
    filters.cashierUid ||
    filters.dateFrom ||
    filters.dateTo;

  return (
    <div className="flex flex-wrap items-end gap-2">
      <div>
        <Label htmlFor="invoiceSearch" className="text-sm text-gray-600">
          Invoice #
        </Label>
        <Input
          id="invoiceSearch"
          className="max-w-xs"
          placeholder="Search invoice #…"
          value={search}
          onChange={(e) => onSearch(e.target.value)}
        />
      </div>
      <div>
        <Label className="text-sm text-gray-600">Status</Label>
        <Select
          value={filters.status ?? ALL}
          onValueChange={(v) =>
            onFilters({
              ...filters,
              status: v === ALL ? undefined : (v as SaleFilters["status"]),
            })
          }
        >
          <SelectTrigger className="w-36">
            <SelectValue placeholder="All statuses" />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>All statuses</SelectItem>
            <SelectItem value="paid">Paid</SelectItem>
            <SelectItem value="partial">Partial</SelectItem>
            <SelectItem value="credit">Credit</SelectItem>
          </SelectContent>
        </Select>
      </div>
      <div>
        <Label htmlFor="dateFrom" className="text-sm text-gray-600">
          From
        </Label>
        <Input
          id="dateFrom"
          type="date"
          value={filters.dateFrom ?? ""}
          onChange={(e) => onFilters({ ...filters, dateFrom: e.target.value || undefined })}
        />
      </div>
      <div>
        <Label htmlFor="dateTo" className="text-sm text-gray-600">
          To
        </Label>
        <Input
          id="dateTo"
          type="date"
          value={filters.dateTo ?? ""}
          onChange={(e) => onFilters({ ...filters, dateTo: e.target.value || undefined })}
        />
      </div>
      <div className="w-56">
        <Label className="text-sm text-gray-600">Customer</Label>
        <SearchCombobox<WithId<CustomerDoc>>
          value={customer}
          onSelect={(c) => {
            setCustomer(c);
            onFilters({ ...filters, customerId: c?.id });
          }}
          allowClear
          search={(prefix) => customersRepo.searchByName(prefix)}
          getLabel={(c) => c.name}
          placeholder="All customers"
        />
      </div>
      {isAdmin && (
        <div>
          <Label className="text-sm text-gray-600">Cashier</Label>
          <Select
            value={filters.cashierUid ?? ALL}
            onValueChange={(v) =>
              onFilters({ ...filters, cashierUid: v === ALL ? undefined : v })
            }
          >
            <SelectTrigger className="w-40">
              <SelectValue placeholder="All cashiers" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>All cashiers</SelectItem>
              {cashiers.map((c) => (
                <SelectItem key={c.id} value={c.id}>
                  {c.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      )}
      {hasFilters && (
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            onSearch("");
            onFilters({});
          }}
        >
          Clear
        </Button>
      )}
    </div>
  );
}
