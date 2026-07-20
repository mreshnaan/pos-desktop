import { describe, expect, it } from "vitest";
import { pickUnitPrice } from "./pricing";

describe("pickUnitPrice", () => {
  const p = { retailPriceCents: 15000, wholesalePriceCents: 12000 };
  it("picks by customer type", () => {
    expect(pickUnitPrice(p, "retail")).toBe(15000);
    expect(pickUnitPrice(p, "wholesale")).toBe(12000);
  });
});
