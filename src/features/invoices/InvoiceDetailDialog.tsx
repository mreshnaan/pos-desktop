import type { SaleDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { MoneyText } from "@/ui/money";

export function InvoiceDetailDialog({
  open,
  onClose,
  sale,
  onPrintA4,
  onPrintReceipt,
}: {
  open: boolean;
  onClose: () => void;
  sale: WithId<SaleDoc> | null;
  onPrintA4: (s: WithId<SaleDoc>) => void;
  onPrintReceipt: (s: WithId<SaleDoc>) => void;
}) {
  if (!sale) return null;
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{sale.invoiceNo}</DialogTitle>
        </DialogHeader>
        <div className="text-sm text-muted-foreground">
          {sale.date.slice(0, 10)} · {sale.customerName ?? "Walk-in"} · {sale.status.toUpperCase()}
        </div>
        <table className="w-full text-sm">
          <tbody>
            {sale.lines.map((l, i) => (
              <tr key={i} className="border-b">
                <td className="py-1">
                  {l.name} × {l.qty}
                </td>
                <td className="text-right">
                  <MoneyText cents={Math.round(l.qty * l.unitPriceCents)} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="space-y-0.5 text-sm">
          <p className="flex justify-between">
            <span>Discounts</span>
            <MoneyText cents={sale.discountTotalCents} />
          </p>
          {sale.taxCents > 0 && (
            <p className="flex justify-between">
              <span>Tax</span>
              <MoneyText cents={sale.taxCents} />
            </p>
          )}
          <p className="flex justify-between text-base font-bold">
            <span>Total</span>
            <MoneyText cents={sale.grandTotalCents} />
          </p>
          <p className="flex justify-between">
            <span>Paid</span>
            <MoneyText cents={sale.paidCents} />
          </p>
          {sale.balanceCents > 0 && (
            <p className="flex justify-between text-red-600">
              <span>Due</span>
              <MoneyText cents={sale.balanceCents} />
            </p>
          )}
        </div>
        <div className="flex gap-2">
          <Button onClick={() => onPrintA4(sale)}>A4 Invoice (PDF)</Button>
          <Button variant="outline" onClick={() => onPrintReceipt(sale)}>
            Thermal receipt
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
