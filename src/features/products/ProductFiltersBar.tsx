import { useMemo } from "react";
import { orderCategoriesForDisplay } from "@/data/repositories/categories";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import type { ProductFilters } from "@/data/repositories/products";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const ALL = "__all__";

export function ProductFiltersBar({
  search,
  onSearch,
  filters,
  onFilters,
  categories,
}: {
  search: string;
  onSearch: (v: string) => void;
  filters: ProductFilters;
  onFilters: (f: ProductFilters) => void;
  categories: WithId<CategoryDoc>[];
}) {
  const orderedCategories = useMemo(() => orderCategoriesForDisplay(categories), [categories]);

  return (
    <div className="flex flex-wrap items-center gap-2">
      <Input
        className="max-w-xs"
        placeholder="Search name…"
        value={search}
        onChange={(e) => onSearch(e.target.value)}
      />
      <Select
        value={filters.categoryId ?? ALL}
        onValueChange={(v) => onFilters({ ...filters, categoryId: v === ALL ? undefined : v })}
      >
        <SelectTrigger className="w-44">
          <SelectValue placeholder="All categories" />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={ALL}>All categories</SelectItem>
          {orderedCategories.map((c) => (
            <SelectItem key={c.id} value={c.id}>
              {c.parentId ? `— ${c.name}` : c.name}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <div className="flex items-center gap-1">
        <span className="text-sm text-muted-foreground">Stock ≤</span>
        <Input
          className="w-20"
          type="number"
          min="0"
          value={filters.maxStock ?? ""}
          onChange={(e) =>
            onFilters({
              ...filters,
              maxStock: e.target.value === "" ? undefined : Number(e.target.value),
            })
          }
        />
      </div>
      {(filters.categoryId || filters.maxStock !== undefined || search) && (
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
