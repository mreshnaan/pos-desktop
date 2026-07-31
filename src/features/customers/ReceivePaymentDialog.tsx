import { useEffect } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { toast } from "sonner";
import { paymentsRepo } from "@/data/repositories/payments";
import { useAuth } from "@/auth/AuthProvider";
import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { MoneyInput, MoneyText } from "@/ui/money";

const schema = z.object({
  amountCents: z.number().int().positive("Amount required"),
  method: z.enum(["cash", "card"]),
});
type Form = z.infer<typeof schema>;

export function ReceivePaymentDialog({
  open,
  onClose,
  customer,
}: {
  open: boolean;
  onClose: () => void;
  customer: WithId<CustomerDoc> | null;
}) {
  const { uid } = useAuth();
  const form = useForm<Form>({
    resolver: zodResolver(schema),
    defaultValues: { amountCents: 0, method: "cash" },
  });

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across different customers (CustomersPage.tsx renders it once
  // and toggles `open`/`customer`), so without an explicit reset here a
  // stale amount from a previous customer's payment stays in the field and
  // can be silently resubmitted against the next customer opened.
  useEffect(() => {
    if (open) {
      form.reset({ amountCents: 0, method: "cash" });
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, customer?.id]);

  if (!customer) return null;

  async function onSubmit(data: Form) {
    try {
      await paymentsRepo.receive({
        customerId: customer!.id,
        amountCents: data.amountCents,
        method: data.method,
        by: uid!,
      });
      toast.success("Payment recorded");
      onClose();
    } catch {
      toast.error("Failed to record payment");
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Receive payment — {customer.name} (due: <MoneyText cents={customer.balanceCents} />)
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label>Amount</Label>
            <Controller
              name="amountCents"
              control={form.control}
              render={({ field }) => (
                <MoneyInput valueCents={field.value} onCents={field.onChange} />
              )}
            />
            {form.formState.errors.amountCents && (
              <p className="text-sm text-red-600">{form.formState.errors.amountCents.message}</p>
            )}
          </div>
          <div>
            <Label>Method</Label>
            <Controller
              name="method"
              control={form.control}
              render={({ field }) => (
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="cash">Cash</SelectItem>
                    <SelectItem value="card">Card</SelectItem>
                  </SelectContent>
                </Select>
              )}
            />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Record payment
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
