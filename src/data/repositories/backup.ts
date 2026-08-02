import { invoke } from "@tauri-apps/api/core";

export interface BackupInfo {
  filename: string;
  createdAt: string;
  sizeBytes: number;
}

export const backupRepo = {
  async backupNow(): Promise<BackupInfo> {
    return invoke<BackupInfo>("backup_now");
  },
  async listBackups(): Promise<BackupInfo[]> {
    return invoke<BackupInfo[]>("list_backups");
  },
  async restoreBackup(filename: string): Promise<void> {
    await invoke<void>("restore_backup", { filename });
  },
  async getBackupDir(): Promise<string> {
    return invoke<string>("get_backup_dir");
  },
  async getPendingSyncCount(): Promise<number> {
    return invoke<number>("get_pending_sync_count");
  },
};
