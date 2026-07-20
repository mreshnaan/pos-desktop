import { initializeApp, deleteApp } from "firebase/app";
import {
  connectAuthEmulator,
  createUserWithEmailAndPassword,
  getAuth,
  signOut,
} from "firebase/auth";
import { getDoc } from "firebase/firestore";
import { app } from "@/data/firebase";
import { userSchema, type UserDoc } from "@/data/schemas";
import {
  collection,
  db,
  doc,
  onSnapshot,
  parse,
  setDoc,
  snapshotToRows,
  stamp,
  type Unsubscribe,
  type Watcher,
  type WithId,
} from "./helpers";

const col = collection(db, "users");

export const usersRepo = {
  watchAll(cb: Watcher<UserDoc>): Unsubscribe {
    return onSnapshot(col, (snap) => cb(snapshotToRows<UserDoc>(snap)));
  },
  watch(uid: string, cb: (u: WithId<UserDoc> | null) => void): Unsubscribe {
    return onSnapshot(doc(col, uid), (d) =>
      cb(d.exists() ? { id: d.id, ...(d.data() as UserDoc) } : null),
    );
  },
  async get(uid: string): Promise<WithId<UserDoc> | null> {
    const d = await getDoc(doc(col, uid));
    return d.exists() ? { id: d.id, ...(d.data() as UserDoc) } : null;
  },
  async save(uid: string, data: UserDoc): Promise<void> {
    await setDoc(doc(col, uid), stamp(parse(userSchema, data), false), { merge: true });
  },
  /** Create auth user on a secondary app so the admin's session survives. */
  async createWithAuth(email: string, password: string, data: UserDoc): Promise<void> {
    const secondary = initializeApp(app.options, "user-mgmt");
    try {
      const sAuth = getAuth(secondary);
      if (import.meta.env.VITE_USE_EMULATORS === "1") {
        connectAuthEmulator(sAuth, "http://127.0.0.1:9099", { disableWarnings: true });
      }
      const cred = await createUserWithEmailAndPassword(sAuth, email, password);
      await setDoc(doc(col, cred.user.uid), stamp(parse(userSchema, data), true));
      await signOut(sAuth);
    } finally {
      await deleteApp(secondary);
    }
  },
};
