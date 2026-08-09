import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { useState } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { CategoryFormDialog } from "./CategoryFormDialog";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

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
      <CategoryFormDialog open={open} onClose={() => setOpen(false)} editing={editing} categories={[]} />
    </>
  );
}

function renderHarness() {
  const qc = new QueryClient();
  render(
    <QueryClientProvider client={qc}>
      <Harness />
    </QueryClientProvider>,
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
    renderHarness();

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

  it("disables the parent picker when editing a category that has active children", async () => {
    const laptop: WithId<CategoryDoc> = {
      id: "cccccccc-0000-0000-0000-000000000010",
      name: "Laptop",
      sortOrder: 1,
      active: true,
      parentId: null,
    };
    const lenovo: WithId<CategoryDoc> = {
      id: "cccccccc-0000-0000-0000-000000000011",
      name: "Lenovo",
      sortOrder: 1,
      active: true,
      parentId: laptop.id,
    };
    render(
      <QueryClientProvider client={new QueryClient()}>
        <CategoryFormDialog open={true} onClose={vi.fn()} editing={laptop} categories={[laptop, lenovo]} />
      </QueryClientProvider>,
    );

    await screen.findByLabelText("Name");
    expect(screen.getByText("Not available — this category has sub-categories.")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).toBeNull();
  });
});
