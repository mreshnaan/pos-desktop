import { useEffect } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { supplierSchema, type SupplierDoc } from "@/data/schemas";
import { suppliersRepo } from "@/data/repositories/suppliers";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

const EMPTY: Omit<SupplierDoc, "nameLower"> = {
  name: "",
  phone: "",
  address: "",
  active: true,
};

export function SupplierFormDialog({
  open,
  onClose,
  editing,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<SupplierDoc> | null;
}) {
  const form = useForm<Omit<SupplierDoc, "nameLower">>({
    resolver: zodResolver(supplierSchema.omit({ nameLower: true })),
    defaultValues: EMPTY,
  });
  const err = form.formState.errors;

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across different "new supplier" / "edit X" openings, so without
  // an explicit reset here a previously-typed (or previously-discarded)
  // supplier's fields stay showing indefinitely and could be silently
  // resubmitted as a duplicate, or a stale edit could overwrite a later
  // refetch of the same supplier.
  useEffect(() => {
    if (open) {
      form.reset(editing ?? EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, editing?.id]);

  async function onSubmit(data: Omit<SupplierDoc, "nameLower">) {
    try {
      await suppliersRepo.save(editing?.id ?? null, data as SupplierDoc);
      toast.success("Supplier saved");
      onClose();
    } catch {
      toast.error("Failed to save supplier");
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{editing ? "Edit supplier" : "New supplier"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="name">Name</Label>
            <Input id="name" {...form.register("name")} />
            {err.name && <p className="text-sm text-red-600">{err.name.message}</p>}
          </div>
          <div>
            <Label htmlFor="phone">Phone</Label>
            <Input id="phone" {...form.register("phone")} />
            {err.phone && <p className="text-sm text-red-600">{err.phone.message}</p>}
          </div>
          <div>
            <Label htmlFor="address">Address</Label>
            <Input id="address" {...form.register("address")} />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Save
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
