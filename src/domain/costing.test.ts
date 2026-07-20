import { describe, expect, it } from "vitest";
import { weightedAverageCost } from "./costing";

describe("weightedAverageCost", () => {
  it("averages by quantity", () => {
    expect(weightedAverageCost(10, 1000, 10, 2000)).toBe(1500);
    expect(weightedAverageCost(30, 1000, 10, 2000)).toBe(1250);
  });
  it("uses purchase cost when stock is zero or negative", () => {
    expect(weightedAverageCost(0, 1000, 5, 2000)).toBe(2000);
    expect(weightedAverageCost(-3, 1000, 5, 2000)).toBe(2000);
  });
  it("rounds to integer cents", () => {
    expect(weightedAverageCost(3, 100, 1, 105)).toBe(101); // 101.25 -> 101
  });
  it("rejects non-positive purchase qty", () => {
    expect(() => weightedAverageCost(10, 1000, 0, 2000)).toThrow();
  });
});
