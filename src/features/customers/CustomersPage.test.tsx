import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import CustomersPage from "./CustomersPage";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/data/repositories/customers", async () => await import("@/data/repositories-tauri/customers"));
vi.mock("@/data/repositories/payments", async () => await import("@/data/repositories-tauri/payments"));
vi.mock("@/data/repositories/ledger", async () => await import("@/data/repositories-tauri/ledger"));
vi.mock("@/auth/AuthProvider", () => ({
  useAuth: () => ({ uid: "11111111-1111-1111-1111-111111111111" }),
}));

const customerRow = {
  id: "aaaaaaaa-0000-0000-0000-000000000001",
  name: "Customer A",
  phone: "0770000001",
  email: null,
  address: null,
  type: "retail",
  balanceCents: 10000,
  notes: null,
  active: true,
  updatedAt: "2026-01-01T00:00:00Z",
};

function renderPage() {
  const qc = new QueryClient();
  render(
    <QueryClientProvider client={qc}>
      <CustomersPage />
    </QueryClientProvider>,
  );
}

describe("CustomersPage", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_customers") return Promise.resolve([[customerRow], null]);
      if (cmd === "list_ledger_for_customer") return Promise.resolve([[], null]);
      if (cmd === "receive_payment") return Promise.resolve(undefined);
      return Promise.resolve(undefined);
    });
  });

  // Regression test for the invalidate() helper only touching ["customers"]
  // and never ["ledger", customerId] -- a payment recorded while a
  // customer's Statement tab (StatementTab.tsx, keyed ["ledger", customerId])
  // is mounted left it showing pre-payment history/balance forever, since
  // nothing ever told react-query that ledger query was stale.
  it("re-fetches an already-open customer's ledger/statement after a payment is recorded for them", async () => {
    renderPage();

    // Open the detail dialog and switch to the Statement tab so its ledger
    // query is mounted (active) for this customer, the same way a cashier
    // would leave a customer's statement open while taking a payment.
    const user = userEvent.setup();
    await screen.findByText("Customer A");
    fireEvent.click(screen.getByText("View"));
    await user.click(await screen.findByText("Statement"));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "list_ledger_for_customer",
        expect.objectContaining({ customerId: customerRow.id }),
      ),
    );
    const ledgerCallsBefore = invokeMock.mock.calls.filter(
      (c) => c[0] === "list_ledger_for_customer",
    ).length;

    // Record a payment for the same customer. CustomersPage doesn't force
    // `viewing`/`paying` to be mutually exclusive, so both dialogs can be
    // open at once -- exactly what keeps the Statement tab's ledger query
    // active while the payment goes through.
    fireEvent.click(screen.getByText("Receive payment"));
    await waitFor(() =>
      expect(document.querySelector('input[inputmode="decimal"]')).not.toBeNull(),
    );
    const amountInput = document.querySelector('input[inputmode="decimal"]') as HTMLInputElement;
    fireEvent.change(amountInput, { target: { value: "25.00" } });
    fireEvent.click(screen.getByText("Record payment"));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "receive_payment",
        expect.objectContaining({ customerId: customerRow.id, amountCents: 2500 }),
      ),
    );

    // The still-mounted Statement tab's ledger query must be re-fetched, not
    // left showing pre-payment data.
    await waitFor(() => {
      const after = invokeMock.mock.calls.filter((c) => c[0] === "list_ledger_for_customer").length;
      expect(after).toBeGreaterThan(ledgerCallsBefore);
    });
  });
});
