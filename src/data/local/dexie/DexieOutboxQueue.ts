import type { IOutboxQueue, OutboxEntry } from "../IOutboxQueue";
import type { NovaPosLocalDb } from "./db";

export class DexieOutboxQueue implements IOutboxQueue {
  private readonly db: NovaPosLocalDb;

  constructor(db: NovaPosLocalDb) {
    this.db = db;
  }

  async enqueue(entry: Omit<OutboxEntry, "id" | "createdAt">): Promise<void> {
    await this.db.outbox.put({
      ...entry,
      id: crypto.randomUUID(),
      createdAt: Date.now(),
    });
  }

  async peekPending(): Promise<OutboxEntry[]> {
    return this.db.outbox.orderBy("createdAt").toArray();
  }

  async remove(id: string): Promise<void> {
    await this.db.outbox.delete(id);
  }
}
