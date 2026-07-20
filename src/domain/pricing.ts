import type { Cents } from "./money";

export function pickUnitPrice(
  p: { retailPriceCents: Cents; wholesalePriceCents: Cents },
  customerType: "retail" | "wholesale",
): Cents {
  return customerType === "wholesale" ? p.wholesalePriceCents : p.retailPriceCents;
}
