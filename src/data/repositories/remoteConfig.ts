import { invoke } from "@tauri-apps/api/core";

export interface RemoteConnectionStatus {
  configured: boolean;
  connected: boolean;
}

export const remoteConfigRepo = {
  async save(url: string | null): Promise<void> {
    await invoke("save_remote_database_url", { url });
  },
  async getStatus(): Promise<RemoteConnectionStatus> {
    return invoke<RemoteConnectionStatus>("get_remote_connection_status");
  },
};
