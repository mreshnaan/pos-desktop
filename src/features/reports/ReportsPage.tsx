import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { summariesRepo, EMPTY_PERIOD_SUMMARY } from "@/data/repositories/summaries";
import { customersRepo } from "@/data/repositories/customers";
import { productsRepo } from "@/data/repositories/products";
import { usersRepo } from "@/data/repositories/users";
import type { UserDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { dateKey } from "@/domain/invoiceNumber";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { SummaryCards } from "./SummaryCards";
import { TopProductsTable } from "./TopProductsTable";
import { CashierBreakdownTable } from "./CashierBreakdownTable";
import { DuesTable } from "./DuesTable";
import { StockValuationTable } from "./StockValuationTable";

// <input type="date"> works in local "YYYY-MM-DD" strings; going through Date#toISOString would
// shift the date at negative UTC offsets, so convert by hand instead.
function toInputValue(date: Date): string {
  const yyyy = date.getFullYear();
  const mm = String(date.getMonth() + 1).padStart(2, "0");
  const dd = String(date.getDate()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd}`;
}

function fromInputValue(value: string): Date {
  const [y, m, d] = value.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export default function ReportsPage() {
  const today = useMemo(() => toInputValue(new Date()), []);
  const [from, setFrom] = useState(today);
  const [to, setTo] = useState(today);
  const [stockExpanded, setStockExpanded] = useState(false);
  const [cashiers, setCashiers] = useState<WithId<UserDoc>[]>([]);

  useEffect(() => usersRepo.watchAll(setCashiers), []);

  const fromKey = dateKey(fromInputValue(from));
  const toKey = dateKey(fromInputValue(to));

  // Reports read via a single DB-side aggregate query (get_summary_range) that sums and groups
  // across the whole date range in SQL — not a per-day read loop, never a scan of raw sales.
  //
  // refetchOnMount: "always" -- these figures are mutated from other parts of the app (a POS
  // sale changes sales/revenue and stock; a credit sale changes customer dues) that have no
  // reference to this page's query keys to invalidate them. Without forcing a refetch on every
  // mount, the global 60s staleTime (App.tsx's QueryClient) would silently serve a stale
  // snapshot for up to a minute after leaving and re-entering this page.
  const reportsQuery = useQuery({
    queryKey: ["reports", fromKey, toKey],
    queryFn: () => summariesRepo.getSummaryRange(fromKey, toKey),
    refetchOnMount: "always",
  });
  const merged = reportsQuery.data ?? EMPTY_PERIOD_SUMMARY;

  const duesQuery = useQuery({
    queryKey: ["dues"],
    queryFn: () => customersRepo.listWithDues(),
    refetchOnMount: "always",
  });

  // The grand total is now a single SQL aggregate read (SUM over stock_value_cents, a generated
  // column maintained by SQLite on every stock/cost write) — cheap enough to fetch unconditionally
  // on page load, unlike the old client-side reduce over every product. Runs eagerly, independent
  // of the expand toggle.
  const stockTotalQuery = useQuery({
    queryKey: ["stock-value-total"],
    queryFn: () => productsRepo.getTotalStockValue(),
    refetchOnMount: "always",
  });

  // productsRepo.iterateAll() walks the whole catalog page by page for the per-product breakdown
  // table — still only worth paying for once the admin actually opens this section (see
  // StockValuationTable's expand/collapse toggle).
  // staleTime: 0 (not just refetchOnMount) because this query is gated by
  // `enabled: stockExpanded` rather than always-on -- toggling that flag
  // re-enables the SAME query observer without remounting ReportsPage, so
  // refetchOnMount alone would never fire on a collapse/re-expand within one
  // page visit. staleTime: 0 makes every re-enable count as stale, forcing
  // a fresh fetch regardless (same pattern as BackupTab.tsx's pendingSyncQuery).
  const stockQuery = useQuery({
    queryKey: ["stock-valuation"],
    queryFn: () => productsRepo.iterateAll(),
    enabled: stockExpanded,
    staleTime: 0,
    refetchOnMount: "always",
  });

  const cashierRows = useMemo(
    () =>
      merged.byCashier
        .map((c) => ({
          ...c,
          name: cashiers.find((u) => u.id === c.cashierUid)?.name ?? c.cashierUid,
        }))
        .sort((a, b) => b.revenueCents - a.revenueCents),
    [merged.byCashier, cashiers],
  );

  return (
    <div className="space-y-4">
      <h1 className="text-xl font-bold">Reports</h1>

      <div className="flex flex-wrap items-end gap-2">
        <div>
          <Label htmlFor="reportFrom" className="text-sm text-muted-foreground">
            From
          </Label>
          <Input
            id="reportFrom"
            type="date"
            value={from}
            max={to}
            onChange={(e) => setFrom(e.target.value || today)}
          />
        </div>
        <div>
          <Label htmlFor="reportTo" className="text-sm text-muted-foreground">
            To
          </Label>
          <Input
            id="reportTo"
            type="date"
            value={to}
            min={from}
            onChange={(e) => setTo(e.target.value || today)}
          />
        </div>
      </div>

      {reportsQuery.isLoading ? (
        <p className="text-sm text-muted-foreground">Loading…</p>
      ) : (
        <>
          <SummaryCards
            salesCount={merged.salesCount}
            revenueCents={merged.revenueCents}
            profitCents={merged.profitCents}
            discountCents={merged.discountCents}
          />
          <Card>
            <CardHeader>
              <CardTitle>Top products</CardTitle>
            </CardHeader>
            <CardContent>
              <TopProductsTable products={merged.topProducts} />
            </CardContent>
          </Card>
          <Card>
            <CardHeader>
              <CardTitle>By cashier</CardTitle>
            </CardHeader>
            <CardContent>
              <CashierBreakdownTable rows={cashierRows} />
            </CardContent>
          </Card>
        </>
      )}

      <Card>
        <CardHeader>
          <CardTitle>Customer dues</CardTitle>
        </CardHeader>
        <CardContent>
          <DuesTable customers={duesQuery.data ?? []} />
        </CardContent>
      </Card>

      <StockValuationTable
        expanded={stockExpanded}
        onToggle={() => setStockExpanded((v) => !v)}
        loading={stockQuery.isLoading}
        products={stockQuery.data ?? []}
        totalValueCents={stockTotalQuery.data}
      />
    </div>
  );
}
