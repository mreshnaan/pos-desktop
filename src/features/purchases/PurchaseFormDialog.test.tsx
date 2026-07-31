import { describe, it, expect, vi, beforeEach, beforeAll } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { PurchaseFormDialog } from "./PurchaseFormDialog";
import { suppliersRepo } from "@/data/repositories/suppliers";
import { purchasesRepo } from "@/data/repositories/purchases";

// jsdom has no pointer-capture/scrollIntoView APIs; the supplier/product
// SearchCombobox popovers touch them via userEvent's pointer event sequence
// (same polyfill ProductFormDialog.test.tsx installs for its Radix Select).
beforeAll(() => {
  Element.prototype.hasPointerCapture ??= () => false;
  Element.prototype.releasePointerCapture ??= () => {};
  Element.prototype.scrollIntoView ??= () => {};
});

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/auth/AuthProvider", () => ({
  useAuth: () => ({ uid: "11111111-1111-1111-1111-111111111111" }),
}));
// Purchases hasn't been built in the Tauri app yet, so there is no
// repositories-tauri/{purchases,suppliers}.ts to route these two through
// (unlike @/data/repositories/products below, which already has one) --
// stub them directly instead of importing the real Firestore-backed modules.
vi.mock("@/data/repositories/suppliers", () => ({ suppliersRepo: { searchByName: vi.fn() } }));
vi.mock("@/data/repositories/purchases", () => ({ purchasesRepo: { record: vi.fn() } }));
// Products IS built in Tauri, so route it the same way other dialog tests do.
vi.mock("@/data/repositories/products", async () => await import("@/data/repositories-tauri/products"));

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const supplierA = {
  id: "ssssssss-0000-0000-0000-000000000001",
  name: "Supplier A",
  nameLower: "supplier a",
  active: true,
};
const productRowA = {
  id: "pppppppp-0000-0000-0000-000000000001",
  name: "Product A",
  sku: "SKU-A",
  categoryId: "cccccccc-0000-0000-0000-000000000001",
  unit: "pcs",
  costPriceCents: 500,
  retailPriceCents: 900,
  wholesalePriceCents: 700,
  stockQty: 10,
  lowStockThreshold: 2,
  stockValueCents: 5000,
  active: true,
  updatedAt: new Date().toISOString(),
};

// Mirrors PurchasesPage.tsx's real usage: the dialog is mounted once and
// reused across "New purchase" openings by toggling `open`, never remounted.
function Harness() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>new-purchase</button>
      <PurchaseFormDialog open={open} onClose={() => setOpen(false)} onSaved={() => {}} />
    </>
  );
}

function renderHarness() {
  const qc = new QueryClient();
  render(
    <QueryClientProvider client={qc}>
      <Harness />
    </QueryClientProvider>,
  );
}

describe("PurchaseFormDialog", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "search_products_by_name") return [productRowA];
      return undefined;
    });
    vi.mocked(suppliersRepo.searchByName).mockReset();
    vi.mocked(suppliersRepo.searchByName).mockResolvedValue([supplierA]);
    vi.mocked(purchasesRepo.record).mockReset();
  });

  it("discards an abandoned draft (supplier + line) when 'New purchase' is reopened", async () => {
    const user = userEvent.setup();
    renderHarness();

    fireEvent.click(screen.getByText("new-purchase"));
    await screen.findByText("New purchase (stock-in)");

    // Pick a supplier.
    await user.click(screen.getByRole("combobox"));
    const supplierListbox = await screen.findByRole("listbox");
    await user.click(within(supplierListbox).getByText("Supplier A"));
    expect(screen.getByText("Supplier A")).toBeInTheDocument();

    // Add a line and pick a product on it.
    fireEvent.click(screen.getByText("+ Add line"));
    const comboboxesAfterLine = screen.getAllByRole("combobox");
    await user.click(comboboxesAfterLine[comboboxesAfterLine.length - 1]);
    const productListbox = await screen.findByRole("listbox");
    await user.click(within(productListbox).getByText("Product A"));

    const qtyInput = screen.getByPlaceholderText("Qty");
    fireEvent.change(qtyInput, { target: { value: "5" } });
    expect((qtyInput as HTMLInputElement).value).toBe("5");
    expect(screen.getByText("Product A")).toBeInTheDocument();

    // Abandon: close WITHOUT clicking "Record purchase" -- the dialog's [X]
    // close affordance routes through the same onOpenChange(false) -> onClose
    // path Escape/overlay-click use.
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByText("New purchase (stock-in)")).toBeNull());
    expect(purchasesRepo.record).not.toHaveBeenCalled();

    // Reopen "New purchase" -- the abandoned draft must not still be showing.
    fireEvent.click(screen.getByText("new-purchase"));
    await screen.findByText("New purchase (stock-in)");
    expect(screen.queryByText("Supplier A")).toBeNull();
    expect(screen.getByText("Search supplier…")).toBeInTheDocument();
    expect(screen.queryByPlaceholderText("Qty")).toBeNull();
    expect(screen.queryByText("Product A")).toBeNull();
    expect(screen.getByRole("button", { name: "Record purchase" })).toBeDisabled();
  });
});
