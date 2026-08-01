import type { UserDoc } from "@/data/schemas";
import type { Unsubscribe, Watcher, WithId } from "@/data/repositories/helpers";

// No Users admin UI (src/features/settings/{UserFormDialog,UsersTab}.tsx) or
// Reports page exists in the Tauri app yet -- the only thing reachable from
// TauriApp.tsx that touches usersRepo at all is
// src/features/invoices/InvoiceFiltersBar.tsx's `watchAll` call, which
// populates the admin-only Cashier filter dropdown. Matching the same
// "always call back with an empty/default result" convention as
// repositories-tauri/settings.ts: watchAll calls back with an empty array
// once and returns a no-op unsubscribe, so the Cashier filter just renders
// with no options instead of opening a live Firestore listener. watch/get/
// save/createWithAuth are not implemented: nothing in this build calls
// them, and a silent no-op would be worse than a real error if that ever
// changes without updating this file.
export const usersRepo = {
  watchAll(cb: Watcher<UserDoc>): Unsubscribe {
    cb([]);
    return () => {};
  },
  watch(_uid: string, _cb: (u: WithId<UserDoc> | null) => void): Unsubscribe {
    throw new Error("usersRepo.watch is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async get(_uid: string): Promise<WithId<UserDoc> | null> {
    throw new Error("usersRepo.get is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async save(_uid: string, _data: UserDoc): Promise<void> {
    throw new Error("usersRepo.save is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async createWithAuth(_email: string, _password: string, _data: UserDoc): Promise<void> {
    throw new Error("usersRepo.createWithAuth is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
};
