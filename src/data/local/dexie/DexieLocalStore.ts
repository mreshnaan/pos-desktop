import type { ILocalStore } from "../ILocalStore";
import type { NovaPosLocalDb } from "./db";

export class DexieLocalStore<T> implements ILocalStore<T> {
  private readonly db: NovaPosLocalDb;
  private readonly entity: string;

  constructor(db: NovaPosLocalDb, entity: string) {
    this.db = db;
    this.entity = entity;
  }

  async get(id: string): Promise<T | null> {
    const row = await this.db.cache.get(id);
    return row && row.entity === this.entity ? (row.value as T) : null;
  }

  async getAll(): Promise<T[]> {
    const rows = await this.db.cache.where("entity").equals(this.entity).toArray();
    return rows.map((r) => r.value as T);
  }

  async put(id: string, value: T): Promise<void> {
    await this.db.cache.put({ id, entity: this.entity, value });
  }

  async delete(id: string): Promise<void> {
    await this.db.cache.delete(id);
  }
}
