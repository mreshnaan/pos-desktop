import { test, expect } from "@playwright/test";
import { connectToApp, login } from "../helpers";

// Runs the failure case first (no session to leak in), then logs in and back
// out, leaving the app at the login screen for the next spec.
test("rejects a wrong PIN with an inline alert and does not enter the app", async () => {
  const page = await connectToApp();

  await login(page, "admin", "9999");

  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Dashboard" })).not.toBeVisible();
});

test("logs in with username + PIN, reaches the dashboard, and logs out cleanly", async () => {
  const page = await connectToApp();

  await login(page);
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible({ timeout: 15_000 });

  await page.getByRole("button", { name: "Log out" }).click();
  await expect(page.locator("#username")).toBeVisible();
});
