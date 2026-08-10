import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { productsRepo } from "@/data/repositories/products";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Input } from "@/components/ui/input";
import { MoneyText } from "@/ui/money";
import { StockBadge } from "@/ui/StockBadge";
import { useDebounced } from "@/ui/useDebounced";

export function ProductSearch({ onPick }: { onPick: (p: WithId<ProductDoc>) => void }) {
  const [q, setQ] = useState("");
  const debounced = useDebounced(q.trim());
  const inputRef = useRef<HTMLInputElement>(null);

  const { data: matches = [] } = useQuery({
    queryKey: ["pos-search", debounced],
    queryFn: () => productsRepo.searchByName(debounced, 8),
    enabled: debounced.length > 0 && !/^\d{4,}$/.test(debounced), // long digit strings are barcodes
  });

  function pick(p: WithId<ProductDoc>) {
    onPick(p);
    setQ("");
    inputRef.current?.focus();
  }

  async function onEnter() {
    const code = q.trim();
    if (!code) return;
    const bySku = await productsRepo.getBySku(code); // 1 read, cache-first
    if (bySku) pick(bySku);
    else if (matches.length === 1) pick(matches[0]);
  }

  return (
    <div className="relative">
      <Input
        ref={inputRef}
        autoFocus
        placeholder="Scan barcode or type product name… (F2)"
        value={q}
        onChange={(e) => setQ(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void onEnter();
          }
        }}
      />
      {matches.length > 0 && (
        <ul className="absolute z-10 mt-1 w-full rounded border bg-card shadow">
          {matches.map((p) => (
            <li key={p.id}>
              <button
                type="button"
                disabled={p.stockQty <= 0}
                className="flex w-full justify-between px-3 py-2 text-sm hover:bg-accent disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent"
                onClick={() => pick(p)}
              >
                <span className="flex items-center gap-2">
                  <span>{p.name}</span>
                  <span className="text-xs text-muted-foreground">({p.stockQty} in stock)</span>
                  <StockBadge stockQty={p.stockQty} lowStockThreshold={p.lowStockThreshold} />
                </span>
                <MoneyText cents={p.retailPriceCents} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
