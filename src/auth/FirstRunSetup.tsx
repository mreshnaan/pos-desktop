import { useState } from "react";
import { useForm, Controller } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PinInput } from "@/components/ui/pin-input";
import { branding } from "@/config/branding";
import { remoteConfigRepo } from "@/data/repositories/remoteConfig";
import { usersRepo } from "@/data/repositories/users";

const firstAdminSchema = z.object({
  name: z.string().min(1, "Required"),
  username: z.string().min(1, "Required"),
  pin: z.string().regex(/^\d{4}$/, "PIN must be 4 digits"),
});
type FirstAdminForm = z.infer<typeof firstAdminSchema>;

export function FirstRunSetup({ onComplete }: { onComplete: () => void }) {
  const [step, setStep] = useState<"connection" | "admin">("connection");
  const [connectionUrl, setConnectionUrl] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [connectionError, setConnectionError] = useState("");
  const [submitError, setSubmitError] = useState("");

  const form = useForm<FirstAdminForm>({
    resolver: zodResolver(firstAdminSchema),
    defaultValues: { name: "", username: "", pin: "" },
  });
  const err = form.formState.errors;

  // A connected remote almost certainly already has users -- proceed to the
  // normal login screen (do_login's remote fallback handles it) rather than
  // forcing a brand-new admin, which would just create a duplicate account.
  async function handleConnect() {
    setConnecting(true);
    setConnectionError("");
    try {
      await remoteConfigRepo.save(connectionUrl);
      onComplete();
    } catch (e) {
      setConnectionError(e instanceof Error ? e.message : String(e));
      setConnecting(false);
    }
  }

  function handleSkip() {
    setStep("admin");
  }

  async function onSubmit(data: FirstAdminForm) {
    setSubmitError("");
    try {
      await usersRepo.createWithAuth(data.username, data.pin, { name: data.name, role: "admin", active: true });
      onComplete();
    } catch (e) {
      setSubmitError(e instanceof Error ? e.message : String(e));
    }
  }

  if (step === "connection") {
    return (
      <div className="flex min-h-screen items-center justify-center bg-background">
        <div className="w-96 space-y-4 rounded-lg border bg-card p-6 shadow">
          <h1 className="text-xl font-bold">Welcome to {branding.appName}</h1>
          <p className="text-sm text-muted-foreground">
            Connect to a cloud database to sync with other devices, or skip to use this device on its own.
          </p>
          <div>
            <Label htmlFor="connectionUrl">Connection string</Label>
            <Input
              id="connectionUrl"
              value={connectionUrl}
              onChange={(e) => setConnectionUrl(e.target.value)}
              placeholder="postgres://user:password@host:5432/dbname"
            />
          </div>
          {connectionError && <p className="text-sm text-destructive">{connectionError}</p>}
          <div className="flex gap-2">
            <Button variant="outline" className="flex-1" onClick={handleSkip} disabled={connecting}>
              Skip — work offline
            </Button>
            <Button className="flex-1" onClick={handleConnect} disabled={connecting || !connectionUrl}>
              {connecting ? "Connecting…" : "Connect"}
            </Button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-background">
      <form onSubmit={form.handleSubmit(onSubmit)} className="w-80 space-y-4 rounded-lg border bg-card p-6 shadow">
        <h1 className="text-xl font-bold">Create the first admin account</h1>
        <div>
          <Label htmlFor="firstAdminName">Name</Label>
          <Input id="firstAdminName" {...form.register("name")} />
          {err.name && <p className="text-sm text-destructive">{err.name.message}</p>}
        </div>
        <div>
          <Label htmlFor="firstAdminUsername">Username</Label>
          <Input id="firstAdminUsername" {...form.register("username")} />
          {err.username && <p className="text-sm text-destructive">{err.username.message}</p>}
        </div>
        <div>
          <Label htmlFor="firstAdminPin">PIN</Label>
          <Controller
            name="pin"
            control={form.control}
            render={({ field }) => <PinInput id="firstAdminPin" value={field.value} onChange={field.onChange} />}
          />
          {err.pin && <p className="text-sm text-destructive">{err.pin.message}</p>}
        </div>
        {submitError && <p className="text-sm text-destructive">{submitError}</p>}
        <Button type="submit" className="w-full" disabled={form.formState.isSubmitting}>
          Create admin account
        </Button>
      </form>
    </div>
  );
}
