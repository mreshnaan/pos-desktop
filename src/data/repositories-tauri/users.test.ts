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

  it("save() calls update_user and re-broadcasts fresh rows to a registered watchAll callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_users") {
        return Promise.resolve([{ id: "u1", name: "Renamed", role: "admin", active: false }]);
      }
      if (cmd === "update_user") {
        return Promise.resolve({ id: "u1", name: "Renamed", role: "admin", active: false });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await usersRepo.save("u1", { name: "Renamed", role: "admin", active: false });
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("update_user", { id: "u1", name: "Renamed", role: "admin", active: false });
    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith([{ id: "u1", name: "Renamed", role: "admin", active: false }]);
    unsubscribe();
  });

  it("save() rejects invalid data before calling invoke", async () => {
    await expect(usersRepo.save("u1", { name: "", role: "admin", active: true })).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("createWithAuth() calls create_user and re-broadcasts fresh rows to a registered watchAll callback", async () => {
    const cb = vi.fn();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_users") {
        return Promise.resolve([{ id: "u2", name: "New Cashier", role: "cashier", active: true }]);
      }
      if (cmd === "create_user") {
        return Promise.resolve({ id: "u2", name: "New Cashier", role: "cashier", active: true });
      }
      throw new Error(`unexpected command ${cmd}`);
    });

    const unsubscribe = usersRepo.watchAll(cb);
    await Promise.resolve();
    await Promise.resolve();
    expect(cb).toHaveBeenCalledTimes(1);

    await usersRepo.createWithAuth("new-cashier@example.com", "s3cret-pass", {
      name: "New Cashier",
      role: "cashier",
      active: true,
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("create_user", {
      email: "new-cashier@example.com",
      password: "s3cret-pass",
      name: "New Cashier",
      role: "cashier",
      active: true,
    });
    expect(cb).toHaveBeenCalledTimes(2);
    expect(cb).toHaveBeenLastCalledWith([{ id: "u2", name: "New Cashier", role: "cashier", active: true }]);
    unsubscribe();
  });

  it("createWithAuth() rejects invalid data before calling invoke", async () => {
    await expect(
      usersRepo.createWithAuth("bad@example.com", "pw", { name: "", role: "cashier", active: true }),
    ).rejects.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
