import { getDoc, getDocs, increment, limit, writeBatch } from "firebase/firestore";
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
    const clean = parse(productSchema, { ...data, nameLower: data.name.toLowerCase() });
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
  async adjustStock(id: string, qtyDelta: number, note: string, by: string): Promise<void> {
    const movement = parse(stockMovementSchema, {
      productId: id,
      kind: "adjustment",
      qtyDelta,
      note,
      date: nowIso(),
      by,
    });
    const batch = writeBatch(db);
    batch.update(doc(col, id), { stockQty: increment(qtyDelta), updatedAt: serverTimestamp() });
    batch.set(doc(movements), stamp(movement, true));
    await batch.commit();
  },
};
