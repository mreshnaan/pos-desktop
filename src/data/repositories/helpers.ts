export type WithId<T> = T & { id: string };
export type Watcher<T> = (rows: WithId<T>[]) => void;
export type Unsubscribe = () => void;
export type Cursor = unknown;
export interface Page<T> {
  rows: WithId<T>[];
  cursor: unknown;
}
