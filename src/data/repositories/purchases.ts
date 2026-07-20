import { getDoc, increment, writeBatch } from "firebase/firestore";
import { weightedAverageCost } from "@/domain/costing";
import {
  purchaseSchema,
  stockMovementSchema,
  type ProductDoc,
  type PurchaseDoc,
} from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  nowIso,
  orderBy,
  parse,
  stamp,
  serverTimestamp,
  type Cursor,
  type Page,
} from "./helpers";

const col = collection(db, "purchases");
const products = collection(db, "products");
const movements = collection(db, "stockMovements");

export interface PurchaseLineInput {
  productId: string;
  name: string;
  qty: number;
  unitCostCents: number;
}

export const purchasesRepo = {
  /**
   * Weighted-average cost needs each line's current qty+cost — read the few
   * affected product docs directly (cache-first getDoc; purchases are an
   * online/admin flow, so the read-then-batch race is acceptable).
   */
  async record(input: {
    supplierId?: string;
    lines: PurchaseLineInput[];
    by: string;
  }): Promise<string> {
    const totalCents = input.lines.reduce((s, l) => s + Math.round(l.qty * l.unitCostCents), 0);
    const purchase = parse(purchaseSchema, {
      supplierId: input.supplierId,
      lines: input.lines,
      totalCents,
      date: nowIso(),
      createdBy: input.by,
    });
    const currentDocs = await Promise.all(
      input.lines.map(async (l) => ({ line: l, snap: await getDoc(doc(products, l.productId)) })),
    );
    const batch = writeBatch(db);
    const pRef = doc(col);
    batch.set(pRef, stamp(purchase, true));
    for (const { line, snap } of currentDocs) {
      if (!snap.exists()) throw new Error(`Unknown product ${line.productId}`);
      const current = snap.data() as ProductDoc;
      const newCost = weightedAverageCost(
        current.stockQty,
        current.costPriceCents,
        line.qty,
        line.unitCostCents,
      );
      batch.update(doc(products, line.productId), {
        stockQty: increment(line.qty),
        costPriceCents: newCost,
        updatedAt: serverTimestamp(),
      });
      batch.set(
        doc(movements),
        stamp(
          parse(stockMovementSchema, {
            productId: line.productId,
            kind: "purchase",
            qtyDelta: line.qty,
            refId: pRef.id,
            date: nowIso(),
            by: input.by,
          }),
          true,
        ),
      );
    }
    await batch.commit();
    return pRef.id;
  },
  listPage(after?: Cursor, pageSize = 25): Promise<Page<PurchaseDoc>> {
    return fetchPage<PurchaseDoc>(col, [orderBy("date", "desc")], after, pageSize);
  },
};
