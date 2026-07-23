export interface IConnectivityMonitor {
  isOnline(): boolean;
  /** Returns an unsubscribe function. */
  onChange(cb: (online: boolean) => void): () => void;
}
