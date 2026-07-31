import {
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type InvoicingSettings,
} from "@/data/schemas";
import type { Unsubscribe } from "@/data/repositories/helpers";

// No Settings UI exists in the Tauri app yet (see the Sales/POS design spec
// §6) -- these always call back with the hardcoded defaults, matching the
// real (Firestore-backed) settingsRepo's own fallback behavior when no
// settings doc has ever been written. saveBusiness/saveInvoicing are not
// implemented: nothing in this build calls them (there is no Settings page
// to call them from), and a silent no-op would be worse than a real error if
// that ever changes without updating this file.
export const settingsRepo = {
  watchBusiness(cb: (s: BusinessSettings) => void): Unsubscribe {
    cb(DEFAULT_BUSINESS);
    return () => {};
  },
  watchInvoicing(cb: (s: InvoicingSettings) => void): Unsubscribe {
    cb(DEFAULT_INVOICING);
    return () => {};
  },
  async saveBusiness(): Promise<void> {
    throw new Error("settingsRepo.saveBusiness is not implemented in the Tauri build (no Settings page exists yet)");
  },
  async saveInvoicing(): Promise<void> {
    throw new Error("settingsRepo.saveInvoicing is not implemented in the Tauri build (no Settings page exists yet)");
  },
};
