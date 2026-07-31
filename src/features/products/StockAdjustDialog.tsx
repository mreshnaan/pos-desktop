import { useEffect } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { toast } from "sonner";
import { productsRepo } from "@/data/repositories/products";
import { useAuth } from "@/auth/AuthProvider";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

const adjustSchema = z.object({
  qtyDelta: z.number().refine((v) => v !== 0, "Cannot be zero"),
  note: z.string().min(3, "Reason required"),
});
type AdjustForm = z.infer<typeof adjustSchema>;

export function StockAdjustDialog({
  open,
  onClose,
  product,
}: {
  open: boolean;
  onClose: () => void;
  product: WithId<ProductDoc> | null;
}) {
  const { uid } = useAuth();
  const form = useForm<AdjustForm>({
    resolver: zodResolver(adjustSchema),
    defaultValues: { qtyDelta: 0, note: "" },
  });

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across different products (ProductsPage.tsx renders it once and
  // toggles `open`/`product`), so without an explicit reset here a stale
  // qtyDelta/note from a previous product's adjustment stays in the fields
  // and can be silently resubmitted against the next product opened.
  useEffect(() => {
    if (open) {
      form.reset({ qtyDelta: 0, note: "" });
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, product?.id]);

  if (!product) return null;

  async function onSubmit(data: AdjustForm) {
    try {
      await productsRepo.adjustStock(product!.id, data.qtyDelta, data.note, uid!);
      toast.success("Stock adjusted");
      onClose();
    } catch {
      toast.error("Failed to adjust stock");
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Adjust stock — {product.name} (now {product.stockQty})
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="qtyDelta">Change (+/−)</Label>
            <Input
              id="qtyDelta"
              type="number"
              step="any"
              {...form.register("qtyDelta", { valueAsNumber: true })}
            />
            {form.formState.errors.qtyDelta && (
              <p className="text-sm text-red-600">{form.formState.errors.qtyDelta.message}</p>
            )}
          </div>
          <div>
            <Label htmlFor="note">Reason</Label>
            <Input id="note" {...form.register("note")} placeholder="damaged / stocktake…" />
            {form.formState.errors.note && (
              <p className="text-sm text-red-600">{form.formState.errors.note.message}</p>
            )}
          </div>
          <Button type="submit">Apply</Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
