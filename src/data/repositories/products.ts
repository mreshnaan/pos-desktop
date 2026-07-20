import {
  getAggregateFromServer,
  getDoc,
  getDocs,
  increment,
  limit,
  sum,
  writeBatch,
} from "firebase/firestore";
import { productSchema, stockMovementSchema, type ProductDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  nowIso,
  orderBy,
  parse,
  prefixSearch,
  query,
  setDoc,
  stamp,
  updateDoc,
  where,
  serverTimestamp,
  type Cursor,
  type Page,
  type QueryConstraint,
  type WithId,
} from "./helpers";

const col = collection(db, "products");
const movements = collection(db, "stockMovements");
const ACTIVE = [where("active", "==", true)];

export interface ProductFilters {
  categoryId?: string;
  maxStock?: number; // "stock ≤ N" low-stock filter
}

export const productsRepo = {
  listPage(filters: ProductFilters = {}, after?: Cursor, pageSize = 25): Promise<Page<ProductDoc>> {
    const cs: QueryConstraint[] = [...ACTIVE];
    if (filters.categoryId) cs.push(where("categoryId", "==", filters.categoryId));
    if (filters.maxStock !== undefined) {
      cs.push(where("stockQty", "<=", filters.maxStock), orderBy("stockQty"));
    } else {
      cs.push(orderBy("nameLower"));
    }
    return fetchPage<ProductDoc>(col, cs, after, pageSize);
  },
  searchByName(prefix: string, max = 10): Promise<WithId<ProductDoc>[]> {
    return prefixSearch<ProductDoc>(col, "nameLower", prefix.toLowerCase(), max, ACTIVE);
  },
  /** Admin-only full walk for stock valuation, page by page (never one giant read). */
  async iterateAll(perPage = 100): Promise<WithId<ProductDoc>[]> {
    const all: WithId<ProductDoc>[] = [];
    let after: Cursor;
    do {
      const page = await this.listPage({}, after, perPage);
      all.push(...page.rows);
      after = page.cursor;
    } while (after);
    return all;
  },
  async getBySku(sku: string): Promise<WithId<ProductDoc> | null> {
    const snap = await getDocs(query(col, where("sku", "==", sku), limit(1)));
    return snap.empty ? null : { id: snap.docs[0].id, ...(snap.docs[0].data() as ProductDoc) };
  },
  async get(id: string): Promise<WithId<ProductDoc> | null> {
    const d = await getDoc(doc(col, id));
    return d.exists() ? { id: d.id, ...(d.data() as ProductDoc) } : null;
  },
  async save(id: string | null, data: ProductDoc): Promise<string> {
    const clean = parse(productSchema, {
      ...data,
      nameLower: data.name.toLowerCase(),
      // Math.round: stockQty may be fractional for weight-based units ("kg"); cents must stay int
      // (same qty×cents rounding convention as lineSubtotal/weightedAverageCost/purchase totalCents).
      stockValueCents: Math.round(data.stockQty * data.costPriceCents),
    });
    const ref = id ? doc(col, id) : doc(col);
    if (id) {
      // Editing an existing product: stockQty/stockValueCents only ever change via
      // adjustStock/salesRepo.commitSale/purchasesRepo.record — never overwrite them here with
      // a stale snapshot captured when the edit dialog was opened (ProductFormDialog hides the
      // stockQty input while editing, but its stale RHF value would otherwise round-trip here).
      const { stockQty: _stockQty, stockValueCents: _stockValueCents, ...rest } = clean;
      await setDoc(ref, stamp(rest, false), { merge: true });
    } else {
      await setDoc(ref, stamp(clean, true), { merge: true });
    }
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
  /**
   * Admin/infrequent flow, not the cashier hot-path — a read-then-batch race is acceptable here,
   * same justification as purchasesRepo.record's pre-read (see comment there).
   */
  async adjustStock(id: string, qtyDelta: number, note: string, by: string): Promise<void> {
    const snap = await getDoc(doc(col, id));
    if (!snap.exists()) throw new Error(`Unknown product ${id}`);
    const { costPriceCents } = snap.data() as ProductDoc;
    const movement = parse(stockMovementSchema, {
      productId: id,
      kind: "adjustment",
      qtyDelta,
      note,
      date: nowIso(),
      by,
    });
    const batch = writeBatch(db);
    batch.update(doc(col, id), {
      stockQty: increment(qtyDelta),
      stockValueCents: increment(Math.round(qtyDelta * costPriceCents)),
      updatedAt: serverTimestamp(),
    });
    batch.set(doc(movements), stamp(movement, true));
    await batch.commit();
  },
  /** Cheap single-aggregate-read total, maintained via increment() at every stock/cost write. */
  async getTotalStockValue(): Promise<number> {
    const snap = await getAggregateFromServer(query(col, where("active", "==", true)), {
      total: sum("stockValueCents"),
    });
    return snap.data().total;
  },
};
