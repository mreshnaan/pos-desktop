import { assertCents, type Cents } from "./money";

export function weightedAverageCost(
  oldQty: number,
  oldCostCents: Cents,
  addQty: number,
  addCostCents: Cents,
): Cents {
  assertCents(oldCostCents);
  assertCents(addCostCents);
  if (addQty <= 0) throw new Error("purchase qty must be > 0");
  if (oldQty <= 0) return addCostCents;
  return Math.round((oldQty * oldCostCents + addQty * addCostCents) / (oldQty + addQty));
}
