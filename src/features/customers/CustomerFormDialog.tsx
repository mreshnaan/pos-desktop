import { useEffect } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { customerSchema, type CustomerDoc } from "@/data/schemas";
import { customersRepo } from "@/data/repositories/customers";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const EMPTY: Omit<CustomerDoc, "nameLower"> = {
  name: "",
  phone: "",
  type: "retail",
  balanceCents: 0,
  active: true,
};

export function CustomerFormDialog({
  open,
  onClose,
  editing,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<CustomerDoc> | null;
}) {
  const form = useForm<Omit<CustomerDoc, "nameLower">>({
    resolver: zodResolver(customerSchema.omit({ nameLower: true })),
    defaultValues: EMPTY,
  });
  const err = form.formState.errors;

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across different customers (CustomersPage.tsx renders it once
  // and toggles `open`/`editing`), so without an explicit reset here a
  // previously-typed (or previously-discarded) customer's fields stay
  // showing indefinitely and could be silently resubmitted as a duplicate,
  // or a stale edit could overwrite a later refetch of the same customer.
  useEffect(() => {
    if (open) {
      form.reset(editing ?? EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, editing?.id]);

  async function onSubmit(data: Omit<CustomerDoc, "nameLower">) {
    try {
      await customersRepo.save(editing?.id ?? null, data as CustomerDoc);
      toast.success("Customer saved");
      onClose();
    } catch {
      toast.error("Failed to save customer");
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{editing ? "Edit customer" : "New customer"}</DialogTitle>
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
            <Label>Type</Label>
            <Controller
              name="type"
              control={form.control}
              render={({ field }) => (
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="retail">Retail</SelectItem>
                    <SelectItem value="wholesale">Wholesale</SelectItem>
                  </SelectContent>
                </Select>
              )}
            />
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
