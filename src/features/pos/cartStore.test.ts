import { beforeEach, describe, expect, it } from "vitest";
import { cartTotals, useCartStore } from "./cartStore";
import type { ProductDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

const rice: WithId<ProductDoc> = {
  id: "p1",
  name: "Rice",
  nameLower: "rice",
  sku: "1",
  categoryId: "c",
  unit: "pcs",
  costPriceCents: 90000,
  retailPriceCents: 110000,
  wholesalePriceCents: 100000,
  currency: "LKR",
  stockQty: 50,
  lowStockThreshold: 5,
  stockValueCents: 50 * 90000,
  active: true,
};

beforeEach(() => useCartStore.getState().clear());

describe("cart store", () => {
  it("adds products and increments qty on repeat scan", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().addProduct(rice);
    const { lines } = useCartStore.getState();
    expect(lines).toHaveLength(1);
    expect(lines[0].qty).toBe(2);
    expect(lines[0].unitPriceCents).toBe(110000); // retail by default
    expect(lines[0].unitCostCents).toBe(90000);
  });
  it("re-prices to wholesale when a wholesale customer is chosen", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().setCustomer({
      id: "cust1",
      name: "Kamal",
      nameLower: "kamal",
      phone: "077",
      type: "wholesale",
      balanceCents: 0,
      active: true,
    });
    expect(useCartStore.getState().lines[0].unitPriceCents).toBe(100000);
  });
  it("computes totals incl. invoice discount and tax", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().setInvoiceDiscount({ kind: "percent", value: 10 });
    const t = cartTotals(useCartStore.getState(), 15);
    expect(t.grandTotalCents).toBe(113850); // 110000-11000=99000 +15% tax
  });
  it("setQty(0) removes the line", () => {
    useCartStore.getState().addProduct(rice);
    useCartStore.getState().setQty("p1", 0);
    expect(useCartStore.getState().lines).toHaveLength(0);
  });
});
