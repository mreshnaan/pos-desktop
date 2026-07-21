import express, { type Express } from "express";
import { HEALTH_CHECK_PATH } from "./constants";

export function createApp(): Express {
  const app = express();
  app.use(express.json());
  app.get(HEALTH_CHECK_PATH, (_req, res) => res.json({ ok: true }));
  return app;
}
