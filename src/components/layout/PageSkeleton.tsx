import { Skeleton } from "@/components/ui/skeleton";

// Suspense fallback for the routed <Outlet /> in AppShell -- shown for the
// moment it takes a lazy-loaded page's chunk to arrive. Most pages here are
// a title + action button, a search/filter toolbar, and a data table, so
// this approximates that shape rather than a generic spinner.
export function PageSkeleton() {
  return (
    <div className="space-y-6" aria-hidden="true" role="presentation">
      <div className="flex items-center justify-between">
        <Skeleton className="h-7 w-40" />
        <Skeleton className="h-9 w-28" />
      </div>

      <div className="flex items-center gap-2">
        <Skeleton className="h-9 w-64" />
        <Skeleton className="h-9 w-24" />
        <Skeleton className="h-9 w-24" />
      </div>

      <div className="rounded-md border">
        <div className="flex items-center gap-4 border-b p-3">
          <Skeleton className="h-4 w-1/4" />
          <Skeleton className="h-4 w-1/6" />
          <Skeleton className="h-4 w-1/6" />
          <Skeleton className="h-4 w-1/6" />
          <Skeleton className="ml-auto h-4 w-16" />
        </div>
        {Array.from({ length: 7 }, (_, i) => (
          <div key={i} className="flex items-center gap-4 border-b p-3 last:border-b-0">
            <Skeleton className="h-4 w-1/4" style={{ animationDelay: `${i * 60}ms` }} />
            <Skeleton className="h-4 w-1/6" style={{ animationDelay: `${i * 60}ms` }} />
            <Skeleton className="h-4 w-1/6" style={{ animationDelay: `${i * 60}ms` }} />
            <Skeleton className="h-4 w-1/6" style={{ animationDelay: `${i * 60}ms` }} />
            <Skeleton className="ml-auto h-4 w-16" style={{ animationDelay: `${i * 60}ms` }} />
          </div>
        ))}
      </div>
    </div>
  );
}
