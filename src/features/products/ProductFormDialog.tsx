import { useEffect, useMemo } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { productSchema, type CategoryDoc, type ProductDoc } from "@/data/schemas";
import { productsRepo } from "@/data/repositories/products";
import { orderCategoriesForDisplay } from "@/data/repositories/categories";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { MoneyInput } from "@/ui/money";
import { SearchCombobox } from "@/ui/SearchCombobox";

// Fixed list, not DB-backed -- the `unit` column has no enum constraint, so
// extending this list later is a one-line code change, never a migration.
const UNIT_OPTIONS: { id: string; name: string }[] = [
  "pcs",
  "kg",
  "g",
  "L",
  "ml",
  "box",
  "dozen",
  "pack",
  "bag",
  "bottle",
].map((u) => ({ id: u, name: u }));

const EMPTY: Omit<ProductDoc, "nameLower" | "stockValueCents"> = {
  name: "",
  sku: "",
  categoryId: "",
  unit: "pcs",
  costPriceCents: 0,
  retailPriceCents: 0,
  wholesalePriceCents: 0,
  currency: "LKR",
  stockQty: 0,
  lowStockThreshold: 0,
  active: true,
};

export function ProductFormDialog({
  open,
  onClose,
  editing,
  categories,
}: {
  open: boolean;
  onClose: () => void;
  editing: WithId<ProductDoc> | null;
  categories: WithId<CategoryDoc>[];
}) {
  const form = useForm<Omit<ProductDoc, "nameLower" | "stockValueCents">>({
    resolver: zodResolver(productSchema.omit({ nameLower: true, stockValueCents: true })),
    defaultValues: EMPTY,
  });
  const err = form.formState.errors;

  // `defaultValues` only seeds the form once, on mount -- this dialog stays
  // mounted across different products (ProductsPage.tsx renders it once and
  // toggles `open`/`editing`), so without an explicit reset here a
  // previously-typed (or previously-discarded) product's fields stay
  // showing indefinitely and could be silently resubmitted as a duplicate,
  // or a stale edit could overwrite a later refetch of the same product.
  useEffect(() => {
    if (open) {
      form.reset(editing ?? EMPTY);
    }
    // form.reset is stable across renders and intentionally omitted from the deps.
  }, [open, editing?.id]);

  async function onSubmit(data: Omit<ProductDoc, "nameLower" | "stockValueCents">) {
    try {
      await productsRepo.save(editing?.id ?? null, data as ProductDoc);
      toast.success("Product saved");
      onClose();
    } catch {
      toast.error("Failed to save product");
    }
  }

  const orderedCategories = useMemo(() => orderCategoriesForDisplay(categories), [categories]);

  function categoryLabel(c: WithId<CategoryDoc>): string {
    if (!c.parentId) return c.name;
    const parent = categories.find((p) => p.id === c.parentId);
    return parent ? `${parent.name} / ${c.name}` : c.name;
  }

  const moneyField = (
    name: "costPriceCents" | "retailPriceCents" | "wholesalePriceCents",
    label: string,
  ) => (
    <div>
      <Label>{label}</Label>
      <Controller
        name={name}
        control={form.control}
        render={({ field }) => <MoneyInput valueCents={field.value} onCents={field.onChange} />}
      />
      {err[name] && <p className="text-sm text-red-600">{err[name]?.message}</p>}
    </div>
  );

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{editing ? "Edit product" : "New product"}</DialogTitle>
        </DialogHeader>
        <form onSubmit={form.handleSubmit(onSubmit)} className="grid grid-cols-2 gap-3">
          <div className="col-span-2">
            <Label htmlFor="name">Name</Label>
            <Input id="name" {...form.register("name")} />
            {err.name && <p className="text-sm text-red-600">{err.name.message}</p>}
          </div>
          <div>
            <Label htmlFor="sku">Barcode / SKU</Label>
            <Input id="sku" {...form.register("sku")} />
            {err.sku && <p className="text-sm text-red-600">{err.sku.message}</p>}
          </div>
          <div>
            <Label>Category</Label>
            <Controller
              name="categoryId"
              control={form.control}
              render={({ field }) => (
                <SearchCombobox<WithId<CategoryDoc>>
                  value={categories.find((c) => c.id === field.value) ?? null}
                  onSelect={(c) => field.onChange(c?.id ?? "")}
                  search={(prefix) =>
                    Promise.resolve(
                      orderedCategories.filter((c) => categoryLabel(c).toLowerCase().includes(prefix.toLowerCase())),
                    )
                  }
                  getLabel={categoryLabel}
                  placeholder="Pick category"
                />
              )}
            />
            {err.categoryId && <p className="text-sm text-red-600">Required</p>}
          </div>
          <div>
            <Label>Unit</Label>
            <Controller
              name="unit"
              control={form.control}
              render={({ field }) => (
                <SearchCombobox<{ id: string; name: string }>
                  value={field.value ? { id: field.value, name: field.value } : null}
                  onSelect={(u) => field.onChange(u?.id ?? "")}
                  search={(prefix) =>
                    Promise.resolve(
                      UNIT_OPTIONS.filter((u) => u.name.toLowerCase().includes(prefix.toLowerCase())),
                    )
                  }
                  getLabel={(u) => u.name}
                  placeholder="Pick unit"
                />
              )}
            />
          </div>
          <div>
            <Label htmlFor="lowStockThreshold">Low-stock alert at</Label>
            <Input
              id="lowStockThreshold"
              type="number"
              {...form.register("lowStockThreshold", { valueAsNumber: true })}
            />
          </div>
          {moneyField("costPriceCents", "Cost price")}
          {moneyField("retailPriceCents", "Retail price")}
          {moneyField("wholesalePriceCents", "Wholesale price")}
          {!editing && (
            <div>
              <Label htmlFor="stockQty">Opening stock</Label>
              <Input
                id="stockQty"
                type="number"
                step="any"
                {...form.register("stockQty", { valueAsNumber: true })}
              />
            </div>
          )}
          <div className="col-span-2">
            <Button type="submit" disabled={form.formState.isSubmitting}>
              Save
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
