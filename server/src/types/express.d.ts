import type { UserRow } from "../db/schema";

declare global {
  namespace Express {
    interface Request {
      currentUser?: UserRow;
    }
  }
}
export {};
