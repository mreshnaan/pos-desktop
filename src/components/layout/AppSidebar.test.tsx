import { describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { AppSidebar } from "./AppSidebar";
import { SidebarProvider } from "@/components/ui/sidebar";
import { TooltipProvider } from "@/components/ui/tooltip";

vi.mock("@/auth/AuthProvider", () => ({
  useAuth: vi.fn(),
}));

import { useAuth } from "@/auth/AuthProvider";

function renderSidebar() {
  return render(
    <MemoryRouter initialEntries={["/dashboard"]}>
      <TooltipProvider>
        <SidebarProvider>
          <AppSidebar />
        </SidebarProvider>
      </TooltipProvider>
    </MemoryRouter>,
  );
}

describe("AppSidebar", () => {
  it("shows every nav item for an admin", () => {
    vi.mocked(useAuth).mockReturnValue({ isAdmin: true } as ReturnType<typeof useAuth>);
    renderSidebar();

    for (const label of [
      "Dashboard", "Categories", "Products", "Customers", "POS",
      "Invoices", "Suppliers", "Purchases", "Reports", "Settings",
    ]) {
      expect(screen.getByRole("button", { name: label })).toBeInTheDocument();
    }
  });

  it("marks the active nav item with aria-current", () => {
    vi.mocked(useAuth).mockReturnValue({ isAdmin: true } as ReturnType<typeof useAuth>);
    renderSidebar();

    expect(screen.getByRole("button", { name: "Dashboard" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.getByRole("button", { name: "Products" })).not.toHaveAttribute("aria-current");
  });

  it("hides admin-only items for a cashier", () => {
    vi.mocked(useAuth).mockReturnValue({ isAdmin: false } as ReturnType<typeof useAuth>);
    renderSidebar();

    expect(screen.getByRole("button", { name: "Dashboard" })).toBeInTheDocument();
    for (const label of ["Categories", "Suppliers", "Purchases", "Reports", "Settings"]) {
      expect(screen.queryByRole("button", { name: label })).not.toBeInTheDocument();
    }
  });
});
