import { invoke } from "@tauri-apps/api/core";

export interface BackupInfo {
  filename: string;
  createdAt: string;
  sizeBytes: number;
}

// Tauri's Rust commands return Result<T, String>; on rejection the JS side
// receives the raw string as the rejection reason, not an Error object. Wrap
// every invoke() so callers (e.g. BackupTab.tsx reading `.message` off
// mutation errors) always get a real Error instead of `undefined`.
async function invokeCommand<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    // Preserve the pre-existing call shape (no second argument at all when
    // there are no args), since callers/tests distinguish invoke(cmd) from
    // invoke(cmd, undefined).
    return args === undefined ? await invoke<T>(cmd) : await invoke<T>(cmd, args);
  } catch (e) {
    throw e instanceof Error ? e : new Error(String(e));
  }
}

export const backupRepo = {
  async backupNow(): Promise<BackupInfo> {
    return invokeCommand<BackupInfo>("backup_now");
  },
  async listBackups(): Promise<BackupInfo[]> {
    return invokeCommand<BackupInfo[]>("list_backups");
  },
  async restoreBackup(filename: string): Promise<void> {
    await invokeCommand<void>("restore_backup", { filename });
  },
  async getBackupDir(): Promise<string> {
    return invokeCommand<string>("get_backup_dir");
  },
  async getPendingSyncCount(): Promise<number> {
    return invokeCommand<number>("get_pending_sync_count");
  },
};
