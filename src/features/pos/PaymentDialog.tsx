import { useEffect, useState } from "react";
import { changeDue } from "@/domain/sale";
import type { Cents } from "@/domain/money";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { MoneyInput, MoneyText } from "@/ui/money";

export type PaymentResult = { method: "cash" | "card" | "credit"; paidCents: Cents };

export function PaymentDialog({
  open,
  onClose,
  grandTotalCents,
  hasCustomer,
  onConfirm,
}: {
  open: boolean;
  onClose: () => void;
  grandTotalCents: Cents;
  hasCustomer: boolean;
  onConfirm: (r: PaymentResult) => void;
}) {
  const [method, setMethod] = useState<PaymentResult["method"]>("cash");
  const [tendered, setTendered] = useState<Cents>(0);

  // This dialog stays mounted for the whole POS session (PosPage.tsx toggles
  // `open` rather than remounting it), so without an explicit reset here a
  // previous sale's method/tendered amount stays showing indefinitely -- a
  // CREDIT selection could be silently reused for the next (cash) sale, or a
  // stale tendered amount could show a change-due figure for money never
  // actually handed over on this sale.
  useEffect(() => {
    if (open) {
      setMethod("cash");
      setTendered(0);
    }
  }, [open]);

  const change = changeDue(grandTotalCents, tendered);
  const paid = method === "credit" ? 0 : Math.min(tendered, grandTotalCents);
  const canConfirm = hasCustomer && (method === "credit" ? true : tendered > 0);

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Payment — <MoneyText cents={grandTotalCents} />
          </DialogTitle>
        </DialogHeader>
        <div className="flex gap-2">
          {(["cash", "card", "credit"] as const).map((m) => (
            <Button
              key={m}
              variant={method === m ? "default" : "outline"}
              onClick={() => setMethod(m)}
            >
              {m.toUpperCase()}
            </Button>
          ))}
        </div>
        {method !== "credit" && (
          <div className="space-y-2">
            <Label htmlFor="amount-tendered">Amount tendered</Label>
            <MoneyInput id="amount-tendered" valueCents={tendered} onCents={setTendered} />
            <p className="text-sm">
              Change:{" "}
              <b>
                <MoneyText cents={change} />
              </b>
            </p>
            <p className="text-xs text-muted-foreground">
              Tip: tendering less than the total records a partial (credit) balance against the
              customer.
            </p>
          </div>
        )}
        {!hasCustomer && (
          <p className="text-sm text-red-600">Select a customer to complete this sale.</p>
        )}
        <Button
          className="w-full"
          disabled={!canConfirm}
          onClick={() => onConfirm({ method, paidCents: method === "credit" ? 0 : paid })}
        >
          Complete sale (Enter)
        </Button>
      </DialogContent>
    </Dialog>
  );
}
