import { useEffect, useState, type ChangeEvent } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { settingsRepo } from "@/data/repositories/settings";
import { businessSettingsSchema, DEFAULT_BUSINESS, type BusinessSettings } from "@/data/schemas";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";

const LOGO_MAX_PX = 128;

/** Reads an image file, downscales it to fit within LOGO_MAX_PX on its longest edge (via an
 * offscreen canvas), and returns a data URL — keeps the settings doc small since there's no
 * server-side image processing in this Spark-tier project (no Cloud Functions). */
async function fileToDownscaledDataUrl(file: File, maxSize = LOGO_MAX_PX): Promise<string> {
  const rawDataUrl = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = () => reject(new Error("Could not read file"));
    reader.readAsDataURL(file);
  });
  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("Could not load image"));
    image.src = rawDataUrl;
  });
  const scale = Math.min(1, maxSize / Math.max(img.width, img.height));
  const w = Math.max(1, Math.round(img.width * scale));
  const h = Math.max(1, Math.round(img.height * scale));
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Canvas not supported");
  ctx.drawImage(img, 0, 0, w, h);
  return canvas.toDataURL("image/png");
}

export function BusinessTab() {
  const [settings, setSettings] = useState<BusinessSettings>(DEFAULT_BUSINESS);
  useEffect(() => settingsRepo.watchBusiness(setSettings), []);

  const form = useForm<BusinessSettings>({
    resolver: zodResolver(businessSettingsSchema),
    values: settings,
  });

  async function onLogoChange(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const dataUrl = await fileToDownscaledDataUrl(file);
      form.setValue("logoDataUrl", dataUrl, { shouldDirty: true });
    } catch {
      toast.error("Could not process that image");
    } finally {
      e.target.value = "";
    }
  }

  async function onSubmit(data: BusinessSettings) {
    try {
      await settingsRepo.saveBusiness(data);
      toast.success("Business settings saved");
    } catch {
      toast.error("Failed to save business settings");
    }
  }

  const logoDataUrl = form.watch("logoDataUrl");

  return (
    <form onSubmit={form.handleSubmit(onSubmit)} className="space-y-3">
      <div>
        <Label htmlFor="bizName">Business name</Label>
        <Input id="bizName" {...form.register("name")} />
        {form.formState.errors.name && (
          <p className="text-sm text-red-600">{form.formState.errors.name.message}</p>
        )}
      </div>
      <div>
        <Label htmlFor="bizAddress">Address</Label>
        <Input id="bizAddress" {...form.register("address")} />
      </div>
      <div>
        <Label htmlFor="bizPhone">Phone</Label>
        <Input id="bizPhone" {...form.register("phone")} />
      </div>
      <div>
        <Label htmlFor="bizFooter">Invoice footer note</Label>
        <Textarea id="bizFooter" {...form.register("footerNote")} />
      </div>
      <div>
        <Label htmlFor="bizLogo">Logo</Label>
        {logoDataUrl && (
          <img src={logoDataUrl} alt="Business logo" className="mb-2 h-16 w-16 object-contain" />
        )}
        <Input id="bizLogo" type="file" accept="image/*" onChange={onLogoChange} />
      </div>
      <Button type="submit" disabled={form.formState.isSubmitting}>
        Save
      </Button>
    </form>
  );
}
