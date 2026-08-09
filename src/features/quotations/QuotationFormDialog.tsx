import { useEffect, useState } from "react";
import { toast } from "sonner";
import { quotationsRepo } from "@/data/repositories/quotations";
import { customersRepo } from "@/data/repositories/customers";
import { settingsRepo } from "@/data/repositories/settings";
import { useAuth } from "@/auth/AuthProvider";
import { DEFAULT_INVOICING, type CustomerDoc, type InvoicingSettings } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { computeTotals } from "@/domain/sale";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { MoneyText } from "@/ui/money";
import { QuotationLinesEditor, type QuotationEditorLine } from "./QuotationLinesEditor";

function defaultExpiry(validityDays: number): string {
  const d = new Date();
  d.setDate(d.getDate() + validityDays);
  return d.toISOString().slice(0, 10);
}

export function QuotationFormDialog({
  open,
  onClose,
  onSaved,
}: {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { uid } = useAuth();
  const [invoicing, setInvoicing] = useState<InvoicingSettings>(DEFAULT_INVOICING);
  const [customer, setCustomer] = useState<WithId<CustomerDoc> | null>(null);
  const [lines, setLines] = useState<QuotationEditorLine[]>([]);
  const [expiresAt, setExpiresAt] = useState("");

  useEffect(() => settingsRepo.watchInvoicing(setInvoicing), []);

  // Mirrors PurchaseFormDialog.tsx's own reset-on-open effect -- this dialog
  // stays mounted for the whole Quotations session, so an abandoned draft
  // would otherwise bleed into the next "New quotation" open.
  useEffect(() => {
    if (open) {
      setCustomer(null);
      setLines([]);
      setExpiresAt(defaultExpiry(invoicing.quoteValidityDays));
    }
  }, [open, invoicing.quoteValidityDays]);

  const type = customer?.type ?? "retail";

  // Re-price lines still at a standard tier price when the customer (and so
  // the tier) changes -- an overridden price is left alone.
  useEffect(() => {
    setLines((prev) =>
      prev.map((l) => {
        if (!l.product) return l;
        const isStandard = l.unitPriceCents === l.product.retailPriceCents || l.unitPriceCents === l.product.wholesalePriceCents;
        if (!isStandard) return l;
        return { ...l, unitPriceCents: type === "wholesale" ? l.product.wholesalePriceCents : l.product.retailPriceCents };
      }),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [type]);

  const taxRatePct = invoicing.taxEnabled ? invoicing.taxRatePct : null;
  // computeTotals throws on qty <= 0 -- a just-added line starts at 0.
  const totals = computeTotals({
    lines: lines.filter((l) => l.qty > 0).map((l) => ({ ...l, unitCostCents: 0 })),
    taxRatePct,
  });
  const valid = lines.length > 0 && lines.every((l) => l.productId && l.qty > 0) && !!expiresAt;

  async function save() {
    try {
      await quotationsRepo.create({
        lines: lines.map(({ product: _p, ...line }) => line),
        type,
        customer,
        taxRatePct,
        expiresAt: new Date(expiresAt).toISOString(),
        createdBy: uid!,
        prefix: invoicing.quotePrefix,
      });
      toast.success("Quotation saved");
      onSaved();
      onClose();
    } catch (e) {
      toast.error(String(e));
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>New quotation</DialogTitle>
        </DialogHeader>
        <div className="space-y-3">
          <div>
            <Label>Customer (optional)</Label>
            <SearchCombobox<WithId<CustomerDoc>>
              value={customer}
              onSelect={setCustomer}
              allowClear
              search={(prefix) => customersRepo.searchByName(prefix)}
              getLabel={(c) => `${c.name} (${c.type})`}
              placeholder="Search customer…"
            />
          </div>
          <QuotationLinesEditor lines={lines} onChange={setLines} type={type} />
          <div>
            <Label htmlFor="quoteExpiresAt">Valid until</Label>
            <Input id="quoteExpiresAt" type="date" value={expiresAt} onChange={(e) => setExpiresAt(e.target.value)} />
          </div>
          <div className="flex items-center justify-between border-t pt-3">
            <span className="font-semibold">
              Total: <MoneyText cents={totals.grandTotalCents} />
            </span>
            <Button disabled={!valid} onClick={() => void save()}>
              Save quotation
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
