import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { productsRepo } from "./products";

const rustRow = (overrides: Partial<Record<string, unknown>> = {}) => ({
  id: "p1", name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
  costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
  stockQty: 10, lowStockThreshold: 2, stockValueCents: 1000, active: true,
  updatedAt: "2026-01-01T00:00:00Z",
  ...overrides,
});

describe("productsRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("listPage calls list_products with filters/after/pageSize and maps the response", async () => {
    invokeMock.mockResolvedValue([[rustRow()], "next-cursor-token"]);

    const page = await productsRepo.listPage({ categoryId: "c1" }, undefined, 25);

    expect(invokeMock).toHaveBeenCalledWith("list_products", {
      filters: { categoryId: "c1", maxStock: undefined },
      after: undefined,
      pageSize: 25,
    });
    expect(page.rows).toEqual([
      { id: "p1", name: "Widget", nameLower: "widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
        costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
        stockQty: 10, lowStockThreshold: 2, stockValueCents: 1000, active: true,
        currency: "LKR" },
    ]);
    expect(page.cursor).toBe("next-cursor-token");
  });

  it("searchByName calls search_products_by_name", async () => {
    invokeMock.mockResolvedValue([rustRow({ name: "Blue Widget" })]);

    const results = await productsRepo.searchByName("blue", 10);

    expect(invokeMock).toHaveBeenCalledWith("search_products_by_name", { prefix: "blue", max: 10 });
    expect(results[0].name).toBe("Blue Widget");
  });

  it("iterateAll pages through list_products until the cursor runs out (consumed by ReportsPage.tsx)", async () => {
    invokeMock
      .mockResolvedValueOnce([[rustRow({ id: "p1" })], "cursor-1"])
      .mockResolvedValueOnce([[rustRow({ id: "p2" })], null]);

    const all = await productsRepo.iterateAll(1);

    expect(all.map((row) => row.id)).toEqual(["p1", "p2"]);
    expect(invokeMock).toHaveBeenNthCalledWith(1, "list_products", {
      filters: { categoryId: undefined, maxStock: undefined },
      after: undefined,
      pageSize: 1,
    });
    expect(invokeMock).toHaveBeenNthCalledWith(2, "list_products", {
      filters: { categoryId: undefined, maxStock: undefined },
      after: "cursor-1",
      pageSize: 1,
    });
  });

  it("getBySku calls get_product_by_sku and returns null when not found", async () => {
    invokeMock.mockResolvedValue(null);

    const result = await productsRepo.getBySku("NOPE");

    expect(invokeMock).toHaveBeenCalledWith("get_product_by_sku", { sku: "NOPE" });
    expect(result).toBeNull();
  });

  it("save() accepts a real RHF-resolver-shaped payload (no nameLower, no stockValueCents) without throwing", async () => {
    // Mirrors exactly what ProductFormDialog.tsx's form actually produces:
    // its resolver is `productSchema.omit({ nameLower: true, stockValueCents:
    // true })`, so neither field is ever present in a real caller's `data`.
    // Regression test for final-review CRITICAL FIX 1: productSchema.parse()
    // requires a non-optional `stockValueCents`, and save() never supplied
    // it, so this call used to throw a ZodError unconditionally.
    invokeMock.mockResolvedValue(rustRow());
    const formData = {
      name: "Widget",
      sku: "SKU-1",
      categoryId: "c1",
      unit: "pcs",
      costPriceCents: 100,
      retailPriceCents: 200,
      wholesalePriceCents: 150,
      currency: "LKR" as const,
      stockQty: 10,
      lowStockThreshold: 2,
      active: true,
    };

    await expect(productsRepo.save(null, formData as never)).resolves.toBe("p1");
  });

  it("save() with id=null calls create_product with initialStockQty/createdBy, but never stockValueCents", async () => {
    // Regression test for final-review IMPORTANT FIX 4: the "Opening stock"
    // input on ProductFormDialog.tsx's create form used to be silently
    // discarded -- create_product's stock_qty was hardcoded to 0 server-side
    // and this call never even sent stockQty. This asserts a nonzero
    // stockQty is now forwarded as initialStockQty, alongside createdBy
    // resolved from the local-SQLite-backed get_remembered_user command (see
    // resolveCreatedByForOpeningStock in products.ts).
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_remembered_user") return Promise.resolve("user-42");
      return Promise.resolve(rustRow());
    });

    await productsRepo.save(null, {
      name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      stockQty: 20, lowStockThreshold: 2, stockValueCents: 999999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("create_product", {
      name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150, lowStockThreshold: 2,
      initialStockQty: 20, createdBy: "user-42",
    });
  });

  it("save() with id=null and no remembered user still creates a zero-opening-stock product (placeholder createdBy never matters)", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_remembered_user") return Promise.resolve(null);
      return Promise.resolve(rustRow());
    });

    await productsRepo.save(null, {
      name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      stockQty: 0, lowStockThreshold: 2, stockValueCents: 0, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("create_product", {
      name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150, lowStockThreshold: 2,
      initialStockQty: 0, createdBy: "",
    });
  });

  it("save() with id=null and no remembered user throws instead of fabricating an audit id when opening stock is nonzero", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_remembered_user") return Promise.resolve(null);
      return Promise.resolve(rustRow());
    });

    await expect(
      productsRepo.save(null, {
        name: "Widget", sku: "SKU-1", categoryId: "c1", unit: "pcs",
        costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
        stockQty: 20, lowStockThreshold: 2, stockValueCents: 2000, active: true,
      } as never),
    ).rejects.toThrow(/signed-in user/);
    expect(invokeMock).not.toHaveBeenCalledWith("create_product", expect.anything());
  });

  it("save() with an id calls update_product, never sending stock fields", async () => {
    invokeMock.mockResolvedValue(rustRow());

    await productsRepo.save("p1", {
      name: "Renamed", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      stockQty: 999, lowStockThreshold: 2, stockValueCents: 999999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("update_product", {
      id: "p1", name: "Renamed", sku: "SKU-1", categoryId: "c1", unit: "pcs",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      lowStockThreshold: 2, active: true,
    });
  });

  it("deactivate() calls deactivate_product", async () => {
    invokeMock.mockResolvedValue(undefined);
    await productsRepo.deactivate("p1");
    expect(invokeMock).toHaveBeenCalledWith("deactivate_product", { id: "p1" });
  });

  it("adjustStock() calls adjust_stock with the same 4 parameters the feature UI already passes", async () => {
    invokeMock.mockResolvedValue(undefined);
    await productsRepo.adjustStock("p1", -3, "Damaged", "user-1");
    expect(invokeMock).toHaveBeenCalledWith("adjust_stock", {
      productId: "p1", qtyDelta: -3, note: "Damaged", by: "user-1",
    });
  });

  // Fractional stock support (closing final-review Finding 5): qtyDelta must
  // reach adjust_stock exactly as given -- no Math.round/parseInt/bitwise
  // truncation -- since a weight-based unit (e.g. "kg") adjustment like
  // "-2.5" must stay "-2.5", not collapse to "-2" or "-3".
  it("adjustStock() forwards a fractional qtyDelta without rounding it", async () => {
    invokeMock.mockResolvedValue(undefined);
    await productsRepo.adjustStock("p1", -2.5, "Spoilage", "user-1");
    expect(invokeMock).toHaveBeenCalledWith("adjust_stock", {
      productId: "p1", qtyDelta: -2.5, note: "Spoilage", by: "user-1",
    });
  });

  // Fractional stock support: a create's opening stock and its low-stock
  // threshold must both survive save() -> create_product untouched. Only
  // stockValueCents (money, cents) is ever rounded by save() -- stockQty and
  // lowStockThreshold are quantities and must pass through exactly.
  it("save() with id=null forwards a fractional initialStockQty/lowStockThreshold without rounding", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_remembered_user") return Promise.resolve("user-42");
      return Promise.resolve(rustRow());
    });

    await productsRepo.save(null, {
      name: "Rice (kg)", sku: "SKU-KG", categoryId: "c1", unit: "kg",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150,
      stockQty: 10.25, lowStockThreshold: 1.5, stockValueCents: 999999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("create_product", {
      name: "Rice (kg)", sku: "SKU-KG", categoryId: "c1", unit: "kg",
      costPriceCents: 100, retailPriceCents: 200, wholesalePriceCents: 150, lowStockThreshold: 1.5,
      initialStockQty: 10.25, createdBy: "user-42",
    });
  });

  it("getTotalStockValue() calls invoke and returns the numeric total", async () => {
    invokeMock.mockResolvedValue(4200);
    const total = await productsRepo.getTotalStockValue();
    expect(total).toBe(4200);
  });
});
