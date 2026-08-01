import { useEffect, useState } from "react";
import { toast } from "sonner";
import { purchasesRepo } from "@/data/repositories/purchases";
import { suppliersRepo } from "@/data/repositories/suppliers";
import { useAuth } from "@/auth/AuthProvider";
import type { SupplierDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { MoneyText } from "@/ui/money";
import { PurchaseLinesEditor, type EditorLine } from "./PurchaseLinesEditor";

export function PurchaseFormDialog({
  open,
  onClose,
  onSaved,
}: {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { uid } = useAuth();
  const [supplier, setSupplier] = useState<WithId<SupplierDoc> | null>(null);
  const [lines, setLines] = useState<EditorLine[]>([]);

  // This dialog stays mounted for the whole Purchases session (PurchasesPage.tsx
  // toggles `open` rather than remounting it), so without an explicit reset
  // here an abandoned draft (closed via Escape/overlay/[X] without saving)
  // stays showing indefinitely -- reopening "New purchase" later could
  // silently re-record stale supplier/line data as a new stock-in purchase.
  useEffect(() => {
    if (open) {
      setSupplier(null);
      setLines([]);
    }
  }, [open]);

  const total = lines.reduce((s, l) => s + (Math.round(l.qty * l.unitCostCents) || 0), 0);
  const valid =
    lines.length > 0 && lines.every((l) => l.productId && l.qty > 0 && l.unitCostCents >= 0);

  async function save() {
    try {
      await purchasesRepo.record({
        supplierId: supplier?.id,
        supplierName: supplier?.name,
        lines: lines.map(({ product: _p, ...line }) => line),
        by: uid!,
      });
      toast.success("Purchase recorded — stock updated");
      setLines([]);
      setSupplier(null);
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
          <DialogTitle>New purchase (stock-in)</DialogTitle>
        </DialogHeader>
        <div className="space-y-3">
          <div>
            <Label>Supplier (optional)</Label>
            <SearchCombobox<WithId<SupplierDoc>>
              value={supplier}
              onSelect={setSupplier}
              allowClear
              search={(prefix) => suppliersRepo.searchByName(prefix)}
              getLabel={(s) => s.name}
              placeholder="Search supplier…"
            />
          </div>
          <PurchaseLinesEditor lines={lines} onChange={setLines} />
          <div className="flex items-center justify-between border-t pt-3">
            <span className="font-semibold">
              Total: <MoneyText cents={total} />
            </span>
            <Button disabled={!valid} onClick={() => void save()}>
              Record purchase
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
