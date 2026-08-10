import { useEffect, useState } from "react";
import {
  businessSettingsSchema,
  invoicingSettingsSchema,
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type InvoicingSettings,
} from "@/data/schemas";
import type { Unsubscribe } from "./helpers";
import { invoke } from "@tauri-apps/api/core";

// `invoke("get_business_settings"/"get_invoicing_settings")` is a one-shot
// fetch, not a live subscription. BusinessTab.tsx/InvoicingTab.tsx rely on
// their watch* callback re-firing with fresh data after a successful save
// (they don't update their own form state locally on submit) -- mirrors
// categories.ts's listeners/refreshListeners fix for the same gap, actively
// used here since saveBusiness/saveInvoicing genuinely exist in this file.
const businessListeners = new Set<(s: BusinessSettings) => void>();
const invoicingListeners = new Set<(s: InvoicingSettings) => void>();

// Rust's `BusinessSettings` struct has four `Option<String>` fields with no
// `skip_serializing_if`, so serde always sends them as explicit JSON `null`
// (never omitted). `businessSettingsSchema` types them as `z.string().optional()`,
// which accepts `string | undefined` but NOT `null` -- so a raw row fed into
// BusinessTab.tsx's zodResolver would silently fail validation on every field
// after the first save. Mirrors customers.ts's CustomerRustRow/toDoc pattern.
interface BusinessSettingsRustRow {
  name: string;
  address: string | null;
  phone: string | null;
  logoDataUrl: string | null;
  footerNote: string | null;
}

function toBusiness(row: BusinessSettingsRustRow): BusinessSettings {
  return {
    name: row.name,
    address: row.address ?? undefined,
    phone: row.phone ?? undefined,
    logoDataUrl: row.logoDataUrl ?? undefined,
    footerNote: row.footerNote ?? undefined,
  };
}

function refreshBusinessListeners(): void {
  invoke<BusinessSettingsRustRow | null>("get_business_settings")
    .then((row) => {
      const value = row ? toBusiness(row) : DEFAULT_BUSINESS;
      businessListeners.forEach((cb) => cb(value));
    })
    .catch((error: unknown) => {
      console.error("settingsRepo: refresh business settings after save failed", error);
    });
}

function refreshInvoicingListeners(): void {
  invoke<InvoicingSettings | null>("get_invoicing_settings")
    .then((row) => {
      const value = row ?? DEFAULT_INVOICING;
      invoicingListeners.forEach((cb) => cb(value));
    })
    .catch((error: unknown) => {
      console.error("settingsRepo: refresh invoicing settings after save failed", error);
    });
}

export const settingsRepo = {
  watchBusiness(cb: (s: BusinessSettings) => void): Unsubscribe {
    businessListeners.add(cb);
    invoke<BusinessSettingsRustRow | null>("get_business_settings")
      .then((row) => cb(row ? toBusiness(row) : DEFAULT_BUSINESS))
      .catch((error: unknown) => {
        console.error("settingsRepo.watchBusiness: get_business_settings failed", error);
      });
    return () => {
      businessListeners.delete(cb);
    };
  },
  watchInvoicing(cb: (s: InvoicingSettings) => void): Unsubscribe {
    invoicingListeners.add(cb);
    invoke<InvoicingSettings | null>("get_invoicing_settings")
      .then((row) => cb(row ?? DEFAULT_INVOICING))
      .catch((error: unknown) => {
        console.error("settingsRepo.watchInvoicing: get_invoicing_settings failed", error);
      });
    return () => {
      invoicingListeners.delete(cb);
    };
  },
  async saveBusiness(data: BusinessSettings): Promise<void> {
    const clean = businessSettingsSchema.parse(data);
    await invoke<BusinessSettings>("save_business_settings", {
      name: clean.name,
      address: clean.address ?? null,
      phone: clean.phone ?? null,
      logoDataUrl: clean.logoDataUrl ?? null,
      footerNote: clean.footerNote ?? null,
    });
    refreshBusinessListeners();
  },
  async saveInvoicing(data: InvoicingSettings): Promise<void> {
    const clean = invoicingSettingsSchema.parse(data);
    await invoke<InvoicingSettings>("save_invoicing_settings", {
      template: clean.template,
      prefix: clean.prefix,
      quotePrefix: clean.quotePrefix,
      quoteValidityDays: clean.quoteValidityDays,
      taxEnabled: clean.taxEnabled,
      taxRatePct: clean.taxRatePct,
      currency: clean.currency,
      accentColor: clean.accentColor,
      fontFamily: clean.fontFamily,
      showBusinessContact: clean.showBusinessContact,
      showFooterNote: clean.showFooterNote,
      showTaxBreakdown: clean.showTaxBreakdown,
      showCashierName: clean.showCashierName,
    });
    refreshInvoicingListeners();
  },
};

export function useBusinessSettings(): BusinessSettings {
  const [settings, setSettings] = useState<BusinessSettings>(DEFAULT_BUSINESS);
  useEffect(() => settingsRepo.watchBusiness(setSettings), []);
  return settings;
}

export function useInvoicingSettings(): InvoicingSettings {
  const [settings, setSettings] = useState<InvoicingSettings>(DEFAULT_INVOICING);
  useEffect(() => settingsRepo.watchInvoicing(setSettings), []);
  return settings;
}
