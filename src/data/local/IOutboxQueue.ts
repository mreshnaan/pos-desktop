export interface OutboxEntry {
  id: string;
  entity: string;
  operation: "create" | "update" | "delete";
  payload: unknown;
  idempotencyKey: string;
  createdAt: number;
}

export interface IOutboxQueue {
  enqueue(entry: Omit<OutboxEntry, "id" | "createdAt">): Promise<void>;
  peekPending(): Promise<OutboxEntry[]>;
  remove(id: string): Promise<void>;
}
