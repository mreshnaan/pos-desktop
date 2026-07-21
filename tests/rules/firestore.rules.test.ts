import { readFileSync } from "node:fs";
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import {
  assertFails,
  assertSucceeds,
  initializeTestEnvironment,
  type RulesTestEnvironment,
} from "@firebase/rules-unit-testing";
import { collection, doc, getDoc, getDocs, query, setDoc, updateDoc, where } from "firebase/firestore";

let env: RulesTestEnvironment;

beforeAll(async () => {
  env = await initializeTestEnvironment({
    projectId: "novapos-rules-test",
    firestore: {
      rules: readFileSync("firebase/firestore.rules", "utf8"),
      host: "127.0.0.1",
      port: 8080,
    },
  });
});
afterAll(async () => {
  await env.cleanup();
});

beforeEach(async () => {
  await env.clearFirestore();
  await env.withSecurityRulesDisabled(async (ctx) => {
    const db = ctx.firestore();
    await setDoc(doc(db, "users/admin1"), { name: "A", role: "admin", active: true });
    await setDoc(doc(db, "users/cash1"), { name: "C", role: "cashier", active: true });
    await setDoc(doc(db, "users/gone1"), { name: "G", role: "cashier", active: false });
    await setDoc(doc(db, "products/p1"), { name: "X", stockQty: 5, retailPriceCents: 100 });
    await setDoc(doc(db, "purchases/pu1"), { totalCents: 1 });
    await setDoc(doc(db, "settings/invoicing"), { template: "classic" });
    await setDoc(doc(db, "customers/c1"), {
      name: "Kamal",
      phone: "0771234567",
      type: "retail",
      balanceCents: 0,
      active: true,
    });
  });
});

const as = (uid: string) => env.authenticatedContext(uid).firestore();

describe("firestore rules", () => {
  it("blocks unauthenticated and deactivated users", async () => {
    await assertFails(getDoc(doc(env.unauthenticatedContext().firestore(), "products/p1")));
    await assertFails(getDoc(doc(as("gone1"), "products/p1")));
  });
  it("cashier cannot read purchases or write settings/products", async () => {
    await assertFails(getDoc(doc(as("cash1"), "purchases/pu1")));
    await assertFails(setDoc(doc(as("cash1"), "settings/invoicing"), { template: "modern" }));
    await assertFails(updateDoc(doc(as("cash1"), "products/p1"), { retailPriceCents: 1 }));
  });
  it("cashier CAN decrement stock only", async () => {
    await assertSucceeds(updateDoc(doc(as("cash1"), "products/p1"), { stockQty: 4 }));
  });
  it("cashier CAN update stockQty+stockValueCents together (sale/adjustStock write shape), but not alongside other fields", async () => {
    await assertSucceeds(
      updateDoc(doc(as("cash1"), "products/p1"), { stockQty: 4, stockValueCents: 400 }),
    );
    await assertFails(
      updateDoc(doc(as("cash1"), "products/p1"), {
        stockQty: 4,
        stockValueCents: 400,
        retailPriceCents: 999,
      }),
    );
  });
  it("sale create validates totals and cashierUid", async () => {
    const base = {
      invoiceNo: "INV-1",
      type: "retail",
      customerId: "cust1",
      lines: [],
      subtotalCents: 1000,
      lineDiscountCents: 0,
      invoiceDiscountCents: 0,
      discountTotalCents: 100,
      taxCents: 0,
      grandTotalCents: 900,
      currency: "LKR",
      paidCents: 900,
      balanceCents: 0,
      paymentMethod: "cash",
      status: "paid",
      cashierUid: "cash1",
      date: "2026-07-20T00:00:00.000Z",
    };
    await assertSucceeds(setDoc(doc(as("cash1"), "sales/s1"), base));
    await assertFails(setDoc(doc(as("cash1"), "sales/s2"), { ...base, grandTotalCents: 950 }));
    await assertFails(
      setDoc(doc(as("cash1"), "sales/s3"), { ...base, cashierUid: "someone-else" }),
    );
  });
  it("cashier reads own sales only; admin reads all", async () => {
    await env.withSecurityRulesDisabled(async (ctx) => {
      await setDoc(doc(ctx.firestore(), "sales/mine"), { cashierUid: "cash1" });
      await setDoc(doc(ctx.firestore(), "sales/theirs"), { cashierUid: "other" });
    });
    await assertSucceeds(getDoc(doc(as("cash1"), "sales/mine")));
    await assertFails(getDoc(doc(as("cash1"), "sales/theirs")));
    await assertSucceeds(getDoc(doc(as("admin1"), "sales/theirs")));
  });
  // A COLLECTION QUERY (not a single-doc get) can only be allowed if the rule can be proven
  // from the query's own constraints alone — Firestore never inspects matched documents at
  // evaluation time. `resource.data.cashierUid == request.auth.uid` in the read rule means a
  // cashier's query is only provably safe when it itself carries `where("cashierUid","==",self)`.
  // This is what InvoicesPage.tsx's effectiveFilters / searchByInvoiceNo(cashierUid) now enforce.
  it("cashier collection query on sales requires cashierUid==self filter; admin may query unscoped", async () => {
    await env.withSecurityRulesDisabled(async (ctx) => {
      await setDoc(doc(ctx.firestore(), "sales/mine"), { cashierUid: "cash1" });
      await setDoc(doc(ctx.firestore(), "sales/theirs"), { cashierUid: "other" });
    });
    // Unscoped query — not provably safe for a non-admin — entire query rejected.
    await assertFails(getDocs(collection(as("cash1"), "sales")));
    // Scoped to self — provably safe.
    await assertSucceeds(
      getDocs(query(collection(as("cash1"), "sales"), where("cashierUid", "==", "cash1"))),
    );
    // Scoped to someone else — still rejected (equality filter present, but not self).
    await assertFails(
      getDocs(query(collection(as("cash1"), "sales"), where("cashierUid", "==", "other"))),
    );
    // Admin has no such restriction: unscoped collection query succeeds.
    await assertSucceeds(getDocs(collection(as("admin1"), "sales")));
  });
  it("only admin manages users", async () => {
    await assertFails(
      setDoc(doc(as("cash1"), "users/newguy"), { name: "N", role: "admin", active: true }),
    );
    await assertSucceeds(
      setDoc(doc(as("admin1"), "users/newguy"), { name: "N", role: "cashier", active: true }),
    );
  });
  it("customer active flag is admin-only; balance stays cashier-writable", async () => {
    await assertFails(updateDoc(doc(as("cash1"), "customers/c1"), { active: false }));
    await assertSucceeds(updateDoc(doc(as("admin1"), "customers/c1"), { active: false }));
    await assertSucceeds(
      updateDoc(doc(as("cash1"), "customers/c1"), { balanceCents: 500, updatedAt: "now" }),
    );
  });
});
