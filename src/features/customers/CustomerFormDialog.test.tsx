import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { useState } from "react";
import { CustomerFormDialog } from "./CustomerFormDialog";
import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/data/repositories/customers", async () => await import("@/data/repositories-tauri/customers"));

const customerA: WithId<CustomerDoc> = {
  id: "aaaaaaaa-0000-0000-0000-000000000001",
  name: "Alice",
  nameLower: "alice",
  phone: "0770000001",
  type: "retail",
  balanceCents: 0,
  active: true,
};

// Mirrors CustomersPage.tsx's real usage: the dialog is mounted once and
// reused across "new"/"edit X" openings by toggling `open`/`editing`, never
// remounted.
function Harness() {
  const [editing, setEditing] = useState<WithId<CustomerDoc> | null>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        onClick={() => {
          setEditing(null);
          setOpen(true);
        }}
      >
        new-customer
      </button>
      <button
        onClick={() => {
          // A fresh object with the SAME values every time -- simulates a
          // refetch handing back a new-but-deep-equal object for the same
          // record, not the exact same reference.
          setEditing({ ...customerA });
          setOpen(true);
        }}
      >
        edit-A
      </button>
      <CustomerFormDialog open={open} onClose={() => setOpen(false)} editing={editing} />
    </>
  );
}

describe("CustomerFormDialog", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue({
      id: customerA.id,
      name: customerA.name,
      phone: customerA.phone,
      email: null,
      address: null,
      type: customerA.type,
      balanceCents: customerA.balanceCents,
      notes: null,
      active: customerA.active,
    });
  });

  it("does not carry a previously-created customer's name into the next 'new customer' dialog", async () => {
    render(<Harness />);

    fireEvent.click(screen.getByText("new-customer"));
    const nameInput = await screen.findByLabelText("Name");
    const phoneInput = screen.getByLabelText("Phone");
    fireEvent.change(nameInput, { target: { value: "Carol" } });
    fireEvent.change(phoneInput, { target: { value: "0779999999" } });
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(1));
    expect(invokeMock).toHaveBeenCalledWith(
      "create_customer",
      expect.objectContaining({ name: "Carol", phone: "0779999999" }),
    );

    invokeMock.mockClear();
    await waitFor(() => expect(screen.queryByText("Name")).toBeNull());

    // Reopen for "New customer" again without typing anything new.
    fireEvent.click(screen.getByText("new-customer"));
    const reopenedName = (await screen.findByLabelText("Name")) as HTMLInputElement;
    const reopenedPhone = screen.getByLabelText("Phone") as HTMLInputElement;
    expect(reopenedName.value).toBe("");
    expect(reopenedPhone.value).toBe("");

    fireEvent.click(screen.getByText("Save"));
    // customerSchema requires name/phone -- a genuinely-reset form must
    // surface a validation error (not resubmit "Carol" as a duplicate).
    await waitFor(() => expect(document.querySelector(".text-red-600")).not.toBeNull());
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("discards an unsaved edit when the same customer's dialog is reopened", async () => {
    render(<Harness />);

    fireEvent.click(screen.getByText("edit-A"));
    const nameInput = (await screen.findByLabelText("Name")) as HTMLInputElement;
    expect(nameInput.value).toBe("Alice");

    fireEvent.change(nameInput, { target: { value: "Wrong Name" } });
    expect(nameInput.value).toBe("Wrong Name");

    // Discard: close without saving (the dialog's own [X] close affordance).
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    // Reopen the SAME customer (a fresh, deep-equal object -- as a refetch would).
    fireEvent.click(screen.getByText("edit-A"));
    const reopenedName = (await screen.findByLabelText("Name")) as HTMLInputElement;
    expect(reopenedName.value).toBe("Alice");
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
