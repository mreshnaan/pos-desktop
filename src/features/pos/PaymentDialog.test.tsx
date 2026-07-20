import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { PaymentDialog } from "./PaymentDialog";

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
});
