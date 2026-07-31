import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { useState } from "react";
import { CategoryFormDialog } from "./CategoryFormDialog";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/data/repositories/categories", async () => await import("@/data/repositories-tauri/categories"));

// Mirrors CategoriesPage.tsx's real usage: the dialog is mounted once and
// reused across "new category" openings by toggling `open`/`editing`, never
// remounted.
function Harness() {
  const [editing, setEditing] = useState<WithId<CategoryDoc> | null>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        onClick={() => {
          setEditing(null);
          setOpen(true);
        }}
      >
        new-category
      </button>
      <CategoryFormDialog open={open} onClose={() => setOpen(false)} editing={editing} />
    </>
  );
}

describe("CategoryFormDialog", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_categories") return Promise.resolve([]);
      return Promise.resolve({
        id: "cccccccc-0000-0000-0000-000000000001",
        name: "Beverages",
        sortOrder: 1,
        active: true,
      });
    });
  });

  it("does not carry a previously-created category's name into the next 'new category' dialog", async () => {
    render(<Harness />);

    fireEvent.click(screen.getByText("new-category"));
    const nameInput = (await screen.findByLabelText("Name")) as HTMLInputElement;
    fireEvent.change(nameInput, { target: { value: "Beverages" } });
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "create_category",
        expect.objectContaining({ name: "Beverages" }),
      ),
    );

    invokeMock.mockClear();
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    // Reopen for "New category" again without typing anything new.
    fireEvent.click(screen.getByText("new-category"));
    const reopenedName = (await screen.findByLabelText("Name")) as HTMLInputElement;
    expect(reopenedName.value).toBe("");

    fireEvent.click(screen.getByText("Save"));
    // categorySchema requires name -- a genuinely-reset form must surface a
    // validation error rather than resubmit "Beverages" as a duplicate.
    await waitFor(() => expect(document.querySelector(".text-red-600")).not.toBeNull());
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
