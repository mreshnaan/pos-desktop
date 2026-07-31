import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { useState } from "react";
import { StockAdjustDialog } from "./StockAdjustDialog";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/data/repositories/products", async () => await import("@/data/repositories-tauri/products"));
vi.mock("@/auth/AuthProvider", () => ({
  useAuth: () => ({ uid: "11111111-1111-1111-1111-111111111111" }),
}));

const productA = {
  id: "aaaaaaaa-0000-0000-0000-000000000001",
  name: "Product A",
  nameLower: "product a",
  sku: "SKU-A",
  categoryId: "cccccccc-0000-0000-0000-000000000001",
  unit: "pcs",
  costPriceCents: 100,
  retailPriceCents: 200,
  wholesalePriceCents: 150,
  currency: "LKR" as const,
  stockQty: 20,
  lowStockThreshold: 5,
  stockValueCents: 2000,
  active: true,
};
const productB = {
  ...productA,
  id: "bbbbbbbb-0000-0000-0000-000000000002",
  name: "Product B",
  nameLower: "product b",
  sku: "SKU-B",
  stockQty: 50,
};

// Mirrors ProductsPage.tsx's real usage: the dialog is mounted once and
// reused across products by toggling `open`/`product`, never remounted.
function Harness() {
  const [adjusting, setAdjusting] = useState<typeof productA | null>(null);
  return (
    <>
      <button onClick={() => setAdjusting(productA)}>adjust-A</button>
      <button onClick={() => setAdjusting(productB)}>adjust-B</button>
      <StockAdjustDialog
        open={!!adjusting}
        onClose={() => setAdjusting(null)}
        product={adjusting}
      />
    </>
  );
}

describe("StockAdjustDialog", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it("does not carry a previous product's qtyDelta/note into the next product's dialog", async () => {
    render(<Harness />);

    fireEvent.click(screen.getByText("adjust-A"));
    const qtyInput = await screen.findByLabelText("Change (+/−)");
    const noteInput = screen.getByLabelText("Reason");
    fireEvent.change(qtyInput, { target: { value: "-7" } });
    fireEvent.change(noteInput, { target: { value: "damaged" } });
    fireEvent.click(screen.getByText("Apply"));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(1));
    expect(invokeMock).toHaveBeenCalledWith("adjust_stock", {
      productId: productA.id,
      qtyDelta: -7,
      note: "damaged",
      by: "11111111-1111-1111-1111-111111111111",
    });

    invokeMock.mockClear();
    await waitFor(() => expect(screen.queryByText("Apply")).toBeNull());

    // Reopen for a DIFFERENT product without typing anything new.
    fireEvent.click(screen.getByText("adjust-B"));
    const reopenedQty = (await screen.findByLabelText("Change (+/−)")) as HTMLInputElement;
    const reopenedNote = screen.getByLabelText("Reason") as HTMLInputElement;
    expect(reopenedQty.value).toBe("0");
    expect(reopenedNote.value).toBe("");

    fireEvent.click(screen.getByText("Apply"));
    // The Zod schema rejects qtyDelta === 0, so a genuinely-reset form must
    // reject this submission rather than resubmit A's stale -7/"damaged"
    // against Product B.
    await waitFor(() => expect(screen.getByText("Cannot be zero")).toBeInTheDocument());
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
