import { eq } from "drizzle-orm";
import type { Db } from "../db/client";
import { usersTable, type UserRow, type NewUserRow } from "../db/schema";

export class UsersRepository {
  constructor(private readonly db: Db) {}

  async findById(id: string): Promise<UserRow | null> {
    const [row] = await this.db.select().from(usersTable).where(eq(usersTable.id, id));
    return row ?? null;
  }

  async findByEmail(email: string): Promise<UserRow | null> {
    const [row] = await this.db.select().from(usersTable).where(eq(usersTable.email, email));
    return row ?? null;
  }

  async create(data: NewUserRow): Promise<UserRow> {
    const [row] = await this.db.insert(usersTable).values(data).returning();
    return row;
  }
}
