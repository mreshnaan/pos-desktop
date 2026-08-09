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
  template1: "Simple, compact layout — best for narrow thermal receipt printers.",
  template2: "Letterhead, a ruled invoice banner, and a signature area — best for formal/business invoices.",
  template3: "Colored header band with a logo — best for A4/letter printing.",
  template4: "Bold wordmark with an organic wave footer — best for a modern minimal look.",
  template5: "Ultra-minimal with a circular monogram mark — best for a personal/freelance look.",
  template6: "Curved color banner header with a colored totals bar — best for a bold corporate look.",
  template7: "Geometric corner accent with a handwritten thank-you — best for a bold branded look.",
  template8: "Letter-spaced heading with a single rule — best for a clean minimal look.",
  template9: "Chevron logo mark with dotted table rows — best for a clean corporate look.",
};

// Fixed set of theme swatches per template -- no freeform color picker. Each
// color is mid-to-dark and saturated, so it reads cleanly on white
// backgrounds and (via deriveAccentPalette in shared.ts) never produces
// unreadable text on colored fills. "Default" is DEFAULT_INVOICING.accentColor
// itself, so it doubles as "reset to what a fresh install looks like."
const TEMPLATE_THEME_PRESETS: Record<InvoicingSettings["template"], { name: string; color: string }[]> = {
  template1: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Slate", color: "#1f2937" },
    { name: "Navy", color: "#1f3a93" },
    { name: "Forest", color: "#1e7145" },
  ],
  template2: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Navy", color: "#1e3a5f" },
    { name: "Burgundy", color: "#7a2048" },
    { name: "Slate", color: "#374151" },
  ],
  template3: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Sky", color: "#2563eb" },
    { name: "Teal", color: "#0f766e" },
    { name: "Indigo", color: "#4338ca" },
  ],
  template4: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Charcoal", color: "#2b2b2b" },
    { name: "Slate", color: "#334155" },
    { name: "Stone", color: "#57534e" },
  ],
  template5: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Ink", color: "#1a1a1a" },
    { name: "Espresso", color: "#3f2e25" },
    { name: "Midnight", color: "#1e293b" },
  ],
  template6: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Deep Blue", color: "#1e3a8a" },
    { name: "Sky", color: "#2563eb" },
    { name: "Teal", color: "#0f766e" },
  ],
  template7: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Crimson", color: "#9c1c3c" },
    { name: "Rose", color: "#be123c" },
    { name: "Burgundy", color: "#7f1d1d" },
  ],
  template8: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Graphite", color: "#1a1a1a" },
    { name: "Sand", color: "#78716c" },
    { name: "Navy", color: "#1e3a5f" },
  ],
  template9: [
    { name: "Default", color: DEFAULT_INVOICING.accentColor },
    { name: "Ink", color: "#1a1a1a" },
    { name: "Steel", color: "#475569" },
    { name: "Sky", color: "#0284c7" },
  ],
};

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
            <Select
              value={field.value}
              onValueChange={(value) => {
                field.onChange(value);
                // Switching templates resets the color back to that
                // template's own default look, instead of carrying over a
                // color chosen for a completely different template.
                form.setValue("accentColor", DEFAULT_INVOICING.accentColor);
              }}
            >
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="template1">Invoice Template 1</SelectItem>
                <SelectItem value="template2">Invoice Template 2</SelectItem>
                <SelectItem value="template3">Invoice Template 3</SelectItem>
                <SelectItem value="template4">Invoice Template 4</SelectItem>
                <SelectItem value="template5">Invoice Template 5</SelectItem>
                <SelectItem value="template6">Invoice Template 6</SelectItem>
                <SelectItem value="template7">Invoice Template 7</SelectItem>
                <SelectItem value="template8">Invoice Template 8</SelectItem>
                <SelectItem value="template9">Invoice Template 9</SelectItem>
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
      <div>
        <Label htmlFor="quotePrefix">Quotation number prefix</Label>
        <Input id="quotePrefix" {...form.register("quotePrefix")} />
        {form.formState.errors.quotePrefix && (
          <p className="text-sm text-red-600">{form.formState.errors.quotePrefix.message}</p>
        )}
      </div>
      <div>
        <Label htmlFor="quoteValidityDays">Quote validity (days)</Label>
        <Input
          id="quoteValidityDays"
          type="number"
          min={1}
          max={365}
          {...form.register("quoteValidityDays", { valueAsNumber: true })}
        />
        {form.formState.errors.quoteValidityDays && (
          <p className="text-sm text-red-600">{form.formState.errors.quoteValidityDays.message}</p>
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
              {TEMPLATE_THEME_PRESETS[template].map((preset) => (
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
