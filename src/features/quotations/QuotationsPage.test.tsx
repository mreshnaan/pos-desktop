import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("@/data/repositories/quotations", () => ({
  quotationsRepo: {
    listPage: vi.fn().mockResolvedValue({
      rows: [
        {
          id: "q1", quoteNo: "QUO-260809-A001", type: "retail", customerName: "Ahmed Traders",
          lines: [], subtotalCents: 500, lineDiscountCents: 0, invoiceDiscountCents: 0,
          discountTotalCents: 0, taxCents: 0, grandTotalCents: 500, status: "open",
          expiresAt: "2099-01-01T00:00:00.000Z", createdBy: "u1", date: "2026-08-09T10:00:00.000Z",
        },
      ],
      cursor: null,
    }),
  },
}));
// Task 7 mounts QuotationFormDialog unconditionally (only its Dialog
// visibility, not the component itself, is gated by `open`), so it calls
// useAuth() on every render of this page regardless of formOpen.
vi.mock("@/auth/AuthProvider", () => ({ useAuth: () => ({ uid: "u1" }) }));

import QuotationsPage from "./QuotationsPage";

describe("QuotationsPage", () => {
  it("lists quotations with their quote number and status", async () => {
    const qc = new QueryClient();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <QuotationsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    expect(await screen.findByText("QUO-260809-A001")).toBeInTheDocument();
    expect(screen.getByText("Ahmed Traders")).toBeInTheDocument();
    expect(screen.getByText("Open")).toBeInTheDocument();
  });
});
