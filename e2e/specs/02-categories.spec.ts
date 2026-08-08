import { test, expect } from "@playwright/test";
import { connectToApp, login, navigateTo, createCategory, pickFromCombobox, removeCategory } from "../helpers";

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

test("an admin can create a sub-category under a parent category", async () => {
  const page = await connectToApp();
  await login(page);

  const parentName = `E2E Parent ${Date.now()}`;
  await createCategory(page, parentName);

  const childName = `E2E Child ${Date.now()}`;
  await page.getByRole("button", { name: "New category" }).click();
  await page.getByLabel("Name").fill(childName);
  await pickFromCombobox(page, page.getByRole("combobox"), parentName, "None (top-level)", parentName);
  await page.getByRole("button", { name: "Save" }).click();

  const childRow = page.getByRole("row", { name: new RegExp(childName) });
  await expect(childRow).toBeVisible({ timeout: 10_000 });

  // Round-trip: editing the sub-category still shows its parent selected.
  await childRow.getByRole("button", { name: "Edit" }).click();
  await expect(page.getByRole("combobox")).toHaveText(parentName);
  await page.keyboard.press("Escape");

  await removeCategory(page, childName);
  await removeCategory(page, parentName);
});
