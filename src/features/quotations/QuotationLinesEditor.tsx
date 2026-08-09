import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { productsRepo } from "@/data/repositories/products";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { MoneyInput, MoneyText } from "@/ui/money";

export interface QuotationEditorLine {
  product: WithId<ProductDoc> | null;
  productId: string;
  name: string;
  qty: number;
  unitPriceCents: number;
}

export function QuotationLinesEditor({
  lines,
  onChange,
  type,
}: {
  lines: QuotationEditorLine[];
  onChange: (lines: QuotationEditorLine[]) => void;
  type: "retail" | "wholesale";
}) {
  const set = (i: number, patch: Partial<QuotationEditorLine>) =>
    onChange(lines.map((l, j) => (j === i ? { ...l, ...patch } : l)));

  return (
    <div className="space-y-2">
      {lines.map((l, i) => (
        <div key={i} className="grid grid-cols-[1fr_90px_130px_100px_36px] items-center gap-2">
          <SearchCombobox<WithId<ProductDoc>>
            value={l.product}
            onSelect={(p) =>
              p &&
              set(i, {
                product: p,
                productId: p.id,
                name: p.name,
                unitPriceCents: type === "wholesale" ? p.wholesalePriceCents : p.retailPriceCents,
              })
            }
            search={(prefix) => productsRepo.searchByName(prefix)}
            getLabel={(p) => p.name}
            placeholder="Search product…"
          />
          <Input
            type="number"
            step="any"
            min="0"
            value={l.qty || ""}
            placeholder="Qty"
            onChange={(e) => set(i, { qty: Number(e.target.value) })}
          />
          <MoneyInput valueCents={l.unitPriceCents} onCents={(c) => set(i, { unitPriceCents: c })} />
          <div className="text-right text-sm">
            <MoneyText cents={Math.round(l.qty * l.unitPriceCents) || 0} />
          </div>
          <Button type="button" variant="ghost" size="sm" onClick={() => onChange(lines.filter((_, j) => j !== i))}>
            ✕
          </Button>
        </div>
      ))}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() => onChange([...lines, { product: null, productId: "", name: "", qty: 0, unitPriceCents: 0 }])}
      >
        + Add line
      </Button>
    </div>
  );
}
