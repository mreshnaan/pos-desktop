import { useEffect, useState } from "react";
import type { SupplierDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import type { PurchaseFilters } from "@/data/repositories/purchases";
import { suppliersRepo } from "@/data/repositories/suppliers";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SearchCombobox } from "@/ui/SearchCombobox";

export function PurchaseFiltersBar({
  filters,
  onFilters,
}: {
  filters: PurchaseFilters;
  onFilters: (f: PurchaseFilters) => void;
}) {
  const [supplier, setSupplier] = useState<WithId<SupplierDoc> | null>(null);
  // Keep the combobox's displayed label in sync when filters are cleared elsewhere
  // (e.g. the "Clear" button below resets filters.supplierId without going through onSelect).
  useEffect(() => {
    if (!filters.supplierId) setSupplier(null);
  }, [filters.supplierId]);

  return (
    <div className="flex flex-wrap items-end gap-2">
      <div>
        <Label htmlFor="dateFrom" className="text-sm text-muted-foreground">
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
        <Label htmlFor="dateTo" className="text-sm text-muted-foreground">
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
        <Label className="text-sm text-muted-foreground">Supplier</Label>
        <SearchCombobox<WithId<SupplierDoc>>
          value={supplier}
          onSelect={(s) => {
            setSupplier(s);
            onFilters({ ...filters, supplierId: s?.id });
          }}
          allowClear
          search={(prefix) => suppliersRepo.searchByName(prefix)}
          getLabel={(s) => s.name}
          placeholder="All suppliers"
        />
      </div>
      {(filters.supplierId || filters.dateFrom || filters.dateTo) && (
        <Button variant="ghost" size="sm" onClick={() => onFilters({})}>
          Clear
        </Button>
      )}
    </div>
  );
}
