import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ProductFormDialog } from "./ProductFormDialog";
import type { CategoryDoc, ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

const categoryA: WithId<CategoryDoc> = {
  id: "cccccccc-0000-0000-0000-000000000001",
  name: "Grocery",
  sortOrder: 0,
  active: true,
  parentId: null,
};

const categoryB: WithId<CategoryDoc> = {
  id: "cccccccc-0000-0000-0000-000000000002",
  name: "Hardware",
  sortOrder: 1,
  active: true,
  parentId: null,
};

const productA: WithId<ProductDoc> = {
  id: "aaaaaaaa-0000-0000-0000-000000000001",
  name: "Product A",
  nameLower: "product a",
  sku: "SKU-A",
  categoryId: categoryA.id,
  unit: "pcs",
  costPriceCents: 100,
  retailPriceCents: 200,
  wholesalePriceCents: 150,
  currency: "LKR",
  stockQty: 20,
  lowStockThreshold: 5,
  stockValueCents: 2000,
  active: true,
};

// Mirrors ProductsPage.tsx's real usage: the dialog is mounted once and
// reused across "new"/"edit X" openings by toggling `open`/`editing`, never
// remounted.
function Harness({ categories = [categoryA, categoryB] }: { categories?: WithId<CategoryDoc>[] }) {
  const [editing, setEditing] = useState<WithId<ProductDoc> | null>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        onClick={() => {
          setEditing(null);
          setOpen(true);
        }}
      >
        new-product
      </button>
      <button
        onClick={() => {
          // A fresh object with the SAME values every time -- simulates a
          // refetch handing back a new-but-deep-equal object for the same
          // record, not the exact same reference.
          setEditing({ ...productA });
          setOpen(true);
        }}
      >
        edit-A
      </button>
      <ProductFormDialog open={open} onClose={() => setOpen(false)} editing={editing} categories={categories} />
    </>
  );
}

function renderHarness(categories?: WithId<CategoryDoc>[]) {
  const qc = new QueryClient();
  render(
    <QueryClientProvider client={qc}>
      <Harness categories={categories} />
    </QueryClientProvider>,
  );
}

describe("ProductFormDialog", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_remembered_user") return "11111111-1111-1111-1111-111111111111";
      if (cmd === "create_product" || cmd === "update_product") {
        return {
          id: productA.id,
          name: "Widget",
          sku: "SKU-NEW",
          categoryId: categoryA.id,
          unit: "pcs",
          costPriceCents: 0,
          retailPriceCents: 0,
          wholesalePriceCents: 0,
          stockQty: 0,
          lowStockThreshold: 0,
          stockValueCents: 0,
          active: true,
          updatedAt: new Date().toISOString(),
        };
      }
      return undefined;
    });
  });

  it("does not carry a previously-created product's name/sku into the next 'new product' dialog", async () => {
    const user = userEvent.setup();
    renderHarness();

    fireEvent.click(screen.getByText("new-product"));
    const nameInput = await screen.findByLabelText("Name");
    const skuInput = screen.getByLabelText("Barcode / SKU");
    fireEvent.change(nameInput, { target: { value: "Widget" } });
    fireEvent.change(skuInput, { target: { value: "SKU-NEW" } });
    // Category and Unit are both SearchCombobox triggers now (role="combobox"
    // each) -- Category renders first in the form.
    const [categoryCombobox] = screen.getAllByRole("combobox");
    await user.click(categoryCombobox);
    const listbox = await screen.findByRole("listbox");
    await user.click(within(listbox).getByText("Grocery"));

    fireEvent.click(screen.getByText("Save"));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "create_product",
        expect.objectContaining({ name: "Widget", sku: "SKU-NEW", categoryId: categoryA.id }),
      ),
    );

    invokeMock.mockClear();
    await waitFor(() => expect(screen.queryByText("Name")).toBeNull());

    // Reopen for "New product" again without typing anything new.
    fireEvent.click(screen.getByText("new-product"));
    const reopenedName = (await screen.findByLabelText("Name")) as HTMLInputElement;
    const reopenedSku = screen.getByLabelText("Barcode / SKU") as HTMLInputElement;
    expect(reopenedName.value).toBe("");
    expect(reopenedSku.value).toBe("");
    expect(screen.getByText("Pick category")).toBeInTheDocument();

    fireEvent.click(screen.getByText("Save"));
    // productSchema requires name/sku/categoryId -- a genuinely-reset form
    // must surface a validation error (not resubmit "Widget"/"SKU-NEW" as a
    // duplicate product).
    await waitFor(() => expect(document.querySelector(".text-red-600")).not.toBeNull());
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("discards an unsaved edit when the same product's dialog is reopened", async () => {
    renderHarness();

    fireEvent.click(screen.getByText("edit-A"));
    const nameInput = (await screen.findByLabelText("Name")) as HTMLInputElement;
    expect(nameInput.value).toBe("Product A");

    fireEvent.change(nameInput, { target: { value: "Wrong Name" } });
    expect(nameInput.value).toBe("Wrong Name");

    // Discard: close without saving (the dialog's own [X] close affordance).
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    // Reopen the SAME product (a fresh, deep-equal object -- as a refetch would).
    fireEvent.click(screen.getByText("edit-A"));
    const reopenedName = (await screen.findByLabelText("Name")) as HTMLInputElement;
    expect(reopenedName.value).toBe("Product A");
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("filters the category list by typing", async () => {
    const user = userEvent.setup();
    renderHarness();

    fireEvent.click(screen.getByText("new-product"));
    await screen.findByLabelText("Name");

    const [categoryCombobox] = screen.getAllByRole("combobox");
    await user.click(categoryCombobox);
    expect(within(await screen.findByRole("listbox")).getByText("Grocery")).toBeInTheDocument();
    expect(within(screen.getByRole("listbox")).getByText("Hardware")).toBeInTheDocument();

    await user.type(screen.getByPlaceholderText("Pick category"), "Hard");
    // useDebounced delays the search query by 300ms, and there's a brief
    // in-between render (query refetching, "Searching…" shown, neither item
    // present) -- both conditions must be checked in the SAME poll, not two
    // separate waitFor calls, or the assertion can land in that gap.
    await waitFor(() => {
      const listbox = screen.getByRole("listbox");
      expect(within(listbox).getByText("Hardware")).toBeInTheDocument();
      expect(within(listbox).queryByText("Grocery")).not.toBeInTheDocument();
    });

    await user.click(within(screen.getByRole("listbox")).getByText("Hardware"));
    expect(screen.getByText("Hardware")).toBeInTheDocument();
  });

  it("filters the unit list by typing and selects a unit", async () => {
    const user = userEvent.setup();
    renderHarness();

    fireEvent.click(screen.getByText("new-product"));
    await screen.findByLabelText("Name");

    const [, unitCombobox] = screen.getAllByRole("combobox");
    await user.click(unitCombobox);
    expect(within(await screen.findByRole("listbox")).getByText("pcs")).toBeInTheDocument();
    expect(within(screen.getByRole("listbox")).getByText("kg")).toBeInTheDocument();

    await user.type(screen.getByPlaceholderText("Pick unit"), "kg");
    await waitFor(() => {
      const listbox = screen.getByRole("listbox");
      expect(within(listbox).getByText("kg")).toBeInTheDocument();
      expect(within(listbox).queryByText("pcs")).not.toBeInTheDocument();
    });

    await user.click(within(screen.getByRole("listbox")).getByText("kg"));
    expect(screen.getByText("kg")).toBeInTheDocument();
  });

  it('labels a sub-category as "Parent / Child" in the category picker', async () => {
    const user = userEvent.setup();
    const subCategory: WithId<CategoryDoc> = {
      id: "cccccccc-0000-0000-0000-000000000003",
      name: "Screws",
      sortOrder: 0,
      active: true,
      parentId: categoryB.id,
    };
    renderHarness([categoryA, categoryB, subCategory]);

    fireEvent.click(screen.getByText("new-product"));
    await screen.findByLabelText("Name");

    const [categoryCombobox] = screen.getAllByRole("combobox");
    await user.click(categoryCombobox);
    const listbox = await screen.findByRole("listbox");

    expect(within(listbox).getByText("Hardware / Screws")).toBeInTheDocument();
  });
});
