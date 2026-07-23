import "fake-indexeddb/auto";
import { describe, expect, it, beforeEach } from "vitest";
import { NovaPosLocalDb } from "./db";
import { DexieLocalStore } from "./DexieLocalStore";

interface Category {
  id: string;
  name: string;
}

describe("DexieLocalStore", () => {
  let db: NovaPosLocalDb;
  let store: DexieLocalStore<Category>;

  beforeEach(async () => {
    db = new NovaPosLocalDb(`test-${crypto.randomUUID()}`);
    store = new DexieLocalStore<Category>(db, "categories");
  });

  it("returns null for a missing key", async () => {
    expect(await store.get("missing")).toBeNull();
  });

  it("stores and retrieves a value", async () => {
    await store.put("c1", { id: "c1", name: "Drinks" });
    expect(await store.get("c1")).toEqual({ id: "c1", name: "Drinks" });
  });

  it("lists only values for its own entity namespace", async () => {
    const otherStore = new DexieLocalStore<{ id: string }>(db, "products");
    await store.put("c1", { id: "c1", name: "Drinks" });
    await otherStore.put("p1", { id: "p1" });

    const all = await store.getAll();

    expect(all).toEqual([{ id: "c1", name: "Drinks" }]);
  });

  it("deletes a value", async () => {
    await store.put("c1", { id: "c1", name: "Drinks" });
    await store.delete("c1");
    expect(await store.get("c1")).toBeNull();
  });
});
