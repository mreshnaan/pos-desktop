import "fake-indexeddb/auto";
import { describe, expect, it, beforeEach } from "vitest";
import { NovaPosLocalDb } from "./db";
import { DexieOutboxQueue } from "./DexieOutboxQueue";

describe("DexieOutboxQueue", () => {
  let db: NovaPosLocalDb;
  let queue: DexieOutboxQueue;

  beforeEach(async () => {
    db = new NovaPosLocalDb(`test-${crypto.randomUUID()}`);
    queue = new DexieOutboxQueue(db);
  });

  it("starts empty", async () => {
    expect(await queue.peekPending()).toEqual([]);
  });

  it("enqueues entries and returns them oldest-first", async () => {
    await queue.enqueue({ entity: "categories", operation: "create", payload: { name: "A" }, idempotencyKey: "k1" });
    await queue.enqueue({ entity: "categories", operation: "create", payload: { name: "B" }, idempotencyKey: "k2" });

    const pending = await queue.peekPending();

    expect(pending.map((e) => e.idempotencyKey)).toEqual(["k1", "k2"]);
  });

  it("removes an entry by id", async () => {
    await queue.enqueue({ entity: "categories", operation: "create", payload: {}, idempotencyKey: "k1" });
    const [entry] = await queue.peekPending();

    await queue.remove(entry.id);

    expect(await queue.peekPending()).toEqual([]);
  });
});
