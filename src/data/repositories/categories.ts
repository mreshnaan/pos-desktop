import { categorySchema, type CategoryDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  onSnapshot,
  orderBy,
  parse,
  query,
  setDoc,
  snapshotToRows,
  stamp,
  updateDoc,
  where,
  type Unsubscribe,
  type Watcher,
  serverTimestamp,
} from "./helpers";

const col = collection(db, "categories");

export const categoriesRepo = {
  watchAll(cb: Watcher<CategoryDoc>): Unsubscribe {
    const q = query(col, where("active", "==", true), orderBy("sortOrder"));
    return onSnapshot(q, (snap) => cb(snapshotToRows<CategoryDoc>(snap)));
  },
  async save(id: string | null, data: CategoryDoc): Promise<string> {
    const clean = parse(categorySchema, data);
    const ref = id ? doc(col, id) : doc(col);
    await setDoc(ref, stamp(clean, !id), { merge: true });
    return ref.id;
  },
  async deactivate(id: string): Promise<void> {
    await updateDoc(doc(col, id), { active: false, updatedAt: serverTimestamp() });
  },
};
