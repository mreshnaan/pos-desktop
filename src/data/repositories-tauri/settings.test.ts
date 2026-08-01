import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { settingsRepo } from "./settings";
import { DEFAULT_BUSINESS, DEFAULT_INVOICING } from "@/data/schemas";

describe("settingsRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchBusiness calls get_business_settings and invokes the callback with the saved row", async () => {
    invokeMock.mockResolvedValue({ name: "My Shop", address: "123 Main St", phone: null, logoDataUrl: null, footerNote: null });
    const cb = vi.fn();

    settingsRepo.watchBusiness(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("get_business_settings");
    expect(cb).toHaveBeenCalledWith({ name: "My Shop", address: "123 Main St", phone: null, logoDataUrl: null, footerNote: null });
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
    expect(cb).toHaveBeenLastCalledWith({ name: "Renamed Shop", address: null, phone: null, logoDataUrl: null, footerNote: null });
    unsubscribe();
  });

  it("watchInvoicing calls get_invoicing_settings and invokes the callback with the saved row", async () => {
    invokeMock.mockResolvedValue({ template: "classic", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
    const cb = vi.fn();

    settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("get_invoicing_settings");
    expect(cb).toHaveBeenCalledWith({ template: "classic", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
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
        return Promise.resolve({ template: "classic", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = settingsRepo.watchInvoicing(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_invoicing_settings" || cmd === "get_invoicing_settings") {
        return Promise.resolve({ template: "modern", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    await settingsRepo.saveInvoicing({ template: "modern", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith({ template: "modern", prefix: "SHOP", taxEnabled: true, taxRatePct: 15, currency: "LKR" });
    unsubscribe();
  });
});
