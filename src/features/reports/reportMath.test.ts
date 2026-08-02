import { describe, expect, it } from "vitest";
import { stockValuation } from "./reportMath";

describe("reportMath", () => {
  it("stockValuation clamps negative stock", () => {
    expect(
      stockValuation([
        { stockQty: 10, costPriceCents: 100 } as never,
        { stockQty: -5, costPriceCents: 100 } as never,
      ]),
    ).toBe(1000);
  });
});
