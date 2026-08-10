import { useEffect, useRef } from "react";
import { flexRender, getCoreRowModel, useReactTable, type ColumnDef } from "@tanstack/react-table";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";

export function DataTable<T>({
  columns,
  data,
  onEndReached,
  loadingMore,
}: {
  columns: ColumnDef<T, any>[];
  data: T[];
  onEndReached?: () => void;
  loadingMore?: boolean;
}) {
  const table = useReactTable({ data, columns, getCoreRowModel: getCoreRowModel() });
  const sentinel = useRef<HTMLDivElement>(null);
  const onEndReachedRef = useRef(onEndReached);
  onEndReachedRef.current = onEndReached;

  useEffect(() => {
    if (!sentinel.current) return;
    const obs = new IntersectionObserver((es) => {
      if (es[0].isIntersecting) onEndReachedRef.current?.();
    });
    obs.observe(sentinel.current);
    return () => obs.disconnect();
  }, []);

  return (
    <div>
      <Table>
        <TableHeader>
          {table.getHeaderGroups().map((hg) => (
            <TableRow key={hg.id}>
              {hg.headers.map((h) => (
                <TableHead key={h.id}>
                  {h.isPlaceholder ? null : flexRender(h.column.columnDef.header, h.getContext())}
                </TableHead>
              ))}
            </TableRow>
          ))}
        </TableHeader>
        <TableBody>
          {table.getRowModel().rows.map((row) => (
            <TableRow key={row.id}>
              {row.getVisibleCells().map((cell) => (
                <TableCell key={cell.id}>
                  {flexRender(cell.column.columnDef.cell, cell.getContext())}
                </TableCell>
              ))}
            </TableRow>
          ))}
          {data.length === 0 && (
            <TableRow>
              <TableCell colSpan={columns.length} className="py-8 text-center text-muted-foreground">
                No records
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
      <div ref={sentinel} />
      {loadingMore && <p className="py-2 text-center text-sm text-muted-foreground">Loading more…</p>}
    </div>
  );
}
