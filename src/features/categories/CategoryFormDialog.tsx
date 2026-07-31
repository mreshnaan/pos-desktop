import { useEffect } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import { categoriesRepo } from "@/data/repositories/categories";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

export function CategoryFormDialog({
  open,
  onClose,
  editing,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<CategoryDoc> | null;
}) {
  const form = useForm<CategoryDoc>({
    resolver: zodResolver(categorySchema),
    defaultValues: { name: "", sortOrder: 0, active: true },
  });

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across different "new category" / "edit X" openings
  // (CategoriesPage.tsx toggles open/editing rather than remounting), so
  // without an explicit reset here a previously-typed name stays in the
  // fields indefinitely and could be silently resubmitted as a duplicate
  // category.
  useEffect(() => {
    if (open) {
      form.reset(editing ?? { name: "", sortOrder: 0, active: true });
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, editing?.id]);

  async function onSubmit(data: CategoryDoc) {
    await categoriesRepo.save(editing?.id ?? null, data);
    toast.success(editing ? "Category updated" : "Category created");
    onClose();
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{editing ? "Edit category" : "New category"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
          <div>
            <Label htmlFor="name">Name</Label>
            <Input id="name" {...form.register("name")} />
            {form.formState.errors.name && (
              <p className="text-sm text-red-600">{form.formState.errors.name.message}</p>
            )}
          </div>
          <div>
            <Label htmlFor="sortOrder">Sort order</Label>
            <Input
              id="sortOrder"
              type="number"
              {...form.register("sortOrder", { valueAsNumber: true })}
            />
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Save
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
