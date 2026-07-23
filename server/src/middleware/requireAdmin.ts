import type { Request, Response, NextFunction } from "express";

export function requireAdmin(req: Request, res: Response, next: NextFunction) {
  if (req.currentUser?.role !== "admin") {
    res.status(403).json({ error: "Admin only" });
    return;
  }
  next();
}
