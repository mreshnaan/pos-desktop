import argon2 from "argon2";
import type { UsersRepository } from "../repositories/UsersRepository";
import type { UserRow } from "../db/schema";
import { ARGON2_MEMORY_COST_KIB, ARGON2_TIME_COST } from "../constants";

export class AuthService {
  constructor(private readonly users: UsersRepository) {}

  async hashPassword(plain: string): Promise<string> {
    return argon2.hash(plain, {
      type: argon2.argon2id,
      timeCost: ARGON2_TIME_COST,
      memoryCost: ARGON2_MEMORY_COST_KIB,
    });
  }

  /** Returns the user on success, or null for any failure reason (unknown email, wrong password, deactivated) — never distinguishes which, to avoid leaking which emails are registered. */
  async verifyLogin(email: string, password: string): Promise<UserRow | null> {
    const user = await this.users.findByEmail(email);
    if (!user || !user.active) return null;

    const valid = await argon2.verify(user.passwordHash, password);
    return valid ? user : null;
  }
}
