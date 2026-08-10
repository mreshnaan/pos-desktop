import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { StockBadge } from "./StockBadge";

describe("StockBadge", () => {
  it("renders nothing when stock is healthy", () => {
    const { container } = render(<StockBadge stockQty={10} lowStockThreshold={2} />);
    expect(container).toBeEmptyDOMElement();
  });
  it("renders Low when stock is at or below the threshold", () => {
    render(<StockBadge stockQty={2} lowStockThreshold={2} />);
    expect(screen.getByText("Low")).toBeInTheDocument();
  });
  it("renders Out of stock when stock is zero", () => {
    render(<StockBadge stockQty={0} lowStockThreshold={2} />);
    expect(screen.getByText("Out of stock")).toBeInTheDocument();
  });
  it("renders Out of stock (not a crash or a bad label) when stock is negative", () => {
    // stock_qty can go negative via a manual write-off -- must still read "Out of stock".
    render(<StockBadge stockQty={-3} lowStockThreshold={2} />);
    expect(screen.getByText("Out of stock")).toBeInTheDocument();
  });
});
