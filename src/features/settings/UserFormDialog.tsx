import { useEffect } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { toast } from "sonner";
import { usersRepo } from "@/data/repositories/users";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PinInput } from "@/components/ui/pin-input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

// Dialog-only input shape — username/PIN are account-creation fields, not part of userSchema
// (the persisted user doc itself only ever stores name/role/active), so this gets its own
// one-off local schema (same pattern as StockAdjustDialog/ReceivePaymentDialog).
const newUserSchema = z.object({
  username: z.string().min(1, "Required"),
  pin: z.string().regex(/^\d{4}$/, "PIN must be 4 digits"),
  name: z.string().min(1, "Required"),
  role: z.enum(["admin", "cashier"]),
});
type NewUserForm = z.infer<typeof newUserSchema>;

const EMPTY: NewUserForm = { username: "", pin: "", name: "", role: "cashier" };

export function UserFormDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const form = useForm<NewUserForm>({
    resolver: zodResolver(newUserSchema),
    defaultValues: EMPTY,
  });
  const err = form.formState.errors;

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across separate "new user" openings (a constant `values` never
  // triggers React Hook Form's deep-equality resync), so without an explicit
  // reset here a previously-typed (but not submitted) username/PIN/name
  // stays in the fields indefinitely and could be silently resubmitted.
  useEffect(() => {
    if (open) {
      form.reset(EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open]);

  async function onSubmit(data: NewUserForm) {
    try {
      await usersRepo.createWithAuth(data.username, data.pin, {
        name: data.name,
        role: data.role,
        active: true,
      });
      toast.success("User created");
      form.reset(EMPTY);
      onClose();
    } catch {
      toast.error("Failed to create user");
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New user</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="newUserName">Name</Label>
            <Input id="newUserName" {...form.register("name")} />
            {err.name && <p className="text-sm text-red-600">{err.name.message}</p>}
          </div>
          <div>
            <Label htmlFor="newUserUsername">Username</Label>
            <Input id="newUserUsername" {...form.register("username")} />
            {err.username && <p className="text-sm text-red-600">{err.username.message}</p>}
          </div>
          <div>
            <Label htmlFor="newUserPin">PIN</Label>
            <Controller
              name="pin"
              control={form.control}
              render={({ field }) => <PinInput id="newUserPin" value={field.value} onChange={field.onChange} />}
            />
            {err.pin && <p className="text-sm text-red-600">{err.pin.message}</p>}
          </div>
          <div>
            <Label>Role</Label>
            <Controller
              name="role"
              control={form.control}
              render={({ field }) => (
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="admin">Admin</SelectItem>
                    <SelectItem value="cashier">Cashier</SelectItem>
                  </SelectContent>
                </Select>
              )}
            />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Create user
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
