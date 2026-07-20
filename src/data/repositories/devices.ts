import { getDocs } from "firebase/firestore";
import { collection, db, doc, setDoc, serverTimestamp } from "./helpers";

const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const KEY = "novapos.deviceCode";
const col = collection(db, "devices");

export const devicesRepo = {
  async getDeviceCode(): Promise<string> {
    const cached = localStorage.getItem(KEY);
    if (cached) return cached;
    let code = LETTERS[Math.floor(Math.random() * LETTERS.length)];
    try {
      const snap = await getDocs(col);
      const used = new Set(snap.docs.map((d) => d.id));
      code = [...LETTERS].find((l) => !used.has(l)) ?? code;
      await setDoc(doc(col, code), { claimedAt: serverTimestamp() });
    } catch {
      // offline on first run: keep the random letter; collision odds are tiny
    }
    localStorage.setItem(KEY, code);
    return code;
  },
};
