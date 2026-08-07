import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import { Logo } from "./Logo";

describe("Logo", () => {
  it("renders the placeholder badge with the configured short name and the full app name", () => {
    render(<Logo />);
    expect(screen.getByText("NP")).toBeInTheDocument();
    expect(screen.getByText("NovaPOS")).toBeInTheDocument();
  });
});
