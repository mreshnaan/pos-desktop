import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { categoriesRepo, orderCategoriesForDisplay } from "./categories";
import type { CategoryDoc } from "@/data/schemas";
import type { WithId } from "./helpers";

describe("categoriesRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchAll calls list_categories and invokes the callback with the mapped rows", async () => {
    invokeMock.mockResolvedValue([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true, updatedAt: "2026-01-01T00:00:00Z", parentId: null },
    ]);
    const cb = vi.fn();

    categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("list_categories");
    expect(cb).toHaveBeenCalledWith([
      { id: "c1", name: "Drinks", sortOrder: 1, active: true, parentId: null },
    ]);
  });

  it("save() with id=null calls create_category and returns the new id", async () => {
    invokeMock.mockResolvedValue({ id: "new-id", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x", parentId: null });

    const id = await categoriesRepo.save(null, { name: "Grocery", sortOrder: 2, active: true, parentId: null });

    expect(invokeMock).toHaveBeenCalledWith("create_category", { name: "Grocery", sortOrder: 2, parentId: null });
    expect(id).toBe("new-id");
  });

  it("save() with an id calls update_category", async () => {
    invokeMock.mockResolvedValue({ id: "c1", name: "Renamed", sortOrder: 1, active: true, updatedAt: "x", parentId: null });

    await categoriesRepo.save("c1", { name: "Renamed", sortOrder: 1, active: true, parentId: null });

    expect(invokeMock).toHaveBeenCalledWith("update_category", {
      id: "c1",
      name: "Renamed",
      sortOrder: 1,
      active: true,
      parentId: null,
    });
  });

  it("save() passes a non-null parentId through to create_category", async () => {
    invokeMock.mockResolvedValue({ id: "c2", name: "Lenovo", sortOrder: 1, active: true, updatedAt: "x", parentId: "p1" });

    await categoriesRepo.save(null, { name: "Lenovo", sortOrder: 1, active: true, parentId: "p1" });

    expect(invokeMock).toHaveBeenCalledWith("create_category", { name: "Lenovo", sortOrder: 1, parentId: "p1" });
  });

  it("save() rejects invalid data before calling invoke", async () => {
    await expect(
      categoriesRepo.save(null, { name: "", sortOrder: 1, active: true, parentId: null }),
    ).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("deactivate() calls deactivate_category", async () => {
    invokeMock.mockResolvedValue(undefined);

    await categoriesRepo.deactivate("c1");

    expect(invokeMock).toHaveBeenCalledWith("deactivate_category", { id: "c1" });
  });

  it("save() re-broadcasts fresh rows to a registered watchAll callback (list is not a one-shot fetch)", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_categories") {
        return Promise.resolve([
          { id: "c1", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x", parentId: null },
        ]);
      }
      if (cmd === "create_category") {
        return Promise.resolve({ id: "c1", name: "Grocery", sortOrder: 2, active: true, updatedAt: "x", parentId: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await categoriesRepo.save(null, { name: "Grocery", sortOrder: 2, active: true, parentId: null });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith([{ id: "c1", name: "Grocery", sortOrder: 2, active: true, parentId: null }]);
    unsubscribe();
  });

  it("deactivate() re-broadcasts fresh rows to a registered watchAll callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "deactivate_category") return Promise.resolve(undefined);
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await categoriesRepo.deactivate("c1");
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(2);
    unsubscribe();
  });

  it("unsubscribe stops a callback from receiving further broadcasts", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "create_category") {
        return Promise.resolve({ id: "c2", name: "New", sortOrder: 1, active: true, updatedAt: "x", parentId: null });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = categoriesRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    unsubscribe();
    await categoriesRepo.save(null, { name: "New", sortOrder: 1, active: true, parentId: null });
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).toHaveBeenCalledTimes(1);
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

describe("orderCategoriesForDisplay", () => {
  it("lists each parent immediately followed by its own children, sorted by sortOrder", () => {
    const laptop: WithId<CategoryDoc> = { id: "p1", name: "Laptop", sortOrder: 2, active: true, parentId: null };
    const desktop: WithId<CategoryDoc> = { id: "p2", name: "Desktop", sortOrder: 1, active: true, parentId: null };
    const lenovo: WithId<CategoryDoc> = { id: "c1", name: "Lenovo", sortOrder: 1, active: true, parentId: "p1" };
    const hp: WithId<CategoryDoc> = { id: "c2", name: "HP", sortOrder: 0, active: true, parentId: "p1" };

    const ordered = orderCategoriesForDisplay([laptop, lenovo, desktop, hp]);

    expect(ordered.map((c) => c.id)).toEqual(["p2", "p1", "c2", "c1"]);
  });
});
