import { describe, it, expect, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import { Logo } from "./Logo";
import { SidebarProvider } from "@/components/ui/sidebar";

describe("Logo", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("renders the placeholder badge with the configured short name and the full app name", () => {
    render(
      <SidebarProvider>
        <Logo />
      </SidebarProvider>,
    );
    expect(screen.getByText("NP")).toBeInTheDocument();
    expect(screen.getByText("NovaPOS")).toBeInTheDocument();
  });
});
