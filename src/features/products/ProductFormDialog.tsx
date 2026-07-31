import { useEffect } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { productSchema, type CategoryDoc, type ProductDoc } from "@/data/schemas";
import { productsRepo } from "@/data/repositories/products";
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
import { MoneyInput } from "@/ui/money";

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
                <Select value={field.value} onValueChange={field.onChange}>
                  <SelectTrigger>
                    <SelectValue placeholder="Pick category" />
                  </SelectTrigger>
                  <SelectContent>
                    {categories.map((c) => (
                      <SelectItem key={c.id} value={c.id}>
                        {c.name}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            />
            {err.categoryId && <p className="text-sm text-red-600">Required</p>}
          </div>
          <div>
            <Label htmlFor="unit">Unit</Label>
            <Input id="unit" {...form.register("unit")} placeholder="pcs / kg" />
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
