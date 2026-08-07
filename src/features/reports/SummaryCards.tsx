import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { MoneyText } from "@/ui/money";

export function SummaryCards({
  salesCount,
  revenueCents,
  profitCents,
  discountCents,
}: {
  salesCount: number;
  revenueCents: number;
  profitCents: number;
  discountCents: number;
}) {
  return (
    <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-sm font-medium text-muted-foreground">Sales</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-2xl font-bold tabular-nums">{salesCount}</p>
        </CardContent>
      </Card>
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-sm font-medium text-muted-foreground">Revenue</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-2xl font-bold">
            <MoneyText cents={revenueCents} />
          </p>
        </CardContent>
      </Card>
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-sm font-medium text-muted-foreground">Profit</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-2xl font-bold">
            <MoneyText cents={profitCents} />
          </p>
        </CardContent>
      </Card>
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-sm font-medium text-muted-foreground">Discounts</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-2xl font-bold">
            <MoneyText cents={discountCents} />
          </p>
        </CardContent>
      </Card>
    </div>
  );
}
