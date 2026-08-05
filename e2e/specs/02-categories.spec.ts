import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo } from "../helpers";

test("an admin can create a category, see it listed, and remove it", async () => {
  const page = await connectToApp();
  await login(page);

  await navigateTo(page, "Categories");
  await expect(page.getByRole("heading", { name: "Categories" })).toBeVisible();

  const name = `E2E Category ${Date.now()}`;
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(name);
  await page.getByRole("button", { name: "Save" }).click();

  const row = page.getByRole("row", { name: new RegExp(name) });
  await expect(row).toBeVisible({ timeout: 10_000 });

  await row.getByRole("button", { name: "Remove" }).click();
  await expect(row).not.toBeVisible({ timeout: 10_000 });
});
