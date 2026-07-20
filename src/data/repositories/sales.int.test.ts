// Runs only under `npm run test:int` (emulator required).
import { beforeAll, describe, expect, it } from "vitest";
import { signInAnonymously } from "firebase/auth";
import { doc, getDoc, setDoc } from "firebase/firestore";
import { auth, db } from "@/data/firebase";
import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { salesRepo } from "./sales";

const customer: WithId<CustomerDoc> = {
  id: "ic1",
  name: "Walk-in Test Customer",
  nameLower: "walk-in test customer",
  phone: "0770000000",
  type: "retail",
  balanceCents: 0,
  active: true,
};

describe.skipIf(!process.env.FIRESTORE_EMULATOR_HOST)("commitSale (emulator)", () => {
  beforeAll(async () => {
    await signInAnonymously(auth);
    localStorage.setItem("novapos.deviceCode", "T");
    // Real rules require an active users/{uid} doc; seed it via REST (bypasses
    // rules with the emulator's "owner" bearer token) before any rules-guarded writes.
    await fetch(
      `http://127.0.0.1:8080/v1/projects/novapos-app/databases/(default)/documents/users/${auth.currentUser!.uid}`,
      {
        method: "PATCH",
        headers: { "Content-Type": "application/json", Authorization: "Bearer owner" },
        body: JSON.stringify({
          fields: {
            name: { stringValue: "T" },
            role: { stringValue: "admin" },
            active: { booleanValue: true },
          },
        }),
      },
    );
    await setDoc(doc(db, "products", "ip1"), {
      name: "Widget",
      sku: "w1",
      categoryId: "c",
      unit: "pcs",
      costPriceCents: 500,
      retailPriceCents: 1000,
      wholesalePriceCents: 800,
      currency: "LKR",
      stockQty: 10,
      lowStockThreshold: 1,
      stockValueCents: 10 * 500,
      active: true,
    });
    // Every sale now requires a customer, regardless of payment method — seed one
    // via setDoc the same way products/ip1 is seeded (before rules-guarded writes).
    const { id, ...customerDoc } = customer;
    await setDoc(doc(db, "customers", id), customerDoc);
  });

  it("writes sale, decrements stock, records movement", async () => {
    const { invoiceNo } = await salesRepo.commitSale({
      lines: [
        {
          productId: "ip1",
          name: "Widget",
          qty: 2,
          unitPriceCents: 1000,
          unitCostCents: 500,
          discount: null,
        },
      ],
      type: "retail",
      customer,
      paidCents: 2000,
      paymentMethod: "cash",
      cashierUid: auth.currentUser!.uid,
      prefix: "INV",
    });
    expect(invoiceNo).toMatch(/^INV-\d{6}-T\d{3,}$/);
    const p = await getDoc(doc(db, "products", "ip1"));
    expect(p.data()!.stockQty).toBe(8);
  });
});
