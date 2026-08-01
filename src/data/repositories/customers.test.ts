import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { customersRepo } from "./customers";

const rustRow = (overrides: Partial<Record<string, unknown>> = {}) => ({
  id: "c1", name: "Apex Stores", phone: "0771234567", email: null, address: null,
  type: "retail", balanceCents: 0, notes: null, active: true,
  updatedAt: "2026-01-01T00:00:00Z",
  ...overrides,
});

describe("customersRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("listPage calls list_customers with filters/after/pageSize and maps the response", async () => {
    invokeMock.mockResolvedValue([[rustRow()], "next-cursor-token"]);

    const page = await customersRepo.listPage({ type: "retail" }, undefined, 25);

    expect(invokeMock).toHaveBeenCalledWith("list_customers", {
      filters: { type: "retail", duesOnly: undefined },
      after: undefined,
      pageSize: 25,
    });
    expect(page.rows).toEqual([
      { id: "c1", name: "Apex Stores", nameLower: "apex stores", phone: "0771234567", email: undefined,
        address: undefined, type: "retail", balanceCents: 0, notes: undefined, active: true },
    ]);
    expect(page.cursor).toBe("next-cursor-token");
  });

  it("searchByName calls search_customers_by_name", async () => {
    invokeMock.mockResolvedValue([rustRow({ name: "Blue Traders" })]);

    const results = await customersRepo.searchByName("blue", 10);

    expect(invokeMock).toHaveBeenCalledWith("search_customers_by_name", { prefix: "blue", max: 10 });
    expect(results[0].name).toBe("Blue Traders");
  });

  it("listWithDues calls list_customers_with_dues", async () => {
    invokeMock.mockResolvedValue([rustRow({ balanceCents: 5000 })]);

    const results = await customersRepo.listWithDues(50);

    expect(invokeMock).toHaveBeenCalledWith("list_customers_with_dues", { max: 50 });
    expect(results[0].balanceCents).toBe(5000);
  });

  it("getTotalDues calls get_total_dues and returns the numeric total", async () => {
    invokeMock.mockResolvedValue(4200);
    const total = await customersRepo.getTotalDues();
    expect(total).toBe(4200);
  });

  it("save() with id=null calls create_customer and never sends balanceCents", async () => {
    invokeMock.mockResolvedValue(rustRow());

    await customersRepo.save(null, {
      name: "Apex Stores", phone: "0771234567", type: "retail", balanceCents: 999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("create_customer", {
      name: "Apex Stores", phone: "0771234567", email: undefined, address: undefined,
      type: "retail", notes: undefined,
    });
  });

  it("save() with an id calls update_customer, never sending balanceCents", async () => {
    invokeMock.mockResolvedValue(rustRow());

    await customersRepo.save("c1", {
      name: "Renamed", phone: "0771234567", type: "wholesale", balanceCents: 999, active: true,
    } as never);

    expect(invokeMock).toHaveBeenCalledWith("update_customer", {
      id: "c1", name: "Renamed", phone: "0771234567", email: undefined, address: undefined,
      type: "wholesale", notes: undefined, active: true,
    });
  });

  it("deactivate() calls deactivate_customer", async () => {
    invokeMock.mockResolvedValue(undefined);
    await customersRepo.deactivate("c1");
    expect(invokeMock).toHaveBeenCalledWith("deactivate_customer", { id: "c1" });
  });
});
