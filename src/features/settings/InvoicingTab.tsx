import { useEffect, useState } from "react";
import { useForm, useWatch, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { settingsRepo } from "@/data/repositories/settings";
import {
  invoicingSettingsSchema,
  DEFAULT_INVOICING,
  DEFAULT_BUSINESS,
  type InvoicingSettings,
  type BusinessSettings,
} from "@/data/schemas";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { InvoicePreview } from "./InvoicePreview";

const TEMPLATE_DESCRIPTIONS: Record<InvoicingSettings["template"], string> = {
  classic: "Simple, compact layout — best for narrow thermal receipt printers.",
  modern: "Colored header band with a logo — best for A4/letter printing.",
  formal: "Letterhead, a ruled invoice banner, and a signature area — best for formal/business invoices.",
};

// Fixed set of theme swatches -- no freeform color picker. Each color is
// mid-to-dark and saturated, so it reads cleanly on Classic/Formal's white
// backgrounds and (via deriveAccentPalette in shared.ts) never produces
// unreadable text on Modern's colored fills. "Default" is
// DEFAULT_INVOICING.accentColor itself, so it doubles as "reset to what a
// fresh install looks like."
const THEME_PRESETS: { name: string; color: string }[] = [
  { name: "Default", color: DEFAULT_INVOICING.accentColor },
  { name: "Theme 1", color: "#1f3a93" },
  { name: "Theme 2", color: "#1e7145" },
  { name: "Theme 3", color: "#7a2048" },
  { name: "Theme 4", color: "#374151" },
  { name: "Theme 5", color: "#c0392b" },
];

export function InvoicingTab() {
  const [settings, setSettings] = useState<InvoicingSettings>(DEFAULT_INVOICING);
  useEffect(() => settingsRepo.watchInvoicing(setSettings), []);
  const [business, setBusiness] = useState<BusinessSettings>(DEFAULT_BUSINESS);
  useEffect(() => settingsRepo.watchBusiness(setBusiness), []);

  const form = useForm<InvoicingSettings>({
    resolver: zodResolver(invoicingSettingsSchema),
    values: settings,
  });

  // A single useWatch call for the whole form (not form.watch(), which is
  // a plain non-reactive read at render time, not a subscription -- during
  // rapid Controller-driven updates it can return a transitional/stale
  // snapshot for one render, which this branch's own e2e debugging
  // observed directly). taxEnabled/template are derived from this same
  // result rather than each having their own separate useWatch(...,
  // { name }) call on the same control, avoiding redundant subscriptions
  // for values already present in the full-object watch.
  //
  // useWatch's no-name overload types its return as DeepPartial (it can't
  // statically know every field is always populated, even though this
  // form's `values: settings` guarantees a full InvoicingSettings in
  // practice) -- merge over the real defaults rather than asserting the
  // type away, so a genuinely-missing field can never reach InvoicePreview
  // as `undefined`.
  const liveInvoicingPartial = useWatch({ control: form.control });
  const liveInvoicing: InvoicingSettings = { ...DEFAULT_INVOICING, ...liveInvoicingPartial };
  const taxEnabled = liveInvoicing.taxEnabled;
  const template = liveInvoicing.template;

  async function onSubmit(data: InvoicingSettings) {
    // The tax rate input stays disabled-but-registered while tax is off, so its last-typed
    // value would otherwise round-trip into the saved doc unchanged — normalize it here so
    // a disabled tax rate never gets persisted as nonzero (consumers shouldn't have to also
    // remember to gate on taxEnabled themselves).
    const clean = data.taxEnabled ? data : { ...data, taxRatePct: 0 };
    try {
      await settingsRepo.saveInvoicing(clean);
      toast.success("Invoicing settings saved");
    } catch {
      toast.error("Failed to save invoicing settings");
    }
  }

  return (
    <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
      <div>
        <Label>Invoice template</Label>
        <Controller
          name="template"
          control={form.control}
          render={({ field }) => (
            <Select value={field.value} onValueChange={field.onChange}>
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="classic">Classic</SelectItem>
                <SelectItem value="modern">Modern</SelectItem>
                <SelectItem value="formal">Formal</SelectItem>
              </SelectContent>
            </Select>
          )}
        />
        <p className="mt-1 text-sm text-muted-foreground">{TEMPLATE_DESCRIPTIONS[template]}</p>
      </div>
      <div>
        <Label htmlFor="invPrefix">Invoice number prefix</Label>
        <Input id="invPrefix" {...form.register("prefix")} />
        {form.formState.errors.prefix && (
          <p className="text-sm text-red-600">{form.formState.errors.prefix.message}</p>
        )}
      </div>
      <div className="flex items-center gap-2">
        <Controller
          name="taxEnabled"
          control={form.control}
          render={({ field }) => (
            <Switch
              id="invTaxEnabled"
              checked={field.value}
              onCheckedChange={field.onChange}
            />
          )}
        />
        <Label htmlFor="invTaxEnabled">Tax enabled</Label>
      </div>
      <div>
        <Label htmlFor="invTaxRate">Tax rate (%)</Label>
        <Input
          id="invTaxRate"
          type="number"
          step="any"
          disabled={!taxEnabled}
          {...form.register("taxRatePct", { valueAsNumber: true })}
        />
        {form.formState.errors.taxRatePct && (
          <p className="text-sm text-red-600">{form.formState.errors.taxRatePct.message}</p>
        )}
      </div>
      <div>
        <Label id="invAccentColorLabel">Theme</Label>
        <Controller
          name="accentColor"
          control={form.control}
          render={({ field }) => (
            <div role="radiogroup" aria-labelledby="invAccentColorLabel" className="mt-1 flex flex-wrap gap-3">
              {THEME_PRESETS.map((preset) => (
                <button
                  key={preset.name}
                  type="button"
                  role="radio"
                  aria-checked={field.value === preset.color}
                  title={preset.name}
                  onClick={() => field.onChange(preset.color)}
                  className={`flex flex-col items-center gap-1 rounded-md border p-2 text-xs ${
                    field.value === preset.color ? "border-foreground ring-2 ring-foreground ring-offset-1" : "border-transparent"
                  }`}
                >
                  <span
                    className="h-8 w-8 rounded-full border"
                    style={{ backgroundColor: preset.color }}
                  />
                  {preset.name}
                </button>
              ))}
            </div>
          )}
        />
      </div>
      <div>
        <Label>Font</Label>
        <Controller
          name="fontFamily"
          control={form.control}
          render={({ field }) => (
            <Select value={field.value} onValueChange={field.onChange}>
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="sans">Sans-serif</SelectItem>
                <SelectItem value="serif">Serif</SelectItem>
              </SelectContent>
            </Select>
          )}
        />
      </div>
      <div className="flex items-center gap-2">
        <Controller
          name="showBusinessContact"
          control={form.control}
          render={({ field }) => (
            <Switch id="invShowBusinessContact" checked={field.value} onCheckedChange={field.onChange} />
          )}
        />
        <Label htmlFor="invShowBusinessContact">Show business address &amp; phone</Label>
      </div>
      <div className="flex items-center gap-2">
        <Controller
          name="showFooterNote"
          control={form.control}
          render={({ field }) => (
            <Switch id="invShowFooterNote" checked={field.value} onCheckedChange={field.onChange} />
          )}
        />
        <Label htmlFor="invShowFooterNote">Show footer note</Label>
      </div>
      <div className="flex items-center gap-2">
        <Controller
          name="showTaxBreakdown"
          control={form.control}
          render={({ field }) => (
            <Switch id="invShowTaxBreakdown" checked={field.value} onCheckedChange={field.onChange} />
          )}
        />
        <Label htmlFor="invShowTaxBreakdown">Show tax breakdown</Label>
      </div>
      <div className="flex items-center gap-2">
        <Controller
          name="showCashierName"
          control={form.control}
          render={({ field }) => (
            <Switch id="invShowCashierName" checked={field.value} onCheckedChange={field.onChange} />
          )}
        />
        <Label htmlFor="invShowCashierName">Show cashier name</Label>
      </div>
      <div>
        <Label>Preview</Label>
        <InvoicePreview invoicing={liveInvoicing} business={business} />
      </div>
      <Button type="submit" disabled={form.formState.isSubmitting}>
        Save
      </Button>
    </form>
  );
}
