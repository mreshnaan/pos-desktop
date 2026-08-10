import { cn } from "@/lib/utils";

// bg-[length:...] + bg-[position] combined with the shimmer keyframe (tailwind.config.js)
// sweeps the lighter band across each block instead of a flat pulse -- reads closer to
// the loading states of table-heavy business apps (Linear, Salesforce, etc).
export function Skeleton({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        "animate-shimmer rounded-md bg-[linear-gradient(110deg,hsl(var(--muted))_8%,hsl(var(--muted-foreground)/0.16)_18%,hsl(var(--muted))_33%)] bg-[length:200%_100%]",
        className,
      )}
      {...props}
    />
  );
}
