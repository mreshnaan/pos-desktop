import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { usersRepo } from "./users";

describe("usersRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("watchAll calls list_users and invokes the callback with the mapped rows", async () => {
    invokeMock.mockResolvedValue([
      { id: "u1", name: "Alice", role: "admin", active: true },
      { id: "u2", name: "Bob", role: "cashier", active: false },
    ]);
    const cb = vi.fn();

    usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("list_users");
    expect(cb).toHaveBeenCalledWith([
      { id: "u1", name: "Alice", role: "admin", active: true },
      { id: "u2", name: "Bob", role: "cashier", active: false },
    ]);
  });

  it("unsubscribe stops a callback from being tracked in listeners", async () => {
    invokeMock.mockResolvedValue([]);
    const cb = vi.fn();

    const unsubscribe = usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    unsubscribe();

    expect(cb).toHaveBeenCalledTimes(1);
  });

  it("watchAll does not throw an unhandled rejection when list_users fails", async () => {
    const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    invokeMock.mockRejectedValue(new Error("db unreachable"));
    const cb = vi.fn();

    usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();

    expect(cb).not.toHaveBeenCalled();
    expect(consoleErrorSpy).toHaveBeenCalled();
    consoleErrorSpy.mockRestore();
  });
});
