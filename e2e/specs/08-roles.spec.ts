import { test, expect } from "@playwright/test";
import { connectToApp, login, logout, navigateTo } from "../helpers";

test("a cashier cannot see or directly navigate to admin-only areas", async () => {
  const page = await connectToApp();
  await login(page);

  // Deactivated users still show up in the Users table (UsersTab.tsx lists
  // every user regardless of active state), so a static name would collide
  // with a previous run's now-inactive row and break the row locator below
  // -- give this run's cashier a unique name too, not just a unique username.
  const name = `E2E Cashier ${Date.now()}`;
  const username = `e2e-cashier-${Date.now()}`;
  const pin = "4321";
  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Users" }).click();
  await page.getByRole("button", { name: "New user" }).click();
  await page.getByLabel("Name", { exact: true }).fill(name);
  await page.getByLabel("Username").fill(username);
  await page.locator("#newUserPin").fill(pin);
  // Role defaults to "cashier" -- no combobox interaction needed.
  await page.getByRole("button", { name: "Create user" }).click();
  await expect(page.getByText(name)).toBeVisible({ timeout: 10_000 });

  await logout(page);
  await login(page, username, pin);
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible({ timeout: 15_000 });

  for (const label of ["Categories", "Suppliers", "Purchases", "Reports", "Settings"]) {
    await expect(page.getByRole("button", { name: label, exact: true })).not.toBeVisible();
  }

  // Direct navigation via the hash router must also be blocked at the route
  // level (RequireRole), not just hidden from the nav.
  await page.evaluate(() => {
    location.hash = "#/reports";
  });
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible({ timeout: 10_000 });
  expect(page.url()).toContain("#/dashboard");

  // Cleanup: log back in as admin and deactivate the cashier this spec
  // created (UsersTab.tsx supports deactivation; a user can't deactivate
  // their own account, so this must happen as admin, not as the cashier).
  await logout(page);
  await login(page);
  await navigateTo(page, "Settings");
  await page.getByRole("tab", { name: "Users" }).click();
  await page
    .getByRole("row", { name })
    .getByRole("button", { name: "Deactivate" })
    .click();
  await expect(page.getByRole("row", { name })).toContainText("Inactive", { timeout: 10_000 });
});
