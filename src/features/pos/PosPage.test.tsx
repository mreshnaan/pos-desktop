import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn() } }));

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
  {
    id: "p2",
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
    stockValueCents: 3 * 5000,
    active: true,
  },
];

vi.mock("@/data/repositories/products", () => ({
  productsRepo: {
    searchByName: vi
      .fn()
      .mockImplementation(async (prefix: string) =>
        products.filter((p) => p.name.toLowerCase().includes(prefix.toLowerCase())),
      ),
    getBySku: vi
      .fn()
      .mockImplementation(async (sku: string) => products.find((p) => p.sku === sku) ?? null),
    get: vi.fn().mockImplementation(async (id: string) => products.find((p) => p.id === id) ?? null),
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
const quote = {
  id: "q1",
  quoteNo: "QUO-260808-A001",
  type: "retail" as const,
  customerId: customer.id,
  customerName: customer.name,
  // Deliberately different from the product's current retailPriceCents
  // (110000) so the pre-fill test can prove the quoted price wins, not
  // today's catalog price.
  lines: [{ productId: "p1", name: "Rice 5kg", qty: 3, unitPriceCents: 95000, discount: null }],
  subtotalCents: 285000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 285000,
  status: "open" as const,
  expiresAt: "2026-09-01",
  createdBy: "u1",
  date: "2026-08-08",
};
// Quoted qty (100) beyond current stock (50) -- proves pre-fill warns too.
const lowStockQuote = { ...quote, id: "q2", lines: [{ ...quote.lines[0], qty: 100 }] };
const quotationGet = vi.fn().mockImplementation(async (id: string) => (id === "q2" ? lowStockQuote : quote));
const convertToSale = vi.fn().mockResolvedValue(undefined);
vi.mock("@/data/repositories/quotations", () => ({
  quotationsRepo: {
    get: (...a: unknown[]) => quotationGet(...a),
    convertToSale: (...a: unknown[]) => convertToSale(...a),
  },
}));
vi.mock("@/data/repositories/settings", () => ({
  useInvoicingSettings: () => ({
    template: "template1", prefix: "INV", taxEnabled: false, taxRatePct: 0, currency: "LKR",
  }),
  useBusinessSettings: () => ({ name: "My Shop" }),
}));
const commitSale = vi.fn().mockResolvedValue({ id: "s1", invoiceNo: "INV-260720-A001" });
const get = vi.fn().mockResolvedValue(null);
vi.mock("@/data/repositories/sales", () => ({
  salesRepo: { commitSale: (...a: unknown[]) => commitSale(...a), get: (...a: unknown[]) => get(...a) },
}));
vi.mock("@/auth/AuthProvider", () => ({ useAuth: () => ({ uid: "u1", isAdmin: false }) }));

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { toast } from "sonner";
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

  it("pre-fills the cart from a quotation when ?fromQuotation is present", async () => {
    useCartStore.getState().clear();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={["/pos?fromQuotation=q1"]}>
          <PosPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    expect(await screen.findByText("Rice 5kg")).toBeInTheDocument();
    expect(quotationGet).toHaveBeenCalledWith("q1");
    expect(useCartStore.getState().lines[0].qty).toBe(3);
    expect(useCartStore.getState().customer?.id).toBe("cust1");
    // The quoted price (95000), not the product's current catalog price
    // (110000) -- setCustomer's re-price pass must not clobber this.
    expect(useCartStore.getState().lines[0].unitPriceCents).toBe(95000);
  });

  it("warns when converting a quotation whose quoted qty now exceeds current stock", async () => {
    useCartStore.getState().clear();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={["/pos?fromQuotation=q2"]}>
          <PosPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    expect(await screen.findByText("Rice 5kg")).toBeInTheDocument();
    expect(toast.warning).toHaveBeenCalledWith("Rice 5kg: only 50 in stock");
  });

  it("caps additions at available stock: 3 in stock, 4th click is refused", async () => {
    useCartStore.getState().clear();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <PosPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    const search = screen.getByPlaceholderText(/scan barcode/i);
    for (let i = 0; i < 4; i++) {
      await user.type(search, "Coca");
      await user.click(await screen.findByRole("button", { name: /Coca Cola 500ml/ }));
    }

    expect(useCartStore.getState().lines.find((l) => l.productId === "p2")?.qty).toBe(3);
    expect(toast.error).toHaveBeenCalledWith("Coca Cola 500ml: only 3 in stock");
  });

  it("clamps a manually-typed cart qty down to available stock", async () => {
    useCartStore.getState().clear();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <PosPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    const search = screen.getByPlaceholderText(/scan barcode/i);
    await user.type(search, "Coca");
    await user.click(await screen.findByRole("button", { name: /Coca Cola 500ml/ }));

    const qtyInput = screen.getByDisplayValue("1");
    fireEvent.change(qtyInput, { target: { value: "9" } });

    expect(useCartStore.getState().lines.find((l) => l.productId === "p2")?.qty).toBe(3);
    expect(toast.error).toHaveBeenCalledWith("Coca Cola 500ml: only 3 in stock");
  });

  it("disables an out-of-stock product in the search results", async () => {
    products.push({
      id: "p3",
      name: "Sold Out Item",
      sku: "3000003",
      categoryId: "c",
      unit: "pcs",
      costPriceCents: 1000,
      retailPriceCents: 2000,
      wholesalePriceCents: 1500,
      currency: "LKR",
      stockQty: 0,
      lowStockThreshold: 1,
      stockValueCents: 0,
      active: true,
    });
    useCartStore.getState().clear();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <PosPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    const search = screen.getByPlaceholderText(/scan barcode/i);
    await user.type(search, "Sold Out");
    const option = await screen.findByRole("button", { name: /Sold Out Item/ });
    expect(option).toBeDisabled();
  });
});
