import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ThemeProvider } from "./ThemeProvider";
import { ThemeToggle } from "./ThemeToggle";

describe("ThemeToggle", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.classList.remove("dark");
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.scrollIntoView ??= () => {};
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: () => {},
      removeEventListener: () => {},
    }));
  });

  it("header variant cycles light -> dark -> system -> light on click", async () => {
    localStorage.setItem("novapos-theme", "light");
    const user = userEvent.setup();
    render(
      <ThemeProvider>
        <ThemeToggle variant="header" />
      </ThemeProvider>,
    );

    const button = screen.getByRole("button", { name: /toggle theme/i });
    await user.click(button);
    expect(localStorage.getItem("novapos-theme")).toBe("dark");

    await user.click(button);
    expect(localStorage.getItem("novapos-theme")).toBe("system");

    await user.click(button);
    expect(localStorage.getItem("novapos-theme")).toBe("light");
  });

  it("settings variant is a labeled select with all three options", async () => {
    localStorage.setItem("novapos-theme", "light");
    const user = userEvent.setup();
    render(
      <ThemeProvider>
        <ThemeToggle variant="settings" />
      </ThemeProvider>,
    );

    await user.click(screen.getByRole("combobox"));
    expect(screen.getByRole("option", { name: "Light" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Dark" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "System" })).toBeInTheDocument();

    await user.click(screen.getByRole("option", { name: "Dark" }));
    expect(localStorage.getItem("novapos-theme")).toBe("dark");
  });
});
