import { Router } from "express";
import { z } from "zod";
import type { AuthService } from "../services/AuthService";
import type { UsersRepository } from "../repositories/UsersRepository";

const loginBodySchema = z.object({
  email: z.string().email(),
  password: z.string().min(1),
});

declare module "express-session" {
  interface SessionData {
    userId?: string;
  }
}

export function createAuthRouter(authService: AuthService, users: UsersRepository): Router {
  const router = Router();

  router.post("/login", async (req, res) => {
    const parsed = loginBodySchema.safeParse(req.body);
    if (!parsed.success) {
      res.status(400).json({ error: "Invalid email or password format" });
      return;
    }
    const user = await authService.verifyLogin(parsed.data.email, parsed.data.password);
    if (!user) {
      res.status(401).json({ error: "Invalid email or password" });
      return;
    }
    req.session.userId = user.id;
    res.json({ user: { id: user.id, email: user.email, name: user.name, role: user.role, active: user.active } });
  });

  router.get("/me", async (req, res) => {
    if (!req.session.userId) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    const user = await users.findById(req.session.userId);
    if (!user || !user.active) {
      res.status(401).json({ error: "Not authenticated" });
      return;
    }
    res.json({ user: { id: user.id, email: user.email, name: user.name, role: user.role, active: user.active } });
  });

  router.post("/logout", (req, res) => {
    req.session.destroy(() => res.json({ ok: true }));
  });

  return router;
}
