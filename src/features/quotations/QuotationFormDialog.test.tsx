import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const createMock = vi.fn().mockResolvedValue({ id: "q1", quoteNo: "QUO-260809-A001" });
vi.mock("@/data/repositories/quotations", () => ({ quotationsRepo: { create: (...a: unknown[]) => createMock(...a) } }));
vi.mock("@/data/repositories/settings", () => ({
  settingsRepo: {
    watchInvoicing: (cb: (s: unknown) => void) => {
      cb({ quotePrefix: "QUO", quoteValidityDays: 14 });
      return () => {};
    },
  },
}));
vi.mock("@/auth/AuthProvider", () => ({ useAuth: () => ({ uid: "u1" }) }));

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
});
