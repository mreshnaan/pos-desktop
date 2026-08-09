import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";

const products = [
  {
    id: "p1",
    name: "Rice 5kg",
    sku: "1000001",
    categoryId: "c",
    unit: "pcs",
    costPriceCents: 90000,
    retailPriceCents: 110000,
    wholesalePriceCents: 100000,
    currency: "LKR",
    stockQty: 50,
    lowStockThreshold: 5,
    stockValueCents: 50 * 90000,
    active: true,
  },
];

vi.mock("@/data/repositories/products", () => ({
  productsRepo: {
    searchByName: vi.fn().mockResolvedValue([]),
    getBySku: vi
      .fn()
      .mockImplementation(async (sku: string) => products.find((p) => p.sku === sku) ?? null),
  },
}));
const customer = {
  id: "cust1",
  name: "Jane Doe",
  nameLower: "jane doe",
  phone: "0771234567",
  type: "retail" as const,
  balanceCents: 0,
  active: true,
};

vi.mock("@/data/repositories/customers", () => ({
  customersRepo: { searchByName: vi.fn().mockImplementation(async () => [customer]) },
}));
vi.mock("@/data/repositories/settings", () => ({
  settingsRepo: {
    watchInvoicing: (cb: (s: unknown) => void) => {
      cb({ template: "template1", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR" });
      return () => {};
    },
    watchBusiness: (cb: (s: unknown) => void) => {
      cb({ name: "My Shop" });
      return () => {};
    },
  },
}));
const commitSale = vi.fn().mockResolvedValue({ id: "s1", invoiceNo: "INV-260720-A001" });
const get = vi.fn().mockResolvedValue(null);
vi.mock("@/data/repositories/sales", () => ({
  salesRepo: { commitSale: (...a: unknown[]) => commitSale(...a), get: (...a: unknown[]) => get(...a) },
}));
vi.mock("@/auth/AuthProvider", () => ({ useAuth: () => ({ uid: "u1", isAdmin: false }) }));

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import PosPage from "./PosPage";
import { useCartStore } from "./cartStore";

const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });

describe("PosPage", () => {
  it("scan by barcode adds to cart and completes a cash sale", async () => {
    useCartStore.getState().clear();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <PosPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    await user.type(screen.getByPlaceholderText(/scan barcode/i), "1000001{Enter}");
    expect(screen.getByText("Rice 5kg")).toBeInTheDocument();
    expect(screen.getAllByText("Rs 1,100.00").length).toBeGreaterThan(0);

    // A customer is required for every sale, regardless of payment method.
    await user.click(screen.getByRole("combobox"));
    await user.click(await screen.findByText("Jane Doe (retail)"));

    await user.click(screen.getByRole("button", { name: /pay/i }));
    await user.type(
      screen.getByLabelText(/amount tendered/i) ?? screen.getByRole("textbox"),
      "1200",
    );
    expect(screen.getByText("Rs 100.00")).toBeInTheDocument(); // change
    await user.click(screen.getByRole("button", { name: /complete sale/i }));
    expect(commitSale).toHaveBeenCalledOnce();
  });
});
