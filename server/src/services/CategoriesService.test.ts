import { describe, expect, it, vi } from "vitest";
import { CategoriesService } from "./CategoriesService";
import type { CategoriesRepository } from "../repositories/CategoriesRepository";
import type { CategoryRow } from "../db/schema";

function fakeRepo(overrides: Partial<CategoriesRepository> = {}): CategoriesRepository {
  return {
    listActive: vi.fn().mockResolvedValue([]),
    create: vi.fn(),
    update: vi.fn(),
    deactivate: vi.fn(),
    ...overrides,
  } as unknown as CategoriesRepository;
}

describe("CategoriesService", () => {
  it("rejects an invalid category (empty name) before touching the repository", async () => {
    const create = vi.fn();
    const service = new CategoriesService(fakeRepo({ create }));

    await expect(
      service.save(null, { name: "", sortOrder: 1, active: true }),
    ).rejects.toThrow();
    expect(create).not.toHaveBeenCalled();
  });

  it("creates a new category when id is null", async () => {
    const created: CategoryRow = {
      id: "c1", name: "Drinks", sortOrder: 1, active: true,
      createdAt: new Date(), updatedAt: new Date(),
    };
    const create = vi.fn().mockResolvedValue(created);
    const service = new CategoriesService(fakeRepo({ create }));

    const result = await service.save(null, { name: "Drinks", sortOrder: 1, active: true });

    expect(create).toHaveBeenCalledWith({ name: "Drinks", sortOrder: 1, active: true });
    expect(result.id).toBe("c1");
  });

  it("updates an existing category when id is provided", async () => {
    const update = vi.fn().mockResolvedValue({
      id: "c1", name: "Renamed", sortOrder: 1, active: true,
      createdAt: new Date(), updatedAt: new Date(),
    });
    const service = new CategoriesService(fakeRepo({ update }));

    await service.save("c1", { name: "Renamed", sortOrder: 1, active: true });

    expect(update).toHaveBeenCalledWith("c1", { name: "Renamed", sortOrder: 1, active: true });
  });
});
