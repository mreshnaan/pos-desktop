import { Router } from "express";
import { requireAuth } from "../middleware/requireAuth";
import { requireAdmin } from "../middleware/requireAdmin";
import type { CategoriesService } from "../services/CategoriesService";
import type { UsersRepository } from "../repositories/UsersRepository";

/** Express 5 types a route param as `string | string[]` to account for repeated-segment
 * patterns; `:id` never produces an array, so this normalizes it for callers. */
function getIdParam(id: string | string[]): string {
  return Array.isArray(id) ? id[0] : id;
}

export function createCategoriesRouter(service: CategoriesService, users: UsersRepository): Router {
  const router = Router();
  router.use(requireAuth(users));

  router.get("/", async (_req, res) => {
    const categories = await service.list();
    res.json({ categories });
  });

  router.post("/", requireAdmin, async (req, res) => {
    try {
      const category = await service.save(null, req.body);
      res.status(201).json({ category });
    } catch {
      res.status(400).json({ error: "Invalid category data" });
    }
  });

  router.patch("/:id", requireAdmin, async (req, res) => {
    try {
      const category = await service.save(getIdParam(req.params.id), req.body);
      res.json({ category });
    } catch {
      res.status(400).json({ error: "Invalid category data" });
    }
  });

  router.delete("/:id", requireAdmin, async (req, res) => {
    await service.deactivate(getIdParam(req.params.id));
    res.json({ ok: true });
  });

  return router;
}
