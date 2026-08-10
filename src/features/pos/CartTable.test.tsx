import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { SaleLine } from "@/domain/sale";
import { CartTable } from "./CartTable";
import { useCartStore } from "./cartStore";

vi.mock("sonner", () => ({ toast: { error: vi.fn() } }));

function line(overrides: Partial<SaleLine> = {}): SaleLine {
  return {
    productId: "p1",
    name: "Rice 5kg",
    qty: 1,
    unitPriceCents: 1000,
    unitCostCents: 800,
    discount: null,
    ...overrides,
  };
}

describe("CartTable", () => {
  it("clamps a typed qty down to known stock and shows an error", async () => {
    const { toast } = await import("sonner");
    useCartStore.getState().clear();
    useCartStore.setState({ lines: [line()] });
    render(<CartTable lines={useCartStore.getState().lines} stockByProduct={{ p1: 5 }} />);

    fireEvent.change(screen.getByDisplayValue("1"), { target: { value: "9" } });

    expect(useCartStore.getState().lines[0].qty).toBe(5);
    expect(toast.error).toHaveBeenCalledWith("Rice 5kg: only 5 in stock");
  });

  it("does not clamp when the product's stock is unknown", () => {
    useCartStore.getState().clear();
    useCartStore.setState({ lines: [line()] });
    // No entry for "p1" -- unknown stock must not silently block editing.
    render(<CartTable lines={useCartStore.getState().lines} stockByProduct={{}} />);

    fireEvent.change(screen.getByDisplayValue("1"), { target: { value: "9" } });

    expect(useCartStore.getState().lines[0].qty).toBe(9);
  });

  it("allows a qty exactly at the stock boundary without clamping", () => {
    useCartStore.getState().clear();
    useCartStore.setState({ lines: [line()] });
    render(<CartTable lines={useCartStore.getState().lines} stockByProduct={{ p1: 5 }} />);

    fireEvent.change(screen.getByDisplayValue("1"), { target: { value: "5" } });

    expect(useCartStore.getState().lines[0].qty).toBe(5);
  });

  it("removes a line when its qty is cleared to 0 via the remove button", () => {
    useCartStore.getState().clear();
    useCartStore.setState({ lines: [line()] });
    render(<CartTable lines={useCartStore.getState().lines} stockByProduct={{ p1: 5 }} />);

    fireEvent.click(screen.getByRole("button", { name: "✕" }));

    expect(useCartStore.getState().lines).toHaveLength(0);
  });
});
