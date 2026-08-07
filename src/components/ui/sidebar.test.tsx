import { describe, it, expect, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  SidebarProvider,
  Sidebar,
  SidebarMenu,
  SidebarMenuItem,
  SidebarMenuButton,
  SidebarTrigger,
} from "./sidebar";
import { TooltipProvider } from "./tooltip";

function renderSidebar() {
  return render(
    <TooltipProvider>
      <SidebarProvider>
        <Sidebar>
          <SidebarMenu>
            <SidebarMenuItem>
              <SidebarMenuButton tooltip="Dashboard">Dashboard</SidebarMenuButton>
            </SidebarMenuItem>
          </SidebarMenu>
        </Sidebar>
        <SidebarTrigger />
      </SidebarProvider>
    </TooltipProvider>,
  );
}

describe("Sidebar primitive", () => {
  beforeEach(() => {
    localStorage.clear();
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.scrollIntoView ??= () => {};
  });

  it("renders a nav item as a real, accessibly-named button", () => {
    renderSidebar();
    expect(screen.getByRole("button", { name: "Dashboard" })).toBeInTheDocument();
  });

  it("toggles open state and persists it to localStorage", async () => {
    renderSidebar();
    const user = userEvent.setup();

    expect(localStorage.getItem("novapos-sidebar-open")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Toggle Sidebar" }));
    expect(localStorage.getItem("novapos-sidebar-open")).toBe("false");

    await user.click(screen.getByRole("button", { name: "Toggle Sidebar" }));
    expect(localStorage.getItem("novapos-sidebar-open")).toBe("true");
  });

  it("restores the persisted open state on next mount", () => {
    localStorage.setItem("novapos-sidebar-open", "false");
    renderSidebar();
    // Collapsed sidebar still renders the nav item's accessible name (via
    // its tooltip trigger), so this asserts the *width* class instead.
    const sidebar = screen.getByRole("button", { name: "Dashboard" }).closest("div[class*='w-[']");
    expect(sidebar?.className).toContain("w-[var(--sidebar-width-icon)]");
  });
});
