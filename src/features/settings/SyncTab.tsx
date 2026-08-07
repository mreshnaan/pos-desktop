import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { remoteConfigRepo } from "@/data/repositories/remoteConfig";

export function SyncTab() {
  const qc = useQueryClient();
  const [url, setUrl] = useState("");
  const [saving, setSaving] = useState(false);

  const statusQuery = useQuery({
    queryKey: ["remote-connection-status"],
    queryFn: () => remoteConfigRepo.getStatus(),
    staleTime: 0,
    refetchOnMount: "always",
  });

  async function handleSave() {
    setSaving(true);
    try {
      await remoteConfigRepo.save(url || null);
      toast.success("Connection saved");
      setUrl("");
      void qc.invalidateQueries({ queryKey: ["remote-connection-status"] });
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Could not connect");
    } finally {
      setSaving(false);
    }
  }

  const status = statusQuery.data;

  return (
    <div className="space-y-4">
      <p className="text-sm font-medium">
        {status?.connected ? "Connected to cloud database" : "Not connected — this device is working offline-only"}
      </p>
      <div>
        <Label htmlFor="syncConnectionUrl">Connection string</Label>
        <Input
          id="syncConnectionUrl"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          placeholder="postgres://user:password@host:5432/dbname"
        />
      </div>
      <Button onClick={handleSave} disabled={saving || !url}>
        {saving ? "Saving…" : "Save"}
      </Button>
    </div>
  );
}
