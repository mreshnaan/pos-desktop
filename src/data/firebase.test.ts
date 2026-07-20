// Regression test for a bug where optional repository fields built with
// `?.`/`??` (e.g. `customerId: input.customer?.id` in salesRepo.commitSale)
// leave an explicit `undefined` value on the parsed payload — Zod's
// `.optional()` does not strip the key, it just allows `undefined` through
// `.parse()`. Without `ignoreUndefinedProperties: true` on the Firestore
// instance, the Web SDK throws *synchronously* inside `batch.set()`/`set()`
// for any such payload, before any network call — which broke the most
// common transaction in the app: a walk-in cash/card sale with no customer.
//
// This doesn't require the emulator: Firestore validates payload shape
// locally in `batch.set()` before `batch.commit()` ever talks to the
// network, so we can assert on the synchronous validation step alone using
// the same `db` instance the whole app uses.
import { describe, expect, it } from "vitest";
import { collection, doc, writeBatch } from "firebase/firestore";
import { db } from "./firebase";

describe("firebase db config", () => {
  it("does not throw when a batch write includes an explicit-undefined optional field", () => {
    const batch = writeBatch(db);
    expect(() => {
      batch.set(doc(collection(db, "x")), { a: "y", b: undefined });
    }).not.toThrow();
  });
});
