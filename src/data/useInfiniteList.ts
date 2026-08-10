import { useMemo } from "react";
import { useInfiniteQuery, type QueryKey } from "@tanstack/react-query";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

export function useInfiniteList<T>(key: QueryKey, fetcher: (after?: Cursor) => Promise<Page<T>>) {
  const q = useInfiniteQuery({
    queryKey: key,
    queryFn: ({ pageParam }) => fetcher(pageParam as Cursor),
    initialPageParam: undefined as Cursor,
    getNextPageParam: (last) => last.cursor ?? undefined,
    // App.tsx's QueryClient sets a global staleTime of 60s, so without this,
    // remounting a list page (e.g. navigating back to Customers after a
    // credit sale changed a balance elsewhere) serves up to a minute of
    // stale cached rows instead of the current data -- every consumer of
    // this hook is a list view that can be changed by an action taken on a
    // different page/screen, with no shared query-key to invalidate from
    // there. A remount is a fresh view of a list; it should never open on
    // a minute-old snapshot.
    refetchOnMount: "always",
  });
  const rows = useMemo<WithId<T>[]>(() => q.data?.pages.flatMap((p) => p.rows) ?? [], [q.data]);
  return { ...q, rows };
}
