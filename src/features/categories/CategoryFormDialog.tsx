import { useEffect } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { categorySchema, type CategoryDoc } from "@/data/schemas";
import { categoriesRepo } from "@/data/repositories/categories";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SearchCombobox } from "@/ui/SearchCombobox";

const EMPTY: CategoryDoc = { name: "", sortOrder: 0, active: true, parentId: null };

export function CategoryFormDialog({
  open,
  onClose,
  editing,
  categories,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<CategoryDoc> | null;
  categories: WithId<CategoryDoc>[];
}) {
  const form = useForm<CategoryDoc>({
    resolver: zodResolver(categorySchema),
    defaultValues: EMPTY,
  });

  useEffect(() => {
    if (open) {
      form.reset(editing ?? EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, editing?.id]);

  const topLevelCategories = categories.filter((c) => c.parentId === null && c.id !== editing?.id);
  // A category with its own active children can't become someone else's
  // sub-category -- that would create a second level of nesting.
  const hasActiveChildren = editing ? categories.some((c) => c.parentId === editing.id) : false;

  async function onSubmit(data: CategoryDoc) {
    try {
      await categoriesRepo.save(editing?.id ?? null, data);
      toast.success(editing ? "Category updated" : "Category created");
      onClose();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    }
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
          <div>
            <Label>Parent category</Label>
            {hasActiveChildren ? (
              <p className="text-sm text-muted-foreground border rounded-md px-3 py-2">
                Not available — this category has sub-categories.
              </p>
            ) : (
              <Controller
                name="parentId"
                control={form.control}
                render={({ field }) => (
                  <SearchCombobox<WithId<CategoryDoc>>
                    value={topLevelCategories.find((c) => c.id === field.value) ?? null}
                    onSelect={(c) => field.onChange(c?.id ?? null)}
                    search={(prefix) =>
                      Promise.resolve(
                        topLevelCategories.filter((c) => c.name.toLowerCase().includes(prefix.toLowerCase())),
                      )
                    }
                    getLabel={(c) => c.name}
                    placeholder="None (top-level)"
                    allowClear
                  />
                )}
              />
            )}
          </div>
          <Button type="submit" disabled={form.formState.isSubmitting}>
            Save
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
