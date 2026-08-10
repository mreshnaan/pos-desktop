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
  it("does not recreate the observer on a re-render, and always calls the latest onEndReached", () => {
    let observerCount = 0;
    let trigger: (e: { isIntersecting: boolean }[]) => void = () => {};
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(f: typeof trigger) {
          observerCount++;
          trigger = f;
        }
        observe() {}
        disconnect() {}
      },
    );
    const first = vi.fn();
    const second = vi.fn();
    const { rerender } = render(<DataTable columns={columns} data={[]} onEndReached={first} />);
    // A fresh inline callback identity, as every real caller passes on each render.
    rerender(<DataTable columns={columns} data={[]} onEndReached={second} />);
    expect(observerCount).toBe(1);
    trigger([{ isIntersecting: true }]);
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledTimes(1);
    vi.unstubAllGlobals();
  });
});
