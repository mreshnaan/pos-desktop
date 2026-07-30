import {
  addDoc,
  collection,
  deleteField,
  doc,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
  updateDoc,
  where,
  type Unsubscribe,
} from "firebase/firestore";
import type { ZodType } from "zod";
import { db } from "@/data/firebase";

export type WithId<T> = T & { id: string };
export type Watcher<T> = (rows: WithId<T>[]) => void;
export {
  db,
  addDoc,
  collection,
  doc,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
  updateDoc,
  where,
  deleteField,
};
export type { Unsubscribe };

export function stamp<T extends object>(data: T, isNew: boolean) {
  return isNew
    ? { ...data, createdAt: serverTimestamp(), updatedAt: serverTimestamp() }
    : { ...data, updatedAt: serverTimestamp() };
}

/** Validate with Zod before any write — invalid data must never reach Firestore. */
export function parse<T>(schema: ZodType<T>, data: unknown): T {
  return schema.parse(data);
}

export function snapshotToRows<T>(snap: { docs: { id: string; data(): unknown }[] }): WithId<T>[] {
  return snap.docs.map((d) => ({ id: d.id, ...(d.data() as T) }));
}

export function nowIso(): string {
  return new Date().toISOString();
}

// ---- Cursor pagination + prefix search (free-tier guard: nothing loads whole collections) ----
import {
  endAt,
  getDocs,
  limit,
  startAfter,
  startAt,
  type QueryConstraint,
  type QueryDocumentSnapshot,
  type CollectionReference,
} from "firebase/firestore";

export type Cursor = unknown;
export type { QueryConstraint };
export interface Page<T> {
  rows: WithId<T>[];
  cursor: unknown;
}

export async function fetchPage<T>(
  col: CollectionReference,
  constraints: QueryConstraint[],
  after: Cursor,
  pageSize = 25,
): Promise<Page<T>> {
  const firestoreCursor = after as QueryDocumentSnapshot | null | undefined;
  const q = query(
    col,
    ...constraints,
    ...(firestoreCursor ? [startAfter(firestoreCursor)] : []),
    limit(pageSize),
  );
  const snap = await getDocs(q);
  return {
    rows: snapshotToRows<T>(snap),
    cursor: snap.docs.length === pageSize ? snap.docs[snap.docs.length - 1] : null,
  };
}

/** Case-sensitive prefix search on an orderBy(field) index, limited. */
export async function prefixSearch<T>(
  col: CollectionReference,
  field: string,
  prefix: string,
  max = 10,
  extra: QueryConstraint[] = [],
): Promise<WithId<T>[]> {
  const q = query(col, ...extra, orderBy(field), startAt(prefix), endAt(prefix + ""), limit(max));
  return snapshotToRows<T>(await getDocs(q));
}
