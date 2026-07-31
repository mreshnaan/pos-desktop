import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { useState } from "react";
import { ReceivePaymentDialog } from "./ReceivePaymentDialog";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/data/repositories/payments", async () => await import("@/data/repositories-tauri/payments"));
vi.mock("@/auth/AuthProvider", () => ({
  useAuth: () => ({ uid: "11111111-1111-1111-1111-111111111111" }),
}));

const customerA = {
  id: "aaaaaaaa-0000-0000-0000-000000000001",
  name: "Customer A",
  nameLower: "customer a",
  phone: "0770000001",
  type: "retail" as const,
  balanceCents: 10000,
  active: true,
};
const customerB = {
  ...customerA,
  id: "bbbbbbbb-0000-0000-0000-000000000002",
  name: "Customer B",
  nameLower: "customer b",
};

// Mirrors CustomersPage.tsx's real usage: the dialog is mounted once and
// reused across customers by toggling `open`/`customer`, never remounted.
function Harness() {
  const [paying, setPaying] = useState<typeof customerA | null>(null);
  return (
    <>
      <button onClick={() => setPaying(customerA)}>pay-A</button>
      <button onClick={() => setPaying(customerB)}>pay-B</button>
      <ReceivePaymentDialog open={!!paying} onClose={() => setPaying(null)} customer={paying} />
    </>
  );
}

describe("ReceivePaymentDialog", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it("does not carry a previous customer's payment amount into the next customer's dialog", async () => {
    render(<Harness />);

    fireEvent.click(screen.getByText("pay-A"));
    const amountInput = await screen.findByRole("textbox");
    fireEvent.change(amountInput, { target: { value: "50.00" } });
    fireEvent.click(screen.getByText("Record payment"));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(1));
    expect(invokeMock).toHaveBeenCalledWith("receive_payment", {
      customerId: customerA.id,
      amountCents: 5000,
      method: "cash",
      receivedBy: "11111111-1111-1111-1111-111111111111",
    });

    invokeMock.mockClear();
    await waitFor(() => expect(screen.queryByText("Record payment")).toBeNull());

    // Reopen for a DIFFERENT customer without typing anything new.
    fireEvent.click(screen.getByText("pay-B"));
    const reopenedInput = (await screen.findByRole("textbox")) as HTMLInputElement;
    expect(reopenedInput.value).toBe("");

    fireEvent.click(screen.getByText("Record payment"));
    // The Zod schema rejects amountCents <= 0, so a genuinely-reset form
    // must reject this submission rather than resubmit A's stale amount.
    await waitFor(() => expect(screen.getByText("Amount required")).toBeInTheDocument());
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
