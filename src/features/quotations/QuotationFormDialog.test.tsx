import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const createMock = vi.fn().mockResolvedValue({ id: "q1", quoteNo: "QUO-260809-A001" });
vi.mock("@/data/repositories/quotations", () => ({ quotationsRepo: { create: (...a: unknown[]) => createMock(...a) } }));
vi.mock("@/data/repositories/settings", () => ({
  useInvoicingSettings: () => ({ quotePrefix: "QUO", quoteValidityDays: 14 }),
}));
vi.mock("@/auth/AuthProvider", () => ({ useAuth: () => ({ uid: "u1" }) }));
const { lowStockProduct } = vi.hoisted(() => ({
  lowStockProduct: {
    id: "p1",
    name: "Coca Cola 500ml",
    sku: "2000002",
    categoryId: "c",
    unit: "pcs",
    costPriceCents: 5000,
    retailPriceCents: 8000,
    wholesalePriceCents: 7000,
    currency: "LKR",
    stockQty: 3,
    lowStockThreshold: 1,
    stockValueCents: 15000,
    active: true,
  },
}));
vi.mock("@/data/repositories/products", () => ({
  productsRepo: { searchByName: vi.fn().mockResolvedValue([lowStockProduct]) },
}));

import { QuotationFormDialog } from "./QuotationFormDialog";

// SearchCombobox (rendered for the Customer field once the dialog is open)
// calls useQuery internally, which needs a QueryClientProvider ancestor --
// mirrors PurchaseFormDialog.test.tsx's renderHarness wrapping.
function renderDialog() {
  const qc = new QueryClient();
  render(
    <QueryClientProvider client={qc}>
      <QuotationFormDialog open onClose={() => {}} onSaved={() => {}} />
    </QueryClientProvider>,
  );
}

describe("QuotationFormDialog", () => {
  it("disables Save while there are no lines", () => {
    renderDialog();
    expect(screen.getByRole("button", { name: "Save quotation" })).toBeDisabled();
  });

  it("defaults the expiry date from quoteValidityDays", () => {
    renderDialog();
    const input = screen.getByLabelText("Valid until") as HTMLInputElement;
    expect(input.value).not.toBe("");
  });

  // Regression: a just-added line starts at qty 0, and computeTotals throws
  // on qty <= 0 -- the total must filter those out before computing.
  it("does not crash when a line is added with qty still 0", async () => {
    const user = userEvent.setup();
    renderDialog();
    await user.click(screen.getByRole("button", { name: "+ Add line" }));
    expect(screen.getByRole("button", { name: "Save quotation" })).toBeInTheDocument();
  });

  // Quotations never enforce stock -- this is an informational nudge only.
  it("shows an inline warning (but stays saveable) when a quoted qty exceeds current stock", async () => {
    const user = userEvent.setup();
    renderDialog();
    await user.click(screen.getByRole("button", { name: "+ Add line" }));
    await user.click(screen.getAllByRole("combobox").at(-1)!);
    await user.click(await screen.findByText("Coca Cola 500ml"));

    const qtyInput = screen.getByPlaceholderText("Qty");
    await user.clear(qtyInput);
    await user.type(qtyInput, "5");

    expect(
      await screen.findByText("Only 3 of Coca Cola 500ml in stock — quoting more than available."),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save quotation" })).not.toBeDisabled();
  });
});
