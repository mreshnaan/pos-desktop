export interface ILocalStore<T> {
  get(id: string): Promise<T | null>;
  getAll(): Promise<T[]>;
  put(id: string, value: T): Promise<void>;
  delete(id: string): Promise<void>;
}
