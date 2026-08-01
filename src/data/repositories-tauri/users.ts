import { userSchema, type UserDoc } from "@/data/schemas";
import type { Unsubscribe, Watcher, WithId } from "@/data/repositories/helpers";
import { invoke } from "@tauri-apps/api/core";

interface UserRustRow {
  id: string;
  name: string;
  role: "admin" | "cashier";
  active: boolean;
}

function toDoc(row: UserRustRow): WithId<UserDoc> {
  return { id: row.id, name: row.name, role: row.role, active: row.active };
}

const listeners = new Set<(rows: WithId<UserDoc>[]) => void>();

// Genuinely used now by save()/createWithAuth() below -- this function has
// existed since the Reports phase but was dormant (no caller) until this
// phase, guarded there by a self-cleaning @ts-expect-error that is no longer
// needed now that a real caller exists.
function refreshListeners(): void {
  invoke<UserRustRow[]>("list_users")
    .then((rows) => {
      const mapped = rows.map(toDoc);
      listeners.forEach((cb) => cb(mapped));
    })
    .catch((error: unknown) => {
      console.error("usersRepo: refresh after mutation failed", error);
    });
}

export const usersRepo = {
  watchAll(cb: Watcher<UserDoc>): Unsubscribe {
    listeners.add(cb);
    invoke<UserRustRow[]>("list_users")
      .then((rows) => cb(rows.map(toDoc)))
      .catch((error: unknown) => {
        console.error("usersRepo.watchAll: list_users failed", error);
      });
    return () => {
      listeners.delete(cb);
    };
  },
  watch(_uid: string, _cb: (u: WithId<UserDoc> | null) => void): Unsubscribe {
    throw new Error("usersRepo.watch is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async get(_uid: string): Promise<WithId<UserDoc> | null> {
    throw new Error("usersRepo.get is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async save(uid: string, data: UserDoc): Promise<void> {
    const clean = userSchema.parse(data);
    await invoke<UserRustRow>("update_user", {
      id: uid,
      name: clean.name,
      role: clean.role,
      active: clean.active,
    });
    refreshListeners();
  },
  async createWithAuth(email: string, password: string, data: UserDoc): Promise<void> {
    const clean = userSchema.parse(data);
    await invoke<UserRustRow>("create_user", {
      email,
      password,
      name: clean.name,
      role: clean.role,
      active: clean.active,
    });
    refreshListeners();
  },
};
