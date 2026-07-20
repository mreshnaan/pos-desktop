import { getAggregateFromServer, getDocs, limit, sum } from "firebase/firestore";
import { customerSchema, type CustomerDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  fetchPage,
  orderBy,
  parse,
  prefixSearch,
  query,
  setDoc,
  snapshotToRows,
  stamp,
  updateDoc,
  where,
  serverTimestamp,
  type Cursor,
  type Page,
  type QueryConstraint,
  type WithId,
} from "./helpers";

const col = collection(db, "customers");
const ACTIVE = [where("active", "==", true)];

export interface CustomerFilters {
  type?: "retail" | "wholesale";
  duesOnly?: boolean;
}

export const customersRepo = {
  listPage(
    filters: CustomerFilters = {},
    after?: Cursor,
    pageSize = 25,
  ): Promise<Page<CustomerDoc>> {
    const cs: QueryConstraint[] = [...ACTIVE];
    if (filters.type) cs.push(where("type", "==", filters.type));
    if (filters.duesOnly) {
      cs.push(where("balanceCents", ">", 0), orderBy("balanceCents", "desc"));
    } else {
      cs.push(orderBy("nameLower"));
    }
    return fetchPage<CustomerDoc>(col, cs, after, pageSize);
  },
  searchByName(prefix: string, max = 10): Promise<WithId<CustomerDoc>[]> {
    return prefixSearch<CustomerDoc>(col, "nameLower", prefix.toLowerCase(), max, ACTIVE);
  },
  /** Customers who owe money, worst first, bounded — reports use only (never live). */
  async listWithDues(max = 100): Promise<WithId<CustomerDoc>[]> {
    const snap = await getDocs(
      query(col, where("balanceCents", ">", 0), orderBy("balanceCents", "desc"), limit(max)),
    );
    return snapshotToRows<CustomerDoc>(snap);
  },
  /** Cheap single-aggregate-read total owed across every customer with a balance. */
  async getTotalDues(): Promise<number> {
    const snap = await getAggregateFromServer(query(col, where("balanceCents", ">", 0)), {
      total: sum("balanceCents"),
    });
    return snap.data().total;
  },
  async save(id: string | null, data: CustomerDoc): Promise<string> {
    const clean = parse(customerSchema, { ...data, nameLower: data.name.toLowerCase() });
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
};
