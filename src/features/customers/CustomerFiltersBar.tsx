import type { CustomerFilters } from "@/data/repositories/customers";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const ALL = "__all__";

export function CustomerFiltersBar({
  search,
  onSearch,
  filters,
  onFilters,
}: {
  search: string;
  onSearch: (v: string) => void;
  filters: CustomerFilters;
  onFilters: (f: CustomerFilters) => void;
}) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Input
        className="max-w-xs"
        placeholder="Search name…"
        value={search}
        onChange={(e) => onSearch(e.target.value)}
      />
      <Select
        value={filters.type ?? ALL}
        onValueChange={(v) =>
          onFilters({ ...filters, type: v === ALL ? undefined : (v as "retail" | "wholesale") })
        }
      >
        <SelectTrigger className="w-44">
          <SelectValue placeholder="All types" />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={ALL}>All types</SelectItem>
          <SelectItem value="retail">Retail</SelectItem>
          <SelectItem value="wholesale">Wholesale</SelectItem>
        </SelectContent>
      </Select>
      <div className="flex items-center gap-2">
        <Label htmlFor="duesOnly" className="text-sm text-muted-foreground">
          Has dues
        </Label>
        <Switch
          id="duesOnly"
          checked={filters.duesOnly ?? false}
          onCheckedChange={(checked) =>
            onFilters({ ...filters, duesOnly: checked ? true : undefined })
          }
        />
      </div>
      {(filters.type || filters.duesOnly || search) && (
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
