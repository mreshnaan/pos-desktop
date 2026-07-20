import { supplierSchema, type SupplierDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  orderBy,
  parse,
  prefixSearch,
  setDoc,
  stamp,
  updateDoc,
  where,
  serverTimestamp,
  type Cursor,
  type Page,
  type WithId,
} from "./helpers";

const col = collection(db, "suppliers");
const ACTIVE = [where("active", "==", true)];

export const suppliersRepo = {
  listPage(after?: Cursor, pageSize = 25): Promise<Page<SupplierDoc>> {
    return fetchPage<SupplierDoc>(col, [...ACTIVE, orderBy("nameLower")], after, pageSize);
  },
  searchByName(prefix: string, max = 10): Promise<WithId<SupplierDoc>[]> {
    return prefixSearch<SupplierDoc>(col, "nameLower", prefix.toLowerCase(), max, ACTIVE);
  },
  async save(id: string | null, data: SupplierDoc): Promise<string> {
    const clean = parse(supplierSchema, { ...data, nameLower: data.name.toLowerCase() });
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
};
