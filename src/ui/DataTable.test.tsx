import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "./DataTable";

interface Row {
  id: string;
  name: string;
}
const columns: ColumnDef<Row, any>[] = [{ accessorKey: "name", header: "Name" }];

describe("DataTable", () => {
  it("renders rows and an empty state", () => {
    const { rerender } = render(<DataTable columns={columns} data={[{ id: "1", name: "Rice" }]} />);
    expect(screen.getByText("Rice")).toBeInTheDocument();
    rerender(<DataTable columns={columns} data={[]} />);
    expect(screen.getByText("No records")).toBeInTheDocument();
  });
  it("calls onEndReached when sentinel intersects", () => {
    const cb = vi.fn();
    let trigger: (e: { isIntersecting: boolean }[]) => void = () => {};
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(f: typeof trigger) {
          trigger = f;
        }
        observe() {
          trigger([{ isIntersecting: true }]);
        }
        disconnect() {}
      },
    );
    render(<DataTable columns={columns} data={[]} onEndReached={cb} />);
    expect(cb).toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
