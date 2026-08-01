import type { UserDoc } from "@/data/schemas";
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

// `invoke("list_users")` is a one-shot fetch, not a live subscription like
// the Firestore version's `onSnapshot`. Mirrors categories.ts's fix for the
// same gap: keep every registered `watchAll` callback in `listeners`, ready
// for a future save()/deactivate() (Users-admin phase, not yet built) to
// call refreshListeners() after its own invoke() succeeds. Nothing calls
// refreshListeners in this phase -- it exists so the next phase doesn't
// have to add this same fix again.
const listeners = new Set<(rows: WithId<UserDoc>[]) => void>();

// @ts-expect-error TS6133: unused until a future Users-admin save()/deactivate() calls it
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
  async save(_uid: string, _data: UserDoc): Promise<void> {
    throw new Error("usersRepo.save is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
  async createWithAuth(_email: string, _password: string, _data: UserDoc): Promise<void> {
    throw new Error("usersRepo.createWithAuth is not implemented in the Tauri build (no Users admin UI exists yet)");
  },
};
