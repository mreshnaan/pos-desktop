import { branding } from "@/config/branding";
import { cn } from "@/lib/utils";
import { useSidebar } from "@/components/ui/sidebar";

export function Logo({ className }: { className?: string }) {
  const { open } = useSidebar();
  return (
    <div className={cn("flex items-center gap-2 overflow-hidden", className)}>
      {branding.logo.type === "image" ? (
        <img src={branding.logo.src} alt={branding.appName} className="h-6 w-6 shrink-0 rounded" />
      ) : (
        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-primary text-xs font-bold text-primary-foreground">
          {branding.appShortName}
        </span>
      )}
      {open && <span className="truncate text-sm font-semibold">{branding.appName}</span>}
    </div>
  );
}
