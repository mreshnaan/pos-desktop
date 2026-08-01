import { invoke } from "@tauri-apps/api/core";

const KEY = "novapos.deviceCode";

// Mirrors the real (Firestore-backed) devicesRepo.getDeviceCode()'s exact
// contract: cache-first via localStorage, claim once via the backend
// (do_claim_device_code, Rust) on a cache miss. sales.ts's nextInvoiceNo
// reads localStorage.getItem("novapos.deviceCode") directly (not through
// this repo) at invoice-number-generation time -- this function's whole job
// is making sure that key is populated before the first sale is committed.
export const devicesRepo = {
  async getDeviceCode(): Promise<string> {
    const cached = localStorage.getItem(KEY);
    if (cached) return cached;
    const code = await invoke<string>("claim_device_code");
    localStorage.setItem(KEY, code);
    return code;
  },
};
