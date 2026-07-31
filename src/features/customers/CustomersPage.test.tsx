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
    // query is mounted (active) for this customer -- see the NOTE below on
    // why keeping it mounted through the next step is test-only, not a real
    // user flow.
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

    // Record a payment for the same customer. `viewing`/`paying` aren't
    // forced mutually exclusive in CustomersPage.tsx's state, so this test
    // pries both dialogs open at once via fireEvent.click to keep the
    // Statement tab's ledger query mounted while the payment goes through.
    // NOTE: fireEvent.click bypasses pointer-events blocking, so this exact
    // "both dialogs open" state is NOT reachable by a real user -- Radix's
    // modal Dialog overlay makes the underlying "Receive payment" button
    // inert (and a real click, via userEvent, would fail/be blocked) while
    // the detail dialog is open. The genuinely reachable path for this same
    // bug is: open Statement tab -> close it -> record a payment -> reopen
    // the Statement tab within react-query's 60s staleTime window (see the
    // `staleTime: 60_000` default in src/app/router.tsx and
    // src/app-tauri/TauriApp.tsx) -- with no ["ledger"] invalidation, the
    // reopened tab would silently serve the stale pre-payment cache instead
    // of refetching. That path is covered by the next test below; this test
    // stays as a (less realistic, but still valid) direct regression guard
    // for the `invalidateQueries({ queryKey: ["ledger"] })` line itself.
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

  // The genuinely-reachable-by-a-real-user path for the same bug (see the
  // note in the test above): close the Statement tab entirely, record a
  // payment with no ledger query mounted at all, then reopen the Statement
  // tab well within react-query's staleTime window. This QueryClient mirrors
  // the real app's `staleTime: 60_000` default (src/app/router.tsx,
  // src/app-tauri/TauriApp.tsx) -- renderPage()'s bare `new QueryClient()`
  // defaults staleTime to 0, which would mask this bug by always refetching
  // on remount regardless of whether invalidate() does its job.
  it("shows fresh ledger data (not a stale cache) when Statement is reopened within staleTime after a payment", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { staleTime: 60_000 } } });
    render(
      <QueryClientProvider client={qc}>
        <CustomersPage />
      </QueryClientProvider>,
    );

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

    // Close the detail dialog entirely -- a real, unblocked user action.
    await user.click(screen.getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByText("Statement")).toBeNull());

    // Record a payment with no Statement tab mounted anywhere.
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

    // Reopen Statement well within the 60s staleTime window.
    fireEvent.click(screen.getByText("View"));
    await user.click(await screen.findByText("Statement"));
    await waitFor(() => {
      const after = invokeMock.mock.calls.filter((c) => c[0] === "list_ledger_for_customer").length;
      expect(after).toBeGreaterThan(ledgerCallsBefore);
    });
  });
});
