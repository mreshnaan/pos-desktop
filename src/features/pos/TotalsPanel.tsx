import type { SaleTotals } from "@/domain/sale";
import type { Discount } from "@/domain/money";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { MoneyText } from "@/ui/money";

export function TotalsPanel({
  totals,
  invoiceDiscount,
  onInvoiceDiscount,
  taxRatePct,
}: {
  totals: SaleTotals;
  invoiceDiscount: Discount | null;
  onInvoiceDiscount: (d: Discount | null) => void;
  taxRatePct: number | null;
}) {
  return (
    <div className="space-y-1 text-sm">
      <Row label="Subtotal">
        <MoneyText cents={totals.subtotalCents} />
      </Row>
      <div className="flex items-center justify-between">
        <Label htmlFor="invoiceDiscount" className="text-sm">
          Invoice discount %
        </Label>
        <Input
          id="invoiceDiscount"
          className="w-20"
          type="number"
          min="0"
          max="100"
          value={invoiceDiscount?.kind === "percent" ? invoiceDiscount.value : ""}
          onChange={(e) => {
            const v = Number(e.target.value);
            onInvoiceDiscount(v > 0 ? { kind: "percent", value: v } : null);
          }}
        />
      </div>
      <Row label="Discounts">
        −<MoneyText cents={totals.discountTotalCents} />
      </Row>
      {taxRatePct ? (
        <Row label={`Tax ${taxRatePct}%`}>
          <MoneyText cents={totals.taxCents} />
        </Row>
      ) : null}
      <div className="flex justify-between border-t pt-2 text-lg font-bold">
        <span>Total</span>
        <MoneyText cents={totals.grandTotalCents} />
      </div>
    </div>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex justify-between">
      <span className="text-muted-foreground">{label}</span>
      <span>{children}</span>
    </div>
  );
}
