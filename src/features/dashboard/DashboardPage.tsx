import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { summariesRepo, EMPTY_PERIOD_SUMMARY } from "@/data/repositories/summaries";
import { customersRepo } from "@/data/repositories/customers";
import { productsRepo } from "@/data/repositories/products";
import { salesRepo } from "@/data/repositories/sales";
import { dateKey } from "@/domain/invoiceNumber";
import { useAuth } from "@/auth/AuthProvider";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { MoneyText } from "@/ui/money";
import { StatCard } from "./StatCard";
import { LowStockList } from "./LowStockList";

// <input type="date">-free local-day boundaries, converted to the same UTC ISO format
// salesRepo stamps on `date` (nowIso()) — mirrors ReportsPage's local-day handling.
function todayBoundsIso(): { fromIso: string; toIso: string } {
  const now = new Date();
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0, 0, 0);
  const end = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 23, 59, 59, 999);
  return { fromIso: start.toISOString(), toIso: end.toISOString() };
}

export default function DashboardPage() {
  const { isAdmin, uid, loading } = useAuth();
  const todayKey = useMemo(() => dateKey(new Date()), []);
  const { fromIso: todayStartIso, toIso: todayEndIso } = useMemo(() => todayBoundsIso(), []);

  // Admin: today's stats come from the DB-side aggregate over the
  // precomputed summaries tables (see get_summary_range in
  // src-tauri/src/commands/reports.rs) -- cost/profit are only meaningful
  // for the admin view, so this query only runs when isAdmin is true.
  const adminTodayQuery = useQuery({
    queryKey: ["dashboard", "today"],
    queryFn: () => summariesRepo.getSummaryRange(todayKey, todayKey),
    enabled: !loading && isAdmin,
  });
  const merged = adminTodayQuery.data ?? EMPTY_PERIOD_SUMMARY;

  // Cashier: summaries are admin-only (profit inside), so cashiers read their own sales for today
  // instead. This MUST stay scoped with cashierUid — an unscoped salesRepo.listRange() query has
  // no cashierUid filter, and Firestore rejects the whole query outright (not just the
  // unauthorized rows) for a cashier session under `allow read: if isAdmin() ||
  // (isActive() && resource.data.cashierUid == request.auth.uid)`. getMySalesTotal's
  // cashierUid+date filters keep this rule-safe, and it's a single DB-side aggregate read
  // (COUNT + SUM) — unlike a capped page + client-side reduce, it never undercounts a cashier
  // with more than one page of sales in a day.
  const mySalesQuery = useQuery({
    queryKey: ["dashboard", "my-sales", uid],
    queryFn: () => salesRepo.getMySalesTotal(uid!, todayStartIso, todayEndIso),
    enabled: !loading && !isAdmin && !!uid,
  });
  const mySalesCount = mySalesQuery.data?.count ?? 0;
  const mySalesRevenueCents = mySalesQuery.data?.revenueCents ?? 0;

  // Single DB-side aggregate read (SUM over balanceCents), same pattern as
  // productsRepo.getTotalStockValue() — no client-side summing over a bounded row list.
  const duesQuery = useQuery({
    queryKey: ["dashboard", "dues-total"],
    queryFn: () => customersRepo.getTotalDues(),
  });

  const lowStockQuery = useQuery({
    queryKey: ["dashboard", "lowstock"],
    queryFn: () => productsRepo.listPage({ maxStock: 10 }, undefined, 20),
  });

  return (
    <div className="space-y-4">
      <h1 className="text-xl font-bold">Dashboard</h1>

      <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
        {isAdmin ? (
          <>
            <StatCard title="Sales today" value={merged.salesCount} />
            <StatCard title="Revenue today" value={<MoneyText cents={merged.revenueCents} />} />
            <StatCard title="Profit today" value={<MoneyText cents={merged.profitCents} />} />
          </>
        ) : (
          <>
            <StatCard title="My sales today" value={mySalesCount} />
            <StatCard title="My revenue today" value={<MoneyText cents={mySalesRevenueCents} />} />
          </>
        )}
        <StatCard title="Total dues" value={<MoneyText cents={duesQuery.data ?? 0} />} />
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Low stock</CardTitle>
        </CardHeader>
        <CardContent>
          <LowStockList products={lowStockQuery.data?.rows ?? []} />
        </CardContent>
      </Card>
    </div>
  );
}
