import { describe, expect, it, beforeEach } from "vitest";
import { AuthService } from "./AuthService";
import type { UsersRepository } from "../repositories/UsersRepository";
import type { UserRow } from "../db/schema";

function fakeUsersRepository(user: UserRow | null): UsersRepository {
  return {
    findByEmail: async () => user,
    findById: async () => user,
    create: async () => user!,
  } as unknown as UsersRepository;
}

describe("AuthService", () => {
  let service: AuthService;

  it("hashes a password such that verifyLogin succeeds with the same plaintext", async () => {
    const tempService = new AuthService(fakeUsersRepository(null));
    const hash = await tempService.hashPassword("correct horse battery staple");

    const user: UserRow = {
      id: "u1",
      email: "admin@example.com",
      passwordHash: hash,
      name: "Admin",
      role: "admin",
      active: true,
      createdAt: new Date(),
      updatedAt: new Date(),
    };
    service = new AuthService(fakeUsersRepository(user));

    const result = await service.verifyLogin("admin@example.com", "correct horse battery staple");

    expect(result?.id).toBe("u1");
  });

  it("returns null for a wrong password", async () => {
    const tempService = new AuthService(fakeUsersRepository(null));
    const hash = await tempService.hashPassword("the-real-password");
    const user: UserRow = {
      id: "u1", email: "admin@example.com", passwordHash: hash, name: "Admin",
      role: "admin", active: true, createdAt: new Date(), updatedAt: new Date(),
    };
    service = new AuthService(fakeUsersRepository(user));

    const result = await service.verifyLogin("admin@example.com", "wrong-password");

    expect(result).toBeNull();
  });

  it("returns null for an unknown email", async () => {
    service = new AuthService(fakeUsersRepository(null));

    const result = await service.verifyLogin("nobody@example.com", "anything");

    expect(result).toBeNull();
  });

  it("returns null for a deactivated user even with the correct password", async () => {
    const tempService = new AuthService(fakeUsersRepository(null));
    const hash = await tempService.hashPassword("correct-password");
    const user: UserRow = {
      id: "u1", email: "admin@example.com", passwordHash: hash, name: "Admin",
      role: "admin", active: false, createdAt: new Date(), updatedAt: new Date(),
    };
    service = new AuthService(fakeUsersRepository(user));

    const result = await service.verifyLogin("admin@example.com", "correct-password");

    expect(result).toBeNull();
  });
});
