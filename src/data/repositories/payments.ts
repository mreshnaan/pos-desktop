import { increment, writeBatch } from "firebase/firestore";
import { ledgerSchema, paymentSchema } from "@/data/schemas";
import { collection, db, doc, nowIso, parse, stamp, serverTimestamp } from "./helpers";

const col = collection(db, "payments");
const customers = collection(db, "customers");

export const paymentsRepo = {
  async receive(input: {
    customerId: string;
    amountCents: number;
    method: "cash" | "card";
    by: string;
    saleId?: string;
  }): Promise<void> {
    const payment = parse(paymentSchema, {
      customerId: input.customerId,
      saleId: input.saleId,
      amountCents: input.amountCents,
      method: input.method,
      date: nowIso(),
      receivedBy: input.by,
    });
    const batch = writeBatch(db);
    const pRef = doc(col);
    batch.set(pRef, stamp(payment, true));
    batch.update(doc(customers, input.customerId), {
      balanceCents: increment(-input.amountCents),
      updatedAt: serverTimestamp(),
    });
    // Write-time ledger entry — statements never merge collections client-side
    batch.set(
      doc(collection(db, "ledger")),
      stamp(
        parse(ledgerSchema, {
          customerId: input.customerId,
          kind: "payment",
          refId: pRef.id,
          label: `Payment (${input.method})`,
          amountCents: -input.amountCents,
          date: payment.date,
        }),
        true,
      ),
    );
    await batch.commit();
  },
};
