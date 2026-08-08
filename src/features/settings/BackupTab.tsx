import { useState } from "react";
import { useQuery, useQueryClient, useMutation } from "@tanstack/react-query";
import { backupRepo, type BackupInfo } from "@/data/repositories/backup";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "@/components/ui/dialog";
import { branding } from "@/config/branding";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function BackupTab() {
  const qc = useQueryClient();
  const [restoredFilename, setRestoredFilename] = useState<string | null>(null);
  const [confirmFilename, setConfirmFilename] = useState<string | null>(null);

  const backupsQuery = useQuery({ queryKey: ["backups"], queryFn: () => backupRepo.listBackups() });
  const dirQuery = useQuery({ queryKey: ["backup-dir"], queryFn: () => backupRepo.getBackupDir() });
  const pendingSyncQuery = useQuery({
    queryKey: ["pending-sync-count"],
    queryFn: () => backupRepo.getPendingSyncCount(),
    staleTime: 0,
    refetchOnMount: "always",
  });

  const backup = useMutation({
    mutationFn: () => backupRepo.backupNow(),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["backups"] }),
  });

  const restore = useMutation({
    mutationFn: (filename: string) => backupRepo.restoreBackup(filename),
    onMutate: (filename) => {
      // A successful restore -- or one that fails after the local db pool is
      // already closed -- restarts the whole app automatically (see
      // restore_backup/restart_app in backup.rs), and the process exits
      // before the command's response can usually reach the frontend. Show
      // the "in progress" state as soon as the restore is requested, not on
      // a promise resolution that will usually never arrive.
      //
      // A recoverable failure (e.g. a corrupt backup rejected by the
      // integrity check) leaves the app healthy and does NOT restart, so its
      // promise does resolve/reject normally -- handled below by falling
      // back out of this "Restoring…" screen once restore.isError is true.
      setRestoredFilename(filename);
      // Close the confirm dialog now that the restore is actually kicked
      // off -- otherwise it's still open (Dialog open={confirmFilename !==
      // null}) on top of the recoverable-error render below, covering the
      // error text visually and hiding it from assistive tech via Radix's
      // aria-hidden on the background.
      setConfirmFilename(null);
    },
  });

  if (restoredFilename && !restore.isError) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Restoring…</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-sm text-muted-foreground">
            Restoring from <span className="font-medium text-foreground">{restoredFilename}</span>. {branding.appName} will
            restart automatically in a moment.
          </p>
        </CardContent>
      </Card>
    );
  }

  const pendingSyncKnown = pendingSyncQuery.isSuccess;
  const pendingSyncCount = pendingSyncQuery.data ?? 0;

  return (
    <div className="flex flex-col gap-6">
      <Card>
        <CardHeader>
          <CardTitle>Backup</CardTitle>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          {dirQuery.data && (
            <p className="text-sm text-muted-foreground">Backups are stored at {dirQuery.data}</p>
          )}
          <Button type="button" disabled={backup.isPending || restore.isPending} onClick={() => backup.mutate()} className="self-start">
            Back up now
          </Button>
          {backup.isSuccess && <p className="text-sm text-muted-foreground">Backup created: {backup.data.filename}</p>}
          {backup.error && <p className="text-sm text-destructive">Backup failed: {backup.error.message}</p>}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Restore</CardTitle>
        </CardHeader>
        <CardContent>
          {backupsQuery.isLoading ? (
            <p className="text-sm text-muted-foreground">Loading…</p>
          ) : backupsQuery.isError ? (
            <p className="text-sm text-destructive">Failed to load backups: {backupsQuery.error.message}</p>
          ) : !backupsQuery.data || backupsQuery.data.length === 0 ? (
            <p className="text-sm text-muted-foreground">No backups yet.</p>
          ) : (
            <div className="flex flex-col gap-2">
              {backupsQuery.data.map((backupInfo: BackupInfo) => (
                <div key={backupInfo.filename} className="flex items-center justify-between rounded-lg border p-2">
                  <div>
                    <p className="text-sm font-medium">{backupInfo.filename}</p>
                    <p className="text-xs text-muted-foreground">
                      {new Date(backupInfo.createdAt).toLocaleString()} · {formatBytes(backupInfo.sizeBytes)}
                    </p>
                  </div>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={backup.isPending || restore.isPending}
                    onClick={() => {
                      setConfirmFilename(backupInfo.filename);
                      void pendingSyncQuery.refetch();
                    }}
                  >
                    Restore
                  </Button>
                </div>
              ))}
            </div>
          )}
          {restore.error && <p className="mt-2 text-sm text-destructive">Restore failed: {restore.error.message}</p>}
        </CardContent>
      </Card>

      <Dialog open={confirmFilename !== null} onOpenChange={(open) => !open && setConfirmFilename(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Restore from {confirmFilename}?</DialogTitle>
          </DialogHeader>
          <p className="text-sm text-muted-foreground">
            This replaces the current local database with the selected backup. {branding.appName} will restart automatically
            afterward.
          </p>
          {pendingSyncKnown && pendingSyncCount > 0 && (
            <p className="text-sm text-destructive">
              {pendingSyncCount} unsynced change{pendingSyncCount === 1 ? "" : "s"} on this device will be lost.
            </p>
          )}
          {!pendingSyncKnown && (
            <p className="text-sm text-destructive">
              Unable to confirm whether there are unsynced changes on this device.
            </p>
          )}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => setConfirmFilename(null)} disabled={restore.isPending}>
              Cancel
            </Button>
            <Button
              type="button"
              disabled={restore.isPending}
              onClick={() => confirmFilename && restore.mutate(confirmFilename)}
            >
              Confirm restore
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
