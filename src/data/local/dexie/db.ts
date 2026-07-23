import Dexie, { type Table } from "dexie";
import { LOCAL_DB_NAME, LOCAL_DB_VERSION, OUTBOX_TABLE_NAME } from "../constants";
import type { OutboxEntry } from "../IOutboxQueue";

export class NovaPosLocalDb extends Dexie {
  outbox!: Table<OutboxEntry, string>;
  cache!: Table<{ id: string; entity: string; value: unknown }, string>;

  constructor(name: string = LOCAL_DB_NAME) {
    super(name);
    this.version(LOCAL_DB_VERSION).stores({
      [OUTBOX_TABLE_NAME]: "id, entity, createdAt",
      cache: "id, entity",
    });
  }
}
