import type { IConnectivityMonitor } from "../IConnectivityMonitor";

export class BrowserConnectivityMonitor implements IConnectivityMonitor {
  isOnline(): boolean {
    return navigator.onLine;
  }

  onChange(cb: (online: boolean) => void): () => void {
    const goOnline = () => cb(true);
    const goOffline = () => cb(false);
    window.addEventListener("online", goOnline);
    window.addEventListener("offline", goOffline);
    return () => {
      window.removeEventListener("online", goOnline);
      window.removeEventListener("offline", goOffline);
    };
  }
}
