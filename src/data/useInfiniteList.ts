import { useInfiniteQuery, type QueryKey } from "@tanstack/react-query";
import type { Cursor, Page, WithId } from "@/data/repositories/helpers";

export function useInfiniteList<T>(key: QueryKey, fetcher: (after?: Cursor) => Promise<Page<T>>) {
  const q = useInfiniteQuery({
    queryKey: key,
    queryFn: ({ pageParam }) => fetcher(pageParam as Cursor),
    initialPageParam: undefined as Cursor,
    getNextPageParam: (last) => last.cursor ?? undefined,
  });
  const rows: WithId<T>[] = q.data?.pages.flatMap((p) => p.rows) ?? [];
  return { ...q, rows };
}
