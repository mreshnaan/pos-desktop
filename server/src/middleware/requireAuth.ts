import type { Request, Response, NextFunction } from "express";
import type { UsersRepository } from "../repositories/UsersRepository";

export function requireAuth(users: UsersRepository) {
  return async (req: Request, res: Response, next: NextFunction) => {
    if (!req.session.userId) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    const user = await users.findById(req.session.userId);
    if (!user || !user.active) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    req.currentUser = user;
    next();
  };
}
