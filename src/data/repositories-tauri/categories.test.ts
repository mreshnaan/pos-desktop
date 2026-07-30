import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { categoriesRepo } from "./categories";

describe("categoriesRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchAll calls list_categories and invokes the callback with the mapped rows", async () => {
    invokeMock.mockResolvedValue([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true, updatedAt: "2026-01-01T00:00:00Z" },
    ]);
    const cb = vi.fn();

    categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("list_categories");
    expect(cb).toHaveBeenCalledWith([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true },
    ]);
  });

  it("save() with id=null calls create_category and returns the new id", async () => {
    invokeMock.mockResolvedValue({ id: "new-id", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x" });

    const id = await categoriesRepo.save(null, { name: "Grocery", sortOrder: 2, active: true });

    expect(invokeMock).toHaveBeenCalledWith("create_category", { name: "Grocery", sortOrder: 2 });
    expect(id).toBe("new-id");
  });

  it("save() with an id calls update_category", async () => {
    invokeMock.mockResolvedValue({ id: "c1", name: "Renamed", sortOrder: 1, active: true, updatedAt: "x" });

    await categoriesRepo.save("c1", { name: "Renamed", sortOrder: 1, active: true });

    expect(invokeMock).toHaveBeenCalledWith("update_category", { id: "c1", name: "Renamed", sortOrder: 1, active: true });
  });

  it("save() rejects invalid data before calling invoke", async () => {
    await expect(categoriesRepo.save(null, { name: "", sortOrder: 1, active: true })).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("deactivate() calls deactivate_category", async () => {
    invokeMock.mockResolvedValue(undefined);

    await categoriesRepo.deactivate("c1");

    expect(invokeMock).toHaveBeenCalledWith("deactivate_category", { id: "c1" });
  });

  it("watchAll does not throw an unhandled rejection when list_categories fails", async () => {
    const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    invokeMock.mockRejectedValue(new Error("db unreachable"));
    const cb = vi.fn();

    categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).not.toHaveBeenCalled();
    expect(consoleErrorSpy).toHaveBeenCalled();
    consoleErrorSpy.mockRestore();
  });
});
