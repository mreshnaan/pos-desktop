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
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

// Dialog-only input shape — email/password are account-creation fields, not part of userSchema
// (the Firestore user doc itself only ever stores name/role/active), so this gets its own
// one-off local schema (same pattern as StockAdjustDialog/ReceivePaymentDialog).
const newUserSchema = z.object({
  email: z.email(),
  password: z.string().min(6, "At least 6 characters"),
  name: z.string().min(1, "Required"),
  role: z.enum(["admin", "cashier"]),
});
type NewUserForm = z.infer<typeof newUserSchema>;

const EMPTY: NewUserForm = { email: "", password: "", name: "", role: "cashier" };

export function UserFormDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const form = useForm<NewUserForm>({
    resolver: zodResolver(newUserSchema),
    defaultValues: EMPTY,
  });
  const err = form.formState.errors;

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across separate "new user" openings (a constant `values` never
  // triggers React Hook Form's deep-equality resync), so without an explicit
  // reset here a previously-typed (but not submitted) email/password/name
  // stays in the fields indefinitely and could be silently resubmitted.
  useEffect(() => {
    if (open) {
      form.reset(EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open]);

  async function onSubmit(data: NewUserForm) {
    try {
      await usersRepo.createWithAuth(data.email, data.password, {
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
            <Label htmlFor="newUserEmail">Email</Label>
            <Input id="newUserEmail" type="email" {...form.register("email")} />
            {err.email && <p className="text-sm text-red-600">{err.email.message}</p>}
          </div>
          <div>
            <Label htmlFor="newUserPassword">Password</Label>
            <Input id="newUserPassword" type="password" {...form.register("password")} />
            {err.password && <p className="text-sm text-red-600">{err.password.message}</p>}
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
