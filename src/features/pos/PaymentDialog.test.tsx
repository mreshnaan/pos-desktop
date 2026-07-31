import { describe, expect, it, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { PaymentDialog } from "./PaymentDialog";

// Mirrors PosPage.tsx's real usage: the dialog is mounted once for the whole
// POS session and reused across sales by toggling `open`, never remounted.
function Harness() {
  const [open, setOpen] = useState(true);
  return (
    <>
      <button onClick={() => setOpen(false)}>close</button>
      <button onClick={() => setOpen(true)}>reopen</button>
      <PaymentDialog
        open={open}
        onClose={() => setOpen(false)}
        grandTotalCents={110000}
        hasCustomer
        onConfirm={vi.fn()}
      />
    </>
  );
}

describe("PaymentDialog", () => {
  it("blocks a partial cash payment when no customer is selected", async () => {
    const user = userEvent.setup();
    render(
      <PaymentDialog
        open
        onClose={() => {}}
        grandTotalCents={110000}
        hasCustomer={false}
        onConfirm={vi.fn()}
      />,
    );

    await user.type(screen.getByLabelText(/amount tendered/i), "500");
    expect(screen.getByRole("button", { name: /complete sale/i })).toBeDisabled();
  });

  it("allows a partial cash payment once a customer is selected", async () => {
    const user = userEvent.setup();
    render(
      <PaymentDialog
        open
        onClose={() => {}}
        grandTotalCents={110000}
        hasCustomer
        onConfirm={vi.fn()}
      />,
    );

    await user.type(screen.getByLabelText(/amount tendered/i), "500");
    expect(screen.getByRole("button", { name: /complete sale/i })).toBeEnabled();
  });

  it("blocks a full cash payment when no customer is selected", async () => {
    const user = userEvent.setup();
    render(
      <PaymentDialog
        open
        onClose={() => {}}
        grandTotalCents={110000}
        hasCustomer={false}
        onConfirm={vi.fn()}
      />,
    );

    await user.type(screen.getByLabelText(/amount tendered/i), "1100");
    expect(screen.getByRole("button", { name: /complete sale/i })).toBeDisabled();
  });

  it("allows a full cash payment once a customer is selected", async () => {
    const user = userEvent.setup();
    render(
      <PaymentDialog
        open
        onClose={() => {}}
        grandTotalCents={110000}
        hasCustomer
        onConfirm={vi.fn()}
      />,
    );

    await user.type(screen.getByLabelText(/amount tendered/i), "1100");
    expect(screen.getByRole("button", { name: /complete sale/i })).toBeEnabled();
  });

  it("does not carry a previous sale's CREDIT method into the next sale's dialog", async () => {
    render(<Harness />);

    fireEvent.click(screen.getByRole("button", { name: "CREDIT" }));
    // Selected method uses the "default" Button variant (bg-primary);
    // unselected methods use "outline" (border-input) -- see the
    // `variant={method === m ? "default" : "outline"}` mapping in
    // PaymentDialog.tsx.
    expect(screen.getByRole("button", { name: "CREDIT" }).className).toMatch(/bg-primary/);
    // credit hides the tendered input entirely -- confirm that too, so the
    // next assertion (cash re-selected, input visible again) is meaningful.
    expect(screen.queryByLabelText(/amount tendered/i)).toBeNull();

    // Close without completing the sale (e.g. the cashier backs out), then
    // reopen for the NEXT sale -- exactly how PosPage.tsx reuses this dialog.
    fireEvent.click(screen.getByText("close"));
    fireEvent.click(screen.getByText("reopen"));

    await waitFor(() =>
      expect(screen.getByRole("button", { name: "CASH" }).className).toMatch(/bg-primary/),
    );
    expect(screen.getByRole("button", { name: "CREDIT" }).className).toMatch(/border-input/);
    const tenderedInput = screen.getByLabelText(/amount tendered/i) as HTMLInputElement;
    expect(tenderedInput.value).toBe("");
  });

  it("does not carry a previous sale's tendered amount into the next sale's dialog", async () => {
    render(<Harness />);

    await userEvent.setup().type(screen.getByLabelText(/amount tendered/i), "10000");
    expect((screen.getByLabelText(/amount tendered/i) as HTMLInputElement).value).toBe("10000");

    fireEvent.click(screen.getByText("close"));
    fireEvent.click(screen.getByText("reopen"));

    await waitFor(() => {
      const reopened = screen.getByLabelText(/amount tendered/i) as HTMLInputElement;
      expect(reopened.value).toBe("");
    });
  });
});
