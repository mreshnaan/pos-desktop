import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { settingsRepo } from "./settings";
import { DEFAULT_BUSINESS, DEFAULT_INVOICING, businessSettingsSchema } from "@/data/schemas";

describe("settingsRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchBusiness calls get_business_settings and invokes the callback with the saved row, mapping Rust's null fields to undefined", async () => {
    invokeMock.mockResolvedValue({ name: "My Shop", address: "123 Main St", phone: null, logoDataUrl: null, footerNote: null });
    const cb = vi.fn();

    settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("get_business_settings");
    expect(cb).toHaveBeenCalledWith({ name: "My Shop", address: "123 Main St", phone: undefined, logoDataUrl: undefined, footerNote: undefined });
  });

  it("watchBusiness maps a fully null-laden row (post-save refetch shape) so it re-validates against businessSettingsSchema", async () => {
    // This is the exact shape Rust sends back after a save that left every
    // optional field untouched: the top-level row is NOT null (a row exists),
    // but every Option<String> field serializes to explicit JSON `null`.
    // Before the fix, this null-laden object was passed straight to the
    // callback, and businessSettingsSchema (z.string().optional(), which
    // rejects `null`) would fail validation in BusinessTab.tsx's zodResolver
    // on every field after `name` -- making subsequent Saves a silent no-op.
    invokeMock.mockResolvedValue({ name: "My Shop", address: null, phone: null, logoDataUrl: null, footerNote: null });
    const cb = vi.fn();

    settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(1);
    const received = cb.mock.calls[0][0];
    const result = businessSettingsSchema.safeParse(received);
    expect(result.success).toBe(true);
  });

  it("watchBusiness falls back to DEFAULT_BUSINESS when nothing has been saved yet", async () => {
    invokeMock.mockResolvedValue(null);
    const cb = vi.fn();

    settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledWith(DEFAULT_BUSINESS);
  });

  it("saveBusiness calls save_business_settings and re-broadcasts fresh data to a registered watchBusiness callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_business_settings") {
        return Promise.resolve({ name: "My Shop", address: null, phone: null, logoDataUrl: null, footerNote: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_business_settings" || cmd === "get_business_settings") {
        return Promise.resolve({ name: "Renamed Shop", address: null, phone: null, logoDataUrl: null, footerNote: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    await settingsRepo.saveBusiness({ name: "Renamed Shop" });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith({ name: "Renamed Shop", address: undefined, phone: undefined, logoDataUrl: undefined, footerNote: undefined });
    unsubscribe();
  });

  it("watchInvoicing calls get_invoicing_settings and invokes the callback with the saved row", async () => {
    invokeMock.mockResolvedValue({ template: "template1", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
    const cb = vi.fn();

    settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("get_invoicing_settings");
    expect(cb).toHaveBeenCalledWith({ template: "template1", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
  });

  it("watchInvoicing falls back to DEFAULT_INVOICING when nothing has been saved yet", async () => {
    invokeMock.mockResolvedValue(null);
    const cb = vi.fn();

    settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledWith(DEFAULT_INVOICING);
  });

  it("saveInvoicing calls save_invoicing_settings and re-broadcasts fresh data to a registered watchInvoicing callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_invoicing_settings") {
        return Promise.resolve({ template: "template1", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_invoicing_settings" || cmd === "get_invoicing_settings") {
        return Promise.resolve({ template: "template3", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    await settingsRepo.saveInvoicing({
      template: "template3",
      prefix: "SHOP",
      quotePrefix: "QUO",
      quoteValidityDays: 14,
      taxEnabled: true,
      taxRatePct: 15,
      currency: "LKR",
      accentColor: "#000000",
      fontFamily: "sans",
      showBusinessContact: true,
      showFooterNote: true,
      showTaxBreakdown: true,
      showCashierName: true,
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith({ template: "template3", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
    unsubscribe();
  });
});
